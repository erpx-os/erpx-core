//! Owner Postgres backend for the native Marketing workflow commit. The
//! admitted statement family and the receipt/audit/outbox ledger execute in a
//! single serializable owner unit opened by this crate. No caller SQL, no second
//! transaction and no TypeScript writer exist on this path.
use crate::adapters::link_cost::MarketingCostLinkCommitPort;
use crate::adapters::native_commit_http::{
    CONTEXT_ASSIGNMENT_HEADER, CONTEXT_COMPANY_HEADER, CONTEXT_USER_HEADER, NativeCommitBackend,
    NativeCommitCommand, NativeCommitFuture, NativeCommitRequest, NativeCommitResponse,
    context_header,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::{Map, Value, json};
use sqlx::postgres::PgArguments;
use sqlx::postgres::PgRow;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Column, Connection, PgConnection, Row};
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_NATIVE_COMMIT_UNAVAILABLE",
        "The native Marketing commit is unavailable.",
    )
}
fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(value) => value,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind(query: BoundQuery<'_>, value: Value) -> BoundQuery<'_> {
    match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text),
        Value::Array(items) => {
            if items.iter().all(|item| matches!(item, Value::String(_))) {
                query.bind(
                    items
                        .into_iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>(),
                )
            } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                query.bind(
                    items
                        .into_iter()
                        .filter_map(|item| item.as_i64())
                        .collect::<Vec<_>>(),
                )
            } else {
                query.bind(Value::Array(items).to_string())
            }
        }
        Value::Object(_) => query.bind(value.to_string()),
    }
}

fn row_json(row: &PgRow) -> Value {
    let mut object = Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = row
            .try_get::<Option<i64>, _>(name)
            .ok()
            .flatten()
            .map(Value::from)
            .or_else(|| {
                row.try_get::<Option<f64>, _>(name)
                    .ok()
                    .flatten()
                    .map(Value::from)
            })
            .or_else(|| {
                row.try_get::<Option<bool>, _>(name)
                    .ok()
                    .flatten()
                    .map(Value::from)
            })
            .or_else(|| {
                row.try_get::<Option<String>, _>(name)
                    .ok()
                    .flatten()
                    .map(Value::from)
            })
            .unwrap_or(Value::Null);
        object.insert(name.to_owned(), value);
    }
    Value::Object(object)
}

async fn execute_statement(
    connection: &mut PgConnection,
    sql: &'static str,
    values: Vec<Value>,
) -> Result<Vec<Value>, BusinessError> {
    if !connection.is_in_transaction() {
        return Err(unavailable());
    }
    let mut query = sqlx::query(AssertSqlSafe(sql));
    for value in values {
        query = bind(query, value);
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_json).collect())
}

struct LedgerWrite<'a> {
    key: &'a str,
    user: &'a str,
    assignment: &'a str,
    company: &'a str,
    now: i64,
    command: &'a NativeCommitCommand,
    rows: u64,
}

async fn write_ledger(
    connection: &mut PgConnection,
    ledger: LedgerWrite<'_>,
) -> Result<Value, BusinessError> {
    let LedgerWrite {
        key,
        user,
        assignment,
        company,
        now,
        command,
        rows,
    } = ledger;
    if !connection.is_in_transaction() {
        return Err(unavailable());
    }
    let result_json = command.result.to_string();
    let authority_json = command.authority.to_string();
    let record_version = command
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
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO UPDATE SET operation=excluded.operation,request_hash=excluded.request_hash,result_json=excluded.result_json \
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
    .fetch_one(&mut *connection)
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
    .bind(format!("marketing-native-commit-audit-{key}"))
    .bind(key)
    .bind(user)
    .bind(assignment)
    .bind(&command.operation)
    .bind(record_type)
    .bind(&command.record_id)
    .bind(record_version)
    .bind(&command.operation)
    .bind(now)
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("marketing-native-commit-outbox-{key}"))
    .bind(key)
    .bind(&command.operation)
    .bind(record_type)
    .bind(&command.record_id)
    .bind(record_version)
    .bind(&result_json)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let _ = (company, rows);
    Ok(json!({"kind": command.kind, "rows": rows}))
}

/// Admitted commit on the caller's connection: primary statement,
/// follow-ups and the receipt/audit/outbox ledger in the caller's
/// unit, mirroring `PgMarketingCommitBackend::execute` without
/// opening a second transaction.
pub(crate) async fn execute_commit_on_connection(
    connection: &mut PgConnection,
    command: &NativeCommitCommand,
    key: &str,
    user: &str,
    assignment: &str,
    company: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    let primary =
        crate::adapters::native_command_sql::statement(&command.kind).ok_or_else(unavailable)?;
    execute_statement(connection, primary.sql, command.values.clone()).await?;
    let mut rows = 1_u64;
    for followup in &command.statements {
        let statement = crate::adapters::native_command_sql::statement(&followup.kind)
            .ok_or_else(unavailable)?;
        execute_statement(connection, statement.sql, followup.values.clone()).await?;
        rows += 1;
    }
    write_ledger(
        connection,
        LedgerWrite {
            key,
            user,
            assignment,
            company,
            now,
            command,
            rows,
        },
    )
    .await
}

/// On-connection cost-link commit port for the exact-path backend:
/// runs the admitted `marketing_stmt_6` envelope inside the caller's
/// purchase-bracketed unit.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgMarketingCostLinkCommitPort;

impl PgMarketingCostLinkCommitPort {
    pub fn new() -> Self {
        Self
    }
}

impl MarketingCostLinkCommitPort for PgMarketingCostLinkCommitPort {
    fn commit_cost_link<'a>(
        &'a self,
        c: &'a mut PgConnection,
        command: &'a NativeCommitCommand,
        key: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async move {
            execute_commit_on_connection(c, command, key, user_id, assignment_id, company_id, now)
                .await
                .map_err(PgTransactionError::Business)
        })
    }
}

/// Composition constructs this backend with the registered Holding pool.
pub struct PgMarketingCommitBackend<C> {
    pool: DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PgMarketingCommitBackend<C> {
    pub fn new(pool: DatabasePool, clock: Arc<C>) -> Self {
        Self { pool, clock }
    }
}

impl<C: Clock + Send + Sync + 'static> NativeCommitBackend for PgMarketingCommitBackend<C> {
    fn execute<'a>(&'a self, request: NativeCommitRequest<'a>) -> NativeCommitFuture<'a> {
        Box::pin(async move {
            let company = context_header(request.headers, CONTEXT_COMPANY_HEADER)
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "MARKETING_NATIVE_COMPANY_REQUIRED",
                        "The current Company context is unavailable.",
                    )
                })?
                .to_owned();
            let user = context_header(request.headers, CONTEXT_USER_HEADER)
                .unwrap_or_default()
                .to_owned();
            let assignment = context_header(request.headers, CONTEXT_ASSIGNMENT_HEADER)
                .unwrap_or_default()
                .to_owned();
            let command = request.command.clone();
            let key = request.key.as_str().to_owned();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            let kind = command.kind.clone();
            let company_context = company.clone();
            let pool = self.pool.clone();
            let result = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    let key = key.clone();
                    let user = user.clone();
                    let assignment = assignment.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        let primary = crate::adapters::native_command_sql::statement(&command.kind)
                            .ok_or_else(unavailable)?;
                        execute_statement(&mut *connection, primary.sql, command.values.clone())
                            .await?;
                        let mut rows = 1_u64;
                        for followup in &command.statements {
                            let statement =
                                crate::adapters::native_command_sql::statement(&followup.kind)
                                    .ok_or_else(unavailable)?;
                            execute_statement(
                                &mut *connection,
                                statement.sql,
                                followup.values.clone(),
                            )
                            .await?;
                            rows += 1;
                        }
                        write_ledger(
                            &mut *connection,
                            LedgerWrite {
                                key: &key,
                                user: &user,
                                assignment: &assignment,
                                company: &company,
                                now,
                                command: &command,
                                rows,
                            },
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)?;
            Ok(NativeCommitResponse {
                data: result,
                context: json!({"companyId": company_context, "kind": kind}),
            })
        })
    }
}
