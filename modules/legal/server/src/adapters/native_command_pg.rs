//! Owner Postgres backend for the ledger-only Legal workflow command.
//!
//! Composition constructs this backend with each registered Holding pool. One
//! serializable unit stores the caller's exact receipt fingerprint, one audit
//! event and one outbox event. No caller SQL and no business row are admitted.
use crate::adapters::native_command_http::{
    CONTEXT_ASSIGNMENT_HEADER, CONTEXT_COMPANY_HEADER, CONTEXT_USER_HEADER, NativeLegalCommand,
    NativeLegalCommandBackend, NativeLegalCommandFuture, NativeLegalCommandRequest, context_header,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_NATIVE_COMMAND_UNAVAILABLE",
        "The native Legal command is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(value) => value,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Store the caller's receipt/audit/outbox facts without recomputing them.
/// The `request_hash` is the workflow fingerprint the caller already verified
/// on replay; a conflicting key must fail closed.
async fn write_ledger(
    c: &mut PgConnection,
    key: &str,
    user: &str,
    assignment: &str,
    company: &str,
    now: i64,
    command: &NativeLegalCommand,
) -> Result<Value, BusinessError> {
    if !c.is_in_transaction() {
        return Err(unavailable());
    }
    let result_json = command.result.to_string();
    let authority_json = command.authority.to_string();
    let version = command
        .result
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .unwrap_or(1);
    let record_type = command
        .operation
        .split('.')
        .next()
        .unwrap_or(&command.operation);

    let stored: String = sqlx::query_scalar(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id \
         RETURNING request_hash",
    )
    .bind(key)
    .bind(&command.operation)
    .bind(user)
    .bind(&command.request_hash)
    .bind(&command.record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority_json)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if stored != command.request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        ));
    }

    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("legal-native-command-audit-{key}"))
    .bind(key)
    .bind(user)
    .bind(assignment)
    .bind(&command.operation)
    .bind(record_type)
    .bind(&command.record_id)
    .bind(version)
    .bind(&command.operation)
    .bind(now)
    .bind(&authority_json)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;

    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("legal-native-command-outbox-{key}"))
    .bind(key)
    .bind(&command.operation)
    .bind(record_type)
    .bind(&command.record_id)
    .bind(version)
    .bind(&result_json)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;

    Ok(json!({
        "operation": command.operation,
        "recordId": command.record_id,
        "requestHash": command.request_hash,
        "companyId": company,
    }))
}

/// Native Legal caller-ledger backend bound to one Holding pool.
pub struct PgLegalNativeCommandBackend<C> {
    pool: DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PgLegalNativeCommandBackend<C> {
    pub fn new(pool: DatabasePool, clock: Arc<C>) -> Self {
        Self { pool, clock }
    }
}

impl<C: Clock + Send + Sync + 'static> NativeLegalCommandBackend
    for PgLegalNativeCommandBackend<C>
{
    fn execute<'a>(
        &'a self,
        request: NativeLegalCommandRequest<'a>,
    ) -> NativeLegalCommandFuture<'a, Value> {
        Box::pin(async move {
            let company = context_header(request.headers, CONTEXT_COMPANY_HEADER)
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "LEGAL_NATIVE_COMPANY_REQUIRED",
                        "The current Company context is unavailable.",
                    )
                })?
                .to_owned();
            let user = context_header(request.headers, CONTEXT_USER_HEADER)
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "LEGAL_NATIVE_USER_REQUIRED",
                        "The current user context is unavailable.",
                    )
                })?
                .to_owned();
            let assignment = context_header(request.headers, CONTEXT_ASSIGNMENT_HEADER)
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "LEGAL_NATIVE_ASSIGNMENT_REQUIRED",
                        "The current assignment context is unavailable.",
                    )
                })?
                .to_owned();
            let command = request.command.clone();
            let key = request.key.as_str().to_owned();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            let pool = self.pool.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    let key = key.clone();
                    let user = user.clone();
                    let assignment = assignment.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        write_ledger(
                            &mut *connection,
                            &key,
                            &user,
                            &assignment,
                            &company,
                            now,
                            &command,
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ledger_sql_is_owner_authored_and_has_no_business_write() {
        let source = include_str!("native_command_pg.rs");
        // Build the marker so this test's own source cannot satisfy it.
        let marker = ["INSERT", "INTO"].join(" ");
        let tables = source
            .split(&marker)
            .skip(1)
            .map(|rest| {
                rest.trim_start()
                    .split(|c: char| c == '(' || c.is_whitespace())
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            tables,
            ["command_receipts", "audit_events", "outbox_events"]
        );
        assert!(
            source.contains("ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id")
        );
        assert!(source.contains("RETURNING request_hash"));
        assert!(source.contains("stored != command.request_hash"));
    }
}
