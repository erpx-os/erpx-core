//! PostgreSQL adapter for the native Legal operations slice.
//!
//! `view.save` runs in one caller-supplied serializable Holding transaction:
//! replay lookup, the `legal_saved_views` upsert, and the receipt/audit/
//! outbox commit share that unit. `import.preview` is pure and never reaches
//! this adapter.
use crate::{
    application::operations::{
        LegalOperationsAction, LegalOperationsPorts, OperationsError, OperationsFuture,
        execute_view_save_command, preview_import_command,
    },
    domain::{auxiliary::LegalAuxiliaryActor, legal_records::sha256_hex},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

pub struct PgLegalOperations<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgLegalOperations<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), OperationsError> {
        require_transaction(self.connection).await
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

fn stored_authority(actor: &LegalAuxiliaryActor) -> Value {
    json!({
        "companyId": actor.company_id.as_str(),
        "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
        "role": actor.role,
        "userId": actor.user_id.as_str(),
        "assignmentId": actor.assignment_id.as_str(),
    })
}

pub(crate) fn receipt_matches(
    row: &sqlx::postgres::PgRow,
    actor: &LegalAuxiliaryActor,
    request_hash: &str,
    operation: &str,
    aggregate: &str,
) -> bool {
    let text = |name: &str| row.try_get::<Option<String>, _>(name).ok().flatten();
    text("operation").as_deref() == Some(operation)
        && text("actor_id").as_deref() == Some(actor.user_id.as_str())
        && text("record_id").as_deref() == Some(aggregate)
        && text("request_hash").as_deref() == Some(request_hash)
        && authority_matches(text("authority_json").as_deref(), actor)
}

fn authority_matches(stored: Option<&str>, actor: &LegalAuxiliaryActor) -> bool {
    let Some(value) = stored.and_then(|text| serde_json::from_str::<Value>(text).ok()) else {
        return false;
    };
    let Some(authority) = value.as_object() else {
        return false;
    };
    let required = |key: &str, expected: &str| {
        authority.get(key).and_then(Value::as_str) == Some(expected)
    };
    let optional = |key: &str, expected: Option<&str>| match (authority.get(key), expected) {
        (Some(Value::Null), None) => true,
        (Some(Value::String(actual)), Some(expected)) => actual.as_str() == expected,
        _ => false,
    };
    required("companyId", actor.company_id.as_str())
        && required("userId", actor.user_id.as_str())
        && required("assignmentId", actor.assignment_id.as_str())
        && required("role", &actor.role)
        && optional(
            "branchId",
            actor.branch_id.as_ref().map(|value| value.as_str()),
        )
        && optional(
            "departmentId",
            actor.department_id.as_ref().map(|value| value.as_str()),
        )
}

fn idem_conflict() -> OperationsError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
    .into()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), OperationsError> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

impl LegalOperationsPorts for PgLegalOperations<'_> {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        _raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT operation,actor_id,record_id,request_hash,authority_json,result_json \
                 FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            if !receipt_matches(&row, actor, request_hash, operation, aggregate) {
                return Err(idem_conflict());
            }
            let raw: Option<String> = row.try_get("result_json")?;
            raw.and_then(|value| serde_json::from_str(&value).ok())
                .map(Some)
                .ok_or_else(|| {
                    conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "The retained result is unavailable.",
                    )
                    .into()
                })
        })
    }

    fn save_view<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        name: &'a str,
        query_json: &'a str,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_saved_views(company_id,user_id,name,query) \
                 VALUES($1,$2,$3,$4::jsonb) \
                 ON CONFLICT(company_id,user_id,name) DO UPDATE SET query=excluded.query",
            )
            .bind(actor.company_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(name)
            .bind(query_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        result: Value,
        now: i64,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            self.ready().await?;
            let authority = serde_json::to_string(&stored_authority(actor))
            .map_err(|_| {
                OperationsError::from(conflict(
                    "LEGAL_RECEIPT_UNAVAILABLE",
                    "The Legal command receipt is unavailable.",
                ))
            })?;
            let inserted = sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (command_id) DO NOTHING",
            )
            .bind(key.as_str())
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(request_hash)
            .bind(aggregate)
            .bind(result.to_string())
            .bind(now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if inserted != 1 {
                return Err(idem_conflict());
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,'legal',$6,$7,$5,$8,$9)",
            )
            .bind(format!("legal-audit-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(operation)
            .bind(aggregate)
            .bind(version)
            .bind(now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await?;
            let payload = serde_json::to_string(&json!({
                "id": aggregate,
                "version": version,
                "companyId": actor.company_id.as_str(),
                "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
                "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
                "result": result,
            }))
            .map_err(|_| {
                OperationsError::from(conflict(
                    "LEGAL_RECEIPT_UNAVAILABLE",
                    "The Legal command outbox is unavailable.",
                ))
            })?;
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
                 VALUES($1,$2,$3,'legal',$4,$5,$6,$7)",
            )
            .bind(format!("legal-outbox-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(operation)
            .bind(aggregate)
            .bind(version)
            .bind(payload)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(result)
        })
    }
}

/// Composition entry point for `view.save`: one serializable Holding
/// transaction, replay first, then the upsert and receipt/audit/outbox.
pub async fn execute_saved_view(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let pool = pool.clone();
    let actor = actor.clone();
    let key = key.clone();
    let request_hash = request_hash.to_owned();
    let raw = raw.clone();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let request_hash = request_hash.clone();
            let raw = raw.clone();
            Box::pin(async move {
                let mut ports = PgLegalOperations::new(connection);
                execute_view_save_command(&mut ports, &actor, &key, &request_hash, &raw, now).await
            })
        })
        .await
}

/// Composition dispatch for all ported actions. `import.preview` never
/// opens a transaction; `view.save` delegates to `execute_saved_view`; the
/// write-composing four delegate to `execute_operations_write`. This
/// wave-2 signature carries no Holding slug, so the dispatch passes the
/// Holding id as the slug fallback (slug is unread on those paths);
/// composition should prefer `execute_operations_write` with the real slug.
pub async fn execute_operations(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    match LegalOperationsAction::parse(raw).map_err(OperationsError::from)? {
        LegalOperationsAction::ViewSave => {
            execute_saved_view(pool, actor, key, request_hash, raw, now).await
        }
        LegalOperationsAction::ImportPreview => {
            preview_import_command(actor, raw).map_err(OperationsError::from)
        }
        LegalOperationsAction::ImportCommit
        | LegalOperationsAction::TemplateApply
        | LegalOperationsAction::RequestConvert
        | LegalOperationsAction::RevisionCreate => {
            let holding_slug = actor.holding_id.as_str().to_owned();
            crate::adapters::postgres_operations_write::execute_operations_write(
                pool,
                actor,
                &holding_slug,
                key,
                request_hash,
                raw,
                now,
            )
            .await
        }
    }
}

/// Capture-free construction helper for composition. The connection must
/// already be inside the caller's serializable Legal/Holding transaction.
pub fn legal_operations(connection: &mut PgConnection) -> PgLegalOperations<'_> {
    PgLegalOperations::new(connection)
}

/// Map an owner error for the transport.
pub fn legal_operations_business_error(error: OperationsError) -> BusinessError {
    match error {
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
            error
        }
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
            BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_UNAVAILABLE",
                "The Legal service is unavailable.",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn actor() -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".to_owned(),
            permissions: Vec::new(),
        }
    }

    #[test]
    fn receipt_authority_matches_only_the_stored_actor() {
        let stored = r#"{"companyId":"company","branchId":null,"departmentId":null,"role":"legal_manager","userId":"user","assignmentId":"assignment"}"#;
        assert!(authority_matches(Some(stored), &actor()));
        let mut foreign = actor();
        foreign.company_id = CompanyId::new("other-company").unwrap();
        assert!(!authority_matches(Some(stored), &foreign));
        let mut foreign = actor();
        foreign.user_id = UserId::new("other-user").unwrap();
        assert!(!authority_matches(Some(stored), &foreign));
        assert!(!authority_matches(None, &actor()));
        assert!(!authority_matches(Some("not-json"), &actor()));
        assert!(!authority_matches(Some(r#"{"companyId":"company"}"#), &actor()));
        let malformed = r#"{"companyId":"company","branchId":1,"departmentId":null,"role":"legal_manager","userId":"user","assignmentId":"assignment"}"#;
        assert!(!authority_matches(Some(malformed), &actor()));
        let with_extra = r#"{"companyId":"company","branchId":null,"departmentId":null,"role":"legal_manager","userId":"user","assignmentId":"assignment","permissions":["legal.manage"]}"#;
        assert!(authority_matches(Some(with_extra), &actor()));
    }
}
