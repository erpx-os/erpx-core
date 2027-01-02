//! PostgreSQL adapter for the native Commercial wave2 grant-save command.
//!
//! The caller owns one serializable Holding transaction. This adapter writes
//! only the Commercial-owned grant row and grant-event row plus the shared
//! `command_receipts` / `audit_events` / `outbox_events` ledger records. It
//! never opens a transaction and never writes another owner's rows. All SQL
//! lives here, inside the owner crate.
use crate::application::wave2::{
    GrantLedgerEntry, GrantSaveFuture, GrantSaveInput, GrantSaveRepository, StoredGrantReceipt,
};
use crate::domain::wave2::{GRANT_SAVE_OPERATION, invalid};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const GRANT_RECEIPT_SQL: &str = "INSERT INTO command_receipts\
 (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
 VALUES($1,$2,$3,$4,$5,$6::jsonb,$7,$8::jsonb) ON CONFLICT(command_id) DO NOTHING";
const GRANT_AUDIT_SQL: &str = "INSERT INTO audit_events\
 (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
 record_version,purpose,created_at,authority_json) \
 VALUES(gen_random_uuid()::text,$1,$2,$2,$3,$4,$5,$6,$3,$7,$8::jsonb)";
const GRANT_OUTBOX_SQL: &str = "INSERT INTO outbox_events\
 (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
 payload_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6::jsonb,$7)";
pub const GRANT_UPSERT_SQL: &str = "INSERT INTO company_package_grants\
 (company_id,package_id,package_version,state,starts_at,ends_at,version,\
 reason,evidence,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) \
 ON CONFLICT(company_id,package_id) DO UPDATE SET \
 package_version=excluded.package_version,state=excluded.state,\
 starts_at=excluded.starts_at,ends_at=excluded.ends_at,version=excluded.version,\
 reason=excluded.reason,evidence=excluded.evidence,updated_at=excluded.updated_at \
 WHERE company_package_grants.version=$11";
pub const GRANT_EVENT_SQL: &str = "INSERT INTO company_package_grant_events\
 (id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
 VALUES($1,$2,$3,$4,$5,$6::jsonb,$7::jsonb,$8) ON CONFLICT(id) DO NOTHING";

fn conflict() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command was already used for a different grant write.",
    )
}

fn receipt_scope(
    operation: &str,
    authority_company: Option<&str>,
    company: &str,
) -> Result<(), BusinessError> {
    if operation != GRANT_SAVE_OPERATION || authority_company != Some(company) {
        return Err(conflict());
    }
    Ok(())
}

fn stale() -> BusinessError {
    BusinessError::invalid(
        "STALE_PACKAGE_GRANT",
        "The current package grant changed.",
    )
}

fn event_scope(
    scope: &str,
    input: &GrantSaveInput,
    expected: Option<(&str, &str)>,
) -> Result<(), BusinessError> {
    let Some((actor, key)) = expected else {
        return Err(invalid());
    };
    if input.company_id != scope || input.actor_id != actor || input.idempotency_key != key {
        return Err(invalid());
    }
    Ok(())
}

fn evidence_json(text: Option<&str>) -> Result<Option<serde_json::Value>, BusinessError> {
    text.map(|value| serde_json::from_str(value).map_err(|_| invalid()))
        .transpose()
}

pub struct PgGrantSave<'c> {
    connection: &'c mut PgConnection,
    company: String,
    ledger_actor: Option<String>,
    ledger_key: Option<String>,
}

impl<'c> PgGrantSave<'c> {
    pub fn new(connection: &'c mut PgConnection, scope: &str) -> Self {
        Self {
            connection,
            company: scope.to_owned(),
            ledger_actor: None,
            ledger_key: None,
        }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("COMMERCIAL_WAVE2_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("COMMERCIAL_WAVE2_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn insert_ledger(&mut self, entry: &GrantLedgerEntry<'_>) -> Result<(), Error> {
        let authority = serde_json::json!({"companyId": &self.company});
        let changed = sqlx::query(GRANT_RECEIPT_SQL)
            .bind(format!("wave2:{}", entry.key))
            .bind(entry.operation)
            .bind(entry.actor_id)
            .bind(entry.request_hash)
            .bind(entry.record_id)
            .bind(sqlx::types::Json(entry.result.clone()))
            .bind(entry.now)
            .bind(sqlx::types::Json(authority.clone()))
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        if changed != 1 {
            return Err(conflict().into());
        }
        sqlx::query(GRANT_AUDIT_SQL)
            .bind(entry.key)
            .bind(entry.actor_id)
            .bind(entry.operation)
            .bind(entry.record_type)
            .bind(entry.record_id)
            .bind(entry.version)
            .bind(entry.now)
            .bind(sqlx::types::Json(authority.clone()))
            .execute(&mut *self.connection)
            .await?;
        let payload = serde_json::json!({
            "companyId": &self.company,
            "recordId": entry.record_id,
            "version": entry.version,
            "grant": entry.result,
        });
        sqlx::query(GRANT_OUTBOX_SQL)
            .bind(entry.key)
            .bind(entry.operation)
            .bind(entry.record_type)
            .bind(entry.record_id)
            .bind(entry.version)
            .bind(sqlx::types::Json(payload))
            .bind(entry.now)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}

impl GrantSaveRepository for PgGrantSave<'_> {
    type Error = Error;

    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> GrantSaveFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("commercial-wave2-grant:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn request_hash<'a>(
        &'a mut self,
        identity: &'a str,
    ) -> GrantSaveFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(identity)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> GrantSaveFuture<'a, Option<StoredGrantReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT operation,authority_json::jsonb->>'companyId' AS authority_company,\
                 request_hash,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(format!("wave2:{key}"))
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let operation: String = row.try_get("operation")?;
            let authority_company: Option<String> = row.try_get("authority_company")?;
            receipt_scope(&operation, authority_company.as_deref(), &self.company)
                .map_err(Error::from)?;
            Ok(Some(StoredGrantReceipt {
                request_hash: row.try_get("request_hash")?,
                result: row.try_get::<Option<serde_json::Value>, _>("result_json")?,
            }))
        })
    }

    fn ledger<'a>(
        &'a mut self,
        entry: &'a GrantLedgerEntry<'a>,
    ) -> GrantSaveFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.ledger_actor = Some(entry.actor_id.to_owned());
            self.ledger_key = Some(entry.key.to_owned());
            self.insert_ledger(entry).await
        })
    }

    fn save_grant<'a>(
        &'a mut self,
        input: &'a GrantSaveInput,
    ) -> GrantSaveFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let expected = match (self.ledger_actor.as_deref(), self.ledger_key.as_deref()) {
                (Some(actor), Some(key)) => Some((actor, key)),
                _ => None,
            };
            event_scope(&self.company, input, expected).map_err(Error::from)?;
            let before_json = evidence_json(input.before_json.as_deref()).map_err(Error::from)?;
            let after_json = evidence_json(Some(&input.after_json))
                .map_err(Error::from)?
                .ok_or_else(|| Error::from(invalid()))?;
            let expected_version = input.plan().map_err(Error::from)?.expected_version;
            // The authoritative grant upsert. All columns are bound; no TS copy.
            let written = sqlx::query(GRANT_UPSERT_SQL)
                .bind(&input.company_id)
                .bind(&input.package_id)
                .bind(input.package_version)
                .bind(&input.state)
                .bind(input.starts_at)
                .bind(input.ends_at)
                .bind(input.version)
                .bind(&input.reason)
                .bind(&input.evidence)
                .bind(input.updated_at)
                .bind(expected_version)
                .execute(&mut *self.connection)
                .await?;
            if written.rows_affected() != 1 {
                return Err(stale().into());
            }
            // Append-only grant event carrying the exact before/after evidence.
            let changed = sqlx::query(GRANT_EVENT_SQL)
                .bind(&input.idempotency_key)
                .bind(&input.company_id)
                .bind(&input.package_id)
                .bind(&input.actor_id)
                .bind(&input.request_hash)
                .bind(before_json)
                .bind(sqlx::types::Json(after_json))
                .bind(input.updated_at)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
            if changed != 1 {
                return Err(conflict().into());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_scope_binds_operation_and_company() {
        assert!(receipt_scope(GRANT_SAVE_OPERATION, Some("company-1"), "company-1").is_ok());
        let cross_company =
            receipt_scope(GRANT_SAVE_OPERATION, Some("company-2"), "company-1").unwrap_err();
        assert_eq!(cross_company.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            cross_company.kind,
            erpx_platform_shared_server::public::FailureKind::Conflict
        );
        let cross_operation =
            receipt_scope("commercial.other", Some("company-1"), "company-1").unwrap_err();
        assert_eq!(cross_operation.code, "IDEMPOTENCY_CONFLICT");
        let missing_authority = receipt_scope(GRANT_SAVE_OPERATION, None, "company-1").unwrap_err();
        assert_eq!(missing_authority.code, "IDEMPOTENCY_CONFLICT");
    }

    fn grant_input() -> GrantSaveInput {
        GrantSaveInput {
            company_id: "company-1".to_owned(),
            package_id: "supply.receiving".to_owned(),
            package_version: 1,
            state: "active".to_owned(),
            starts_at: 1000,
            ends_at: None,
            version: 1,
            reason: "grant".to_owned(),
            evidence: "reviewed".to_owned(),
            updated_at: 1001,
            actor_id: "user-1".to_owned(),
            idempotency_key: "grant-save-key-0123456789".to_owned(),
            request_hash: "a".repeat(64),
            before_json: None,
            after_json: "{}".to_owned(),
        }
    }

    #[test]
    fn event_scope_binds_company_actor_and_key() {
        let input = grant_input();
        let expected = Some(("user-1", "grant-save-key-0123456789"));
        assert!(event_scope("company-1", &input, expected).is_ok());
        assert!(event_scope("company-2", &input, expected).is_err());
        assert!(event_scope("company-1", &input, None).is_err());
        let mut forged = grant_input();
        forged.actor_id = "user-2".to_owned();
        assert!(event_scope("company-1", &forged, expected).is_err());
        let mut forged = grant_input();
        forged.idempotency_key = "other-key-0123456789".to_owned();
        assert!(event_scope("company-1", &forged, expected).is_err());
        let mut forged = grant_input();
        forged.request_hash = "b".repeat(64);
        assert!(event_scope("company-1", &forged, expected).is_ok());
        let mut forged = grant_input();
        forged.company_id = "company-2".to_owned();
        assert!(event_scope("company-1", &forged, expected).is_err());
    }

    #[test]
    fn upsert_guards_expected_version_and_stale_is_named() {
        assert!(GRANT_UPSERT_SQL.contains("WHERE company_package_grants.version=$11"));
        let error = stale();
        assert_eq!(error.code, "STALE_PACKAGE_GRANT");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::InvalidInput
        );
        assert_eq!(grant_input().plan().unwrap().expected_version, 0);
    }

    #[test]
    fn evidence_json_rejects_invalid_and_keeps_missing() {
        assert_eq!(evidence_json(None).unwrap(), None);
        assert_eq!(
            evidence_json(Some("{\"state\":\"active\"}")).unwrap(),
            Some(serde_json::json!({"state": "active"}))
        );
        assert!(evidence_json(Some("{not json")).is_err());
        assert!(evidence_json(Some("")).is_err());
    }
}
