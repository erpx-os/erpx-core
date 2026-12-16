//! PostgreSQL adapter for native evidence upload/download.
//!
//! Reads mirror the owner-write kinds `evidence_scoped_read`,
//! `evidence_existing_read`, `billing_account_exists`; retention mirrors
//! `evidence_retain`, `evidence_storage_ledger`, `evidence_scan_attempt`,
//! `evidence_event_quarantined` in `billing_owner_write.rs`. The caller owns
//! the serializable Control transaction; no commit happens here.
use crate::adapters::access_event_postgres::append_access_event;
use crate::application::BillingFuture;
use crate::application::evidence_transfer::{BillingEvidenceTransferRepository, RetainQuarantine};
use crate::domain::access_event::{AccessOutcome, ValidatedAccessEvent};
use crate::domain::actor::BillingActor;
use crate::domain::evidence_transfer::EvidenceSource;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub const RETAIN_SQL: &str = "INSERT INTO billing_evidence(id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO NOTHING";
pub const LEDGER_SQL: &str = "INSERT INTO billing_evidence_storage_ledger(id,evidence_id,holding_id,object_key,bytes,state,created_at,updated_at) SELECT $1,id,holding_id,object_key,size,'stored',$2,$2 FROM billing_evidence WHERE id=$3 ON CONFLICT(object_key) DO NOTHING";
pub const SCAN_ATTEMPT_SQL: &str = "INSERT INTO billing_evidence_scan_attempts(id,evidence_id,attempt,state,created_at) VALUES($1,$2,1,'pending',$3) ON CONFLICT(evidence_id,attempt) DO NOTHING";
pub const EVENT_QUARANTINED_SQL: &str = "INSERT INTO billing_evidence_events(id,evidence_id,holding_id,actor,action,details_json,created_at) VALUES($1,$2,$3,$4,'file.quarantined',$5,$6) ON CONFLICT(id) DO NOTHING";
pub const SCOPED_READ_SQL: &str = "SELECT * FROM billing_evidence WHERE id=$1 AND holding_id=$2";
pub const EXISTING_READ_SQL: &str = "SELECT * FROM billing_evidence WHERE id=$1";
pub const ACCOUNT_EXISTS_SQL: &str = "SELECT 1 FROM billing_accounts WHERE holding_id=$1";

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("BILLING_COMMAND_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("BILLING_COMMAND_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn source(row: &sqlx::postgres::PgRow) -> Result<EvidenceSource, Error> {
    Ok(EvidenceSource {
        id: row.try_get("id")?,
        holding_id: row.try_get("holding_id")?,
        object_key: row.try_get("object_key")?,
        size: i64::from(row.try_get::<i32, _>("size")?),
        sha256: row.try_get("sha256")?,
        source_state: row.try_get("source_state")?,
        mime: row.try_get("mime")?,
        filename: row.try_get("filename")?,
    })
}

pub struct PgBillingEvidenceTransfer<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgBillingEvidenceTransfer<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl BillingEvidenceTransferRepository for PgBillingEvidenceTransfer<'_> {
    type Error = Error;

    fn digest_text<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn digest_bytes<'a>(&'a mut self, bytes: &'a [u8]) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar("SELECT encode(sha256($1),'hex')")
                .bind(bytes)
                .fetch_one(&mut *self.connection)
                .await?)
        })
    }

    fn scoped_evidence<'a>(
        &'a mut self,
        evidence_id: &'a str,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(SCOPED_READ_SQL)
                .bind(evidence_id)
                .bind(holding.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref().map(source).transpose()
        })
    }

    fn existing_evidence<'a>(
        &'a mut self,
        evidence_id: &'a str,
    ) -> BillingFuture<'a, Option<EvidenceSource>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(EXISTING_READ_SQL)
                .bind(evidence_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref().map(source).transpose()
        })
    }

    fn billing_account_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, i32>(ACCOUNT_EXISTS_SQL)
                .bind(holding.as_str())
                .fetch_optional(&mut *self.connection)
                .await?
                .is_some())
        })
    }

    fn retain_quarantine<'a>(
        &'a mut self,
        facts: &'a RetainQuarantine<'a>,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(RETAIN_SQL)
                .bind(facts.id)
                .bind(facts.holding_id)
                .bind(facts.filename)
                .bind(facts.mime)
                .bind(facts.size)
                .bind(facts.sha)
                .bind(facts.actor_id)
                .bind(facts.now.get())
                .bind(facts.object_key)
                .bind(facts.detected)
                .bind("quarantined")
                .execute(&mut *self.connection)
                .await?;
            sqlx::query(LEDGER_SQL)
                .bind(format!("billing-storage-{}", facts.id))
                .bind(facts.now.get())
                .bind(facts.id)
                .execute(&mut *self.connection)
                .await?;
            sqlx::query(SCAN_ATTEMPT_SQL)
                .bind(format!("billing-scan-{}", facts.id))
                .bind(facts.id)
                .bind(facts.now.get())
                .execute(&mut *self.connection)
                .await?;
            let details = serde_json::json!({
                "sha256": facts.sha,
                "bytes": facts.size,
                "detectedMime": facts.detected,
            })
            .to_string();
            sqlx::query(EVENT_QUARANTINED_SQL)
                .bind(format!("billing-event-{}", facts.id))
                .bind(facts.id)
                .bind(facts.holding_id)
                .bind(facts.actor_id)
                .bind(details)
                .bind(facts.now.get())
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn append_access<'a>(
        &'a mut self,
        event: &'a ValidatedAccessEvent,
        actor: &'a BillingActor,
        target: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let _ = AccessOutcome::Allowed;
            append_access_event(&mut *self.connection, target, actor, event, now).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_mirrors_owner_write_kinds() {
        assert!(RETAIN_SQL.contains("INSERT INTO billing_evidence(id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state)"));
        assert!(RETAIN_SQL.contains("ON CONFLICT(id) DO NOTHING"));
        assert!(LEDGER_SQL.contains("billing_evidence_storage_ledger"));
        assert!(LEDGER_SQL.contains("ON CONFLICT(object_key) DO NOTHING"));
        assert!(SCAN_ATTEMPT_SQL.contains("billing_evidence_scan_attempts"));
        assert!(EVENT_QUARANTINED_SQL.contains("'file.quarantined'"));
        assert_eq!(SCOPED_READ_SQL, "SELECT * FROM billing_evidence WHERE id=$1 AND holding_id=$2");
        assert_eq!(EXISTING_READ_SQL, "SELECT * FROM billing_evidence WHERE id=$1");
        assert_eq!(ACCOUNT_EXISTS_SQL, "SELECT 1 FROM billing_accounts WHERE holding_id=$1");
    }
}
