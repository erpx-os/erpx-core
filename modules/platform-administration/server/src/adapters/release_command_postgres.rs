//! Owner Postgres adapter for native Platform Administration release commands.
//!
//! This is the only place in the migrated path that holds executable SQL text for
//! admitted statements. It runs each admitted statement and its positional
//! values on the caller-owned serializable connection, then writes the
//! workflow-compatible receipt/audit/outbox ledger in that same unit. It never
//! opens a transaction, never mints authority and never accepts caller SQL.
use crate::adapters::owner_write_postgres::PgOwnerWrite;
use crate::adapters::release_command_http::{
    ReleaseCommandHttpBackend, ReleaseCommandHttpFuture, ReleaseCommandHttpRequest,
    ReleaseCommandHttpResponse,
};
use crate::application::release_command::{
    ReleaseCommandFuture, ReleaseCommandRepository, execute_release_command,
};
use crate::domain::release_command::{self, ReleaseCommand};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::Connection;
use sqlx::PgConnection;
use std::sync::Arc;

pub(crate) type Error = PgTransactionError<BusinessError>;

/// Adapter bound to one caller-owned connection for the lifetime of a command.
pub struct PgReleaseCommandRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgReleaseCommandRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl ReleaseCommandRepository for PgReleaseCommandRepository<'_> {
    fn execute<'a>(
        &'a mut self,
        kind: &'a str,
        values: &'a [Value],
        _key: &'a str,
    ) -> ReleaseCommandFuture<'a, u64> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(release_command::unavailable());
            }
            let sql = PgOwnerWrite::sql(kind)?;
            let mut query = sqlx::query(sql);
            for value in values {
                query = bind_one(query, value.clone());
            }
            let result = query
                .execute(&mut *self.connection)
                .await
                .map_err(|_| release_command::unavailable())?;
            Ok(result.rows_affected())
        })
    }
}

fn bind_one<'q>(
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: Value,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text),
        other => query.bind(other.to_string()),
    }
}

fn invalid() -> Error {
    release_command::invalid().into()
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => release_command::unavailable(),
    }
}

struct Ledger<'a> {
    key: &'a str,
    actor: &'a str,
    assignment: &'a str,
    company: &'a str,
    now: i64,
    command: &'a ReleaseCommand,
    rows: u64,
}

/// Write the workflow-compatible receipt, audit and outbox rows on the same
/// serializable unit as the owner statements. The stored fingerprint is
/// compared so a key can never be replayed for a different request.
async fn write_ledger(
    connection: &mut PgConnection,
    ledger: Ledger<'_>,
) -> Result<Value, Error> {
    let Ledger {
        key,
        actor,
        assignment,
        company,
        now,
        command,
        rows,
    } = ledger;
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PLATFORM_RELEASE_UNIT_REQUIRED",
            "The native release unit is unavailable.",
        )
        .into());
    }
    let operation = command.operation.clone();
    let record_id = command.record_id.clone();
    let request_hash = command.request_hash.clone();
    let result_json = serde_json::to_string(&command.result).map_err(|_| invalid())?;
    let authority_json = serde_json::to_string(&command.authority).map_err(|_| invalid())?;
    let record_version = command
        .result
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .unwrap_or(1);
    let record_type = operation
        .split('.')
        .next()
        .unwrap_or(operation.as_str())
        .to_owned();

    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(&operation)
    .bind(actor)
    .bind(&request_hash)
    .bind(&record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }

    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
    )
    .bind(format!("platform-release-audit-{key}"))
    .bind(key)
    .bind(actor)
    .bind(assignment)
    .bind(&operation)
    .bind(&record_type)
    .bind(&record_id)
    .bind(record_version)
    .bind(now)
    .execute(&mut *connection)
    .await?;

    let payload = json!({
        "authority": command.authority,
        "id": record_id,
        "rows": rows,
        "companyId": company,
        "version": record_version,
        "result": command.result,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("platform-release-outbox-{key}"))
    .bind(key)
    .bind(&operation)
    .bind(&record_type)
    .bind(&command.record_id)
    .bind(record_version)
    .bind(&payload)
    .bind(now)
    .execute(&mut *connection)
    .await?;

    serde_json::from_str(&result_json).map_err(|_| invalid())
}

fn header<'a>(
    headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    name: &str,
) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
}

/// Wall-clock source used only when a caller omits `now`.
pub struct SystemReleaseClock;

impl Clock for SystemReleaseClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or(0),
        )
    }
}

/// Self-contained backend bound to one caller Holding pool. It executes the
/// admitted statement family and the workflow-compatible ledger in a single
/// serializable unit: no second transaction, no TypeScript writer and no caller
/// SQL.
pub struct PgReleaseCommandBackend<C> {
    pool: DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PgReleaseCommandBackend<C> {
    pub fn new(pool: DatabasePool, clock: Arc<C>) -> Self {
        Self { pool, clock }
    }
}

impl<C: Clock + Send + Sync + 'static> ReleaseCommandHttpBackend for PgReleaseCommandBackend<C> {
    fn execute<'a>(&'a self, request: ReleaseCommandHttpRequest<'a>) -> ReleaseCommandHttpFuture<'a> {
        Box::pin(async move {
            let company = header(request.headers, "x-erpx-context-company")
                .or_else(|| {
                    request
                        .command
                        .authority
                        .get("companyId")
                        .and_then(Value::as_str)
                })
                .ok_or_else(release_command::context_invalid)?
                .to_owned();
            if company.is_empty() || company.chars().count() > 200 {
                return Err(release_command::context_invalid());
            }
            let actor = header(request.headers, "x-erpx-context-user")
                .unwrap_or("system")
                .to_owned();
            let assignment = header(request.headers, "x-erpx-context-assignment")
                .unwrap_or("")
                .to_owned();
            let command = request.command.clone();
            let key = request.key.as_str().to_owned();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            let kind = command.kind.clone();
            let context_company = company.clone();
            let pool = self.pool.clone();
            let written = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    let key = key.clone();
                    let company = company.clone();
                    let actor = actor.clone();
                    let assignment = assignment.clone();
                    Box::pin(async move {
                        let rows = {
                            let mut repository = PgReleaseCommandRepository::new(connection);
                            execute_release_command(&command, &key, &mut repository)
                                .await?
                                .rows
                        };
                        write_ledger(
                            connection,
                            Ledger {
                                key: &key,
                                actor: &actor,
                                assignment: &assignment,
                                company: &company,
                                now,
                                command: &command,
                                rows,
                            },
                        )
                        .await
                    })
                })
                .await
                .map_err(business)?;
            Ok(ReleaseCommandHttpResponse {
                data: written,
                context: json!({"companyId": context_company, "kind": kind}),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistence_failures_are_reported_as_unavailable() {
        let error = PgTransactionError::<BusinessError>::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new("probe"),
        );
        assert_eq!(business(error).code, "PLATFORM_RELEASE_COMMAND_UNAVAILABLE");
    }
}
