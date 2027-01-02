//! Owner Postgres backend for the native Marketing workflow commit. The
//! admitted statement family and the receipt/audit/outbox ledger execute in a
//! single serializable owner unit opened by this crate. No caller SQL, no second
//! transaction and no TypeScript writer exist on this path.
use crate::workspace::adapters::link_cost::MarketingCostLinkCommitPort;
use crate::native::adapters::native_commit_http::{
    NativeCommitBackend, NativeCommitCommand, NativeCommitFuture, NativeCommitRequest,
    NativeCommitResponse,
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
fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn actor_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACTOR_CONTEXT_REQUIRED",
        "Use the validated current actor context.",
    )
}

fn scope_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACTOR_SCOPE_FORBIDDEN",
        "The requested scope is outside the current actor context.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_NATIVE_COMMIT_INVALID",
        "Use one bounded native Marketing commit.",
    )
}

fn receipt_matches(stored_actor: &str, authority: &Value, user: &str, company: &str) -> bool {
    stored_actor == user
        && authority.get("companyId").and_then(Value::as_str) == Some(company)
}

async fn lock_and_receipt(
    connection: &mut PgConnection,
    command: &NativeCommitCommand,
    key: &str,
    user: &str,
    company: &str,
) -> Result<Option<Value>, BusinessError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("marketing-command:{key}"))
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let row = sqlx::query(
        "SELECT request_hash,operation,record_id,actor_id,authority_json,result_json FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_hash: String = row.try_get("request_hash").map_err(|_| unavailable())?;
    let stored_operation: String = row.try_get("operation").map_err(|_| unavailable())?;
    let stored_record: String = row.try_get("record_id").map_err(|_| unavailable())?;
    if stored_hash != command.request_hash
        || stored_operation != command.operation
        || stored_record != command.record_id
    {
        return Err(conflict());
    }
    let stored_actor: String = row.try_get("actor_id").map_err(|_| unavailable())?;
    let authority_json: Option<String> = row.try_get("authority_json").map_err(|_| unavailable())?;
    let Some(authority_json) = authority_json else {
        return Err(scope_forbidden());
    };
    let stored_authority: Value =
        serde_json::from_str(&authority_json).map_err(|_| unavailable())?;
    if !receipt_matches(&stored_actor, &stored_authority, user, company) {
        return Err(scope_forbidden());
    }
    let result_json: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
    let result_json = result_json.ok_or_else(unavailable)?;
    let stored = serde_json::from_str::<Value>(&result_json).map_err(|_| unavailable())?;
    Ok(Some(stored))
}

fn check_identity(command: &NativeCommitCommand, company: &str, user: &str, assignment: &str) -> Result<(), BusinessError> {
    if company.is_empty() || user.is_empty() || assignment.is_empty() {
        return Err(actor_required());
    }
    if let Some(index) = crate::native::adapters::native_command_sql::company_bind(&command.kind)
        && command.values.get(index).and_then(Value::as_str) != Some(company)
    {
        return Err(scope_forbidden());
    }
    for followup in &command.statements {
        if let Some(index) = crate::native::adapters::native_command_sql::company_bind(&followup.kind)
            && followup.values.get(index).and_then(Value::as_str) != Some(company)
        {
            return Err(scope_forbidden());
        }
    }
    Ok(())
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

fn bind_int(query: BoundQuery<'_>, value: Value) -> Result<BoundQuery<'_>, BusinessError> {
    let parsed = match &value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    match parsed {
        Some(integer) => Ok(query.bind(integer)),
        None => Err(invalid()),
    }
}

async fn verify_candidate_ownership(
    connection: &mut PgConnection,
    sql: &'static str,
    values: &[Value],
    company: &str,
) -> Result<(), BusinessError> {
    let Some(index) = crate::native::adapters::native_command_sql::candidate_bind_for_sql(sql) else {
        return Ok(());
    };
    let Some(candidate) = values.get(index).and_then(Value::as_str) else {
        return Err(scope_forbidden());
    };
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM marketing_lead_candidates WHERE id=$1 AND company_id=$2)",
    )
    .bind(candidate)
    .bind(company)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if owned {
        Ok(())
    } else {
        Err(scope_forbidden())
    }
}

async fn execute_statement(
    connection: &mut PgConnection,
    sql: &'static str,
    values: Vec<Value>,
    company: &str,
) -> Result<Vec<Value>, BusinessError> {
    if !connection.is_in_transaction() {
        return Err(unavailable());
    }
    verify_candidate_ownership(connection, sql, &values, company).await?;
    let int_binds = crate::native::adapters::native_command_sql::int_binds_for_sql(sql);
    let mut query = sqlx::query(AssertSqlSafe(sql));
    for (index, value) in values.into_iter().enumerate() {
        query = if int_binds.contains(&index) {
            bind_int(query, value)?
        } else {
            bind(query, value)
        };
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
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(key)
    .bind(&command.operation)
    .bind(user)
    .bind(&command.request_hash)
    .bind(&command.record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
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
    check_identity(command, company, user, assignment)?;
    if let Some(stored) = lock_and_receipt(connection, command, key, user, company).await? {
        return Ok(stored);
    }
    let primary =
        crate::native::adapters::native_command_sql::statement(&command.kind).ok_or_else(unavailable)?;
    execute_statement(connection, primary.sql, command.values.clone(), company).await?;
    let mut rows = 1_u64;
    for followup in &command.statements {
        let statement = crate::native::adapters::native_command_sql::statement(&followup.kind)
            .ok_or_else(unavailable)?;
        execute_statement(connection, statement.sql, followup.values.clone(), company).await?;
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
            let actor =
                crate::native::adapters::actor_context::ActorContext::required(request.headers, true)?;
            crate::native::adapters::native_commit_http::check_actor_authority(request.command, &actor)?;
            let company = actor.company_id.clone();
            let user = actor.require_user()?.to_owned();
            let assignment = actor.require_assignment()?.to_owned();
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
                        if let Some(stored) = lock_and_receipt(
                            &mut *connection,
                            &command,
                            &key,
                            &user,
                            &company,
                        )
                        .await?
                        {
                            return Ok(stored);
                        }
                        let primary = crate::native::adapters::native_command_sql::statement(&command.kind)
                            .ok_or_else(unavailable)?;
                        execute_statement(
                            &mut *connection,
                            primary.sql,
                            command.values.clone(),
                            &company,
                        )
                        .await?;
                        let mut rows = 1_u64;
                        for followup in &command.statements {
                            let statement =
                                crate::native::adapters::native_command_sql::statement(&followup.kind)
                                    .ok_or_else(unavailable)?;
                            execute_statement(
                                &mut *connection,
                                statement.sql,
                                followup.values.clone(),
                                &company,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::adapters::native_commit_http::NativeFollowup;

    fn command() -> NativeCommitCommand {
        NativeCommitCommand {
            kind: "marketing_stmt_6".to_owned(),
            values: vec![json!("id"), json!("c"), json!("camp"), json!("line"), json!("evidence"), json!("user-1"), json!(1)],
            now: 1,
            operation: "marketing.campaign.link-cost".to_owned(),
            record_id: "campaign-cost-key".to_owned(),
            request_hash: "a".repeat(64),
            result: json!({"id": "campaign-cost-key"}),
            authority: json!({"companyId": "c"}),
            statements: Vec::new(),
        }
    }

    #[test]
    fn identity_rejects_foreign_company_followups() {
        let mut followup = command();
        followup.statements = vec![NativeFollowup {
            kind: "marketing_stmt_2".to_owned(),
            values: vec![
                json!("candidate-1"),
                json!("other"),
                json!(null),
                json!(null),
                json!("form-1"),
                json!(1),
                json!("name"),
                json!("detail"),
                json!("consent"),
                json!(null),
                json!(null),
                json!(1),
                json!(1),
            ],
        }];
        assert_eq!(
            check_identity(&followup, "c", "user-1", "assignment-1")
                .unwrap_err()
                .code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        followup.statements[0].values[1] = json!("c");
        assert!(check_identity(&followup, "c", "user-1", "assignment-1").is_ok());
    }

    #[test]
    fn receipt_match_requires_stored_actor_and_company() {
        let authority = json!({"companyId": "c", "userId": "user-1"});
        assert!(receipt_matches("user-1", &authority, "user-1", "c"));
        assert!(!receipt_matches("user-2", &authority, "user-1", "c"));
        assert!(!receipt_matches("user-1", &authority, "user-1", "other"));
        assert!(!receipt_matches("user-1", &json!({}), "user-1", "c"));
    }

    #[test]
    fn unparseable_declared_integer_is_invalid_input() {
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        let error = bind_int(query, json!("not-a-number")).err().unwrap();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "MARKETING_NATIVE_COMMIT_INVALID");
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        assert!(bind_int(query, json!("42")).is_ok());
    }
}
