use crate::adapters::owner_write_http::{
    AgentPlanExecutePort, AgentPlanExecuteRequest, OwnerWriteFuture,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Connection, PgPool, Row, TypeInfo};
use std::collections::BTreeMap;

pub const MAX_ROWS: usize = 500;
pub const MAX_TEXT: usize = 1_048_576;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "AGENT_PLAN_EXECUTE_INVALID",
        "Use one executable planned Agent statement.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AGENT_PLAN_EXECUTE_UNAVAILABLE",
        "The Agent plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AGENT_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Agent plan lock requires the caller's transaction.",
    )
}

pub fn head(sql: &str) -> &str {
    sql.trim_start()
}

pub fn returns_rows(sql: &str) -> bool {
    let sql = head(sql);
    sql.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || sql
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
}

pub fn is_lock(sql: &str) -> bool {
    head(sql)
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("lock"))
}

pub fn is_guard(sql: &str) -> bool {
    !returns_rows(sql) && !is_lock(sql)
}

pub fn is_lock_sql(sql: &str) -> bool {
    if is_lock(sql) {
        return true;
    }
    let lowered = sql.to_ascii_lowercase();
    lowered.contains("for share") || lowered.contains("pg_advisory_xact_lock")
}

pub fn guard_sql(sql: &str) -> String {
    format!("SELECT ({sql}) AS \"value\"")
}

pub fn pg_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                out.push(character);
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == character {
                        if chars.peek() == Some(&character) {
                            out.push(chars.next().unwrap());
                            continue;
                        }
                        break;
                    }
                }
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(character),
        }
    }
    out
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(int) = number.as_u64() {
                    arguments.add(int as i64).map_err(|_| invalid())?;
                } else {
                    arguments
                        .add(number.as_f64().unwrap_or(0.0))
                        .map_err(|_| invalid())?;
                }
            }
            Value::String(text) => {
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text.clone()).map_err(|_| invalid())?
            }
            other => arguments.add(other.to_string()).map_err(|_| invalid())?,
        }
    }
    Ok(arguments)
}

fn cell(
    row: &sqlx::postgres::PgRow,
    column: &sqlx::postgres::PgColumn,
) -> Result<Value, BusinessError> {
    let name = column.name();
    if column.type_info().name().eq_ignore_ascii_case("void") {
        return Ok(Value::Null);
    }
    match column.type_info().name() {
        "BOOL" => Ok(row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "INT2" => Ok(row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| unavailable())?
            .map(|v| Value::from(i64::from(v)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|v| Value::from(i64::from(v)))
            .unwrap_or(Value::Null)),
        "INT8" => Ok(row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "FLOAT4" | "FLOAT8" => {
            let raw = row
                .try_get::<Option<f64>, _>(name)
                .map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(v) => serde_json::Number::from_f64(v)
                    .map(Value::Number)
                    .ok_or_else(unavailable),
            }
        }
        "JSON" | "JSONB" => Ok(row
            .try_get::<Option<Value>, _>(name)
            .map_err(|_| unavailable())?
            .unwrap_or(Value::Null)),
        _ => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(int)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(int));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return serde_json::Number::from_f64(float)
                    .map(Value::Number)
                    .ok_or_else(unavailable);
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(flag)) = row.try_get::<Option<bool>, _>(name) {
                return Ok(Value::from(flag));
            }
            if let Ok(None::<bool>) = row.try_get::<Option<bool>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if !returns_rows(sql) && !is_lock(sql) && !is_guard(sql) {
        return Err(invalid());
    }
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(values)?;
    let sql = if is_guard(sql) {
        pg_sql(&guard_sql(sql))
    } else {
        pg_sql(sql)
    };
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if rows.len() > MAX_ROWS {
        return Err(unavailable());
    }
    let rows = rows
        .iter()
        .map(row_to_json)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::json!({"rows": rows}))
}

pub async fn execute_plan_pool(
    pool: &PgPool,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let mut connection = pool.acquire().await.map_err(|_| unavailable())?;
    execute_plan_statement(&mut connection, sql, values).await
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgAgentPlanExecutor {
    holdings: BTreeMap<String, DatabasePool>,
    control: Option<DatabasePool>,
    fallback: Option<DatabasePool>,
}

impl PgAgentPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            holdings: BTreeMap::new(),
            control: None,
            fallback: Some(pool),
        }
    }

    pub fn scoped(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        control: DatabasePool,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            control: Some(control),
            fallback: None,
        }
    }

    fn pool_for(
        &self,
        holding_slug: &str,
        control: bool,
    ) -> Result<DatabasePool, BusinessError> {
        if control {
            return self
                .control
                .clone()
                .or_else(|| self.fallback.clone())
                .ok_or_else(unavailable);
        }
        self.holdings
            .get(holding_slug)
            .cloned()
            .or_else(|| self.fallback.clone())
            .ok_or_else(unavailable)
    }

    pub async fn execute(&self, kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
        let pool = self.fallback.clone().ok_or_else(unavailable)?;
        self.execute_on(pool, kind, values).await
    }

    async fn execute_on(
        &self,
        pool: DatabasePool,
        kind: &str,
        values: &[Value],
    ) -> Result<Value, BusinessError> {
        let sql = crate::adapters::native_read_sql::read_statement(kind)
            .map(|statement| statement.sql)
            .or_else(|| crate::adapters::native_lock_sql::lock_statement(kind).map(|lock| lock.sql))
            .ok_or_else(invalid)?;
        let expected = crate::adapters::native_read_sql::read_statement(kind)
            .map(|statement| statement.bind_count)
            .or_else(|| {
                crate::adapters::native_lock_sql::lock_statement(kind).map(|lock| lock.bind_count)
            })
            .ok_or_else(invalid)?;
        if values.len() != expected {
            return Err(invalid());
        }
        let values = values.to_vec();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let values = values.clone();
                Box::pin(async move {
                    execute_plan_statement(connection, sql, &values)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)
    }
}

impl AgentPlanExecutePort for PgAgentPlanExecutor {
    fn execute_plan<'a>(&'a self, request: AgentPlanExecuteRequest<'a>) -> OwnerWriteFuture<'a> {
        Box::pin(async move {
            let pool = self.pool_for(request.holding_slug, request.control)?;
            let value = self.execute_on(pool, request.kind, request.values).await?;
            Ok(value["rows"].clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pg_sql_numbers_only_unquoted_placeholders() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(pg_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn classification_accepts_reads_and_locks_only() {
        assert!(returns_rows("SELECT * FROM ai_connections"));
        assert!(returns_rows("  select id FROM t"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM t)"));
        assert!(!returns_rows("NOT EXISTS(SELECT 1 FROM t)"));
        assert!(!returns_rows("(SELECT count(*) FROM t)<20"));
        assert!(!returns_rows("COALESCE((SELECT version FROM t),0)=?"));
        assert!(is_lock("LOCK TABLE ai_company_settings"));
        assert!(!is_lock("SELECT pg_advisory_xact_lock(hashtext(?))"));
        assert!(returns_rows("SELECT pg_advisory_xact_lock(hashtext(?))"));
        assert!(is_guard("EXISTS(SELECT 1 FROM t)"));
        assert!(is_guard("NOT EXISTS(SELECT 1 FROM t)"));
        assert!(is_guard("(SELECT count(*) FROM t)<20"));
        assert!(is_guard("COALESCE((SELECT version FROM t),0)=?"));
        assert!(!is_guard("SELECT * FROM ai_connections"));
        assert!(!is_guard("LOCK TABLE ai_company_settings"));
        assert_eq!(
            pg_sql(&guard_sql("EXISTS(SELECT 1 FROM t WHERE id=?)")),
            "SELECT (EXISTS(SELECT 1 FROM t WHERE id=$1)) AS \"value\""
        );
        assert_eq!(
            pg_sql(&guard_sql("(SELECT count(*) FROM t WHERE company_id=?)<20")),
            "SELECT ((SELECT count(*) FROM t WHERE company_id=$1)<20) AS \"value\""
        );
        assert!(is_lock_sql("LOCK TABLE ai_company_settings"));
        assert!(is_lock_sql(
            "SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE"
        ));
        assert!(is_lock_sql(
            "SELECT x.id FROM agent_assignments x WHERE x.id=? FOR SHARE OF x,v,c"
        ));
        assert!(is_lock_sql("SELECT pg_advisory_xact_lock(hashtext(?))"));
        assert!(is_lock_sql("SELECT pg_advisory_xact_lock(hashtextextended(?,0))"));
        assert!(!is_lock_sql("SELECT * FROM ai_connections"));
        assert!(!is_lock_sql("EXISTS(SELECT 1 FROM t)"));
        assert_eq!(
            transaction_required().code,
            "AGENT_PLAN_EXECUTE_TRANSACTION_REQUIRED"
        );
    }

    #[test]
    fn bind_values_accept_scalars_and_encode_composite_as_json_text() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("h001"),
            ])
            .is_ok()
        );
        let arguments = bind_values(&[json!({"a": 1})]).unwrap();
        assert_eq!(arguments.len(), 1);
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
    }

    #[test]
    fn registry_statements_convert_with_exact_arity() {
        use crate::adapters::native_read_sql::*;
        let mut reads = 0usize;
        let mut guards = 0usize;
        for kind in [
            AG_RD_POLICY_CANDIDATES,
            AG_RD_ACTIVE_PRIVATE_SESSION,
            AG_GUARD_PRIVATE_SESSION,
            AG_GUARD_DEFAULT_POLICY,
            AG_GUARD_APPROVED_POLICY,
            AG_RD_LATEST_PRIVATE_SESSION,
            AG_RD_AI_CONNECTION,
            AG_RD_AI_CONNECTION_REVISION,
            AG_RD_AI_COMPANY_SETTINGS,
            AG_RD_HOME_AI_NAME,
            AG_RD_HOME_NAME_HISTORY_EXISTS,
            AG_RD_AI_CONNECTIONS,
            AG_RD_AI_PROVIDER_USAGE,
            AG_RD_AI_GATEWAY_POLICY,
            AG_RD_COMMERCIAL_AI_USAGE,
            AG_RD_COMMERCIAL_EARLIEST_AI_USAGE,
            AG_GUARD_AI_SNAPSHOT_SETTINGS,
            AG_GUARD_AI_SNAPSHOT_DEPLOYMENT,
            AG_GUARD_AI_SNAPSHOT_BYOK,
            AG_RD_WORKSPACE_CONVERSATION_TURNS,
            AG_RD_WORKSPACE_TURN,
            AG_RD_WORKSPACE_TURN_STATE,
            AG_GUARD_ASSISTANT_RATE,
            AG_RD_GUIDED_INTAKE_PREVIOUS,
            AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS,
            AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY,
            AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR,
            AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR,
            AG_RD_EXECUTIVE_INVOCATION_ROWS,
            AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY,
            AG_RD_EXECUTIVE_INVOCATION_ROWS_CURSOR,
            AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR,
            AG_RD_EXECUTIVE_APPROVED_VERSION,
            AG_RD_EXECUTIVE_INVOCATION,
            AG_RD_PROVIDER_SOURCE_WITNESS,
            AG_RD_RECORDS_AI_QUOTA,
            AG_RD_COLLABORATION_AGENT_QUOTA,
            AG_GUARD_RECORDS_AI_QUOTA,
            AG_GUARD_COLLABORATION_AGENT_QUOTA,
            AG_GUARD_COLLABORATION_AI_QUOTA,
            AG_GUARD_EXECUTIVE_GENERATION_QUOTA,
            AG_GUARD_GUIDED_INTAKE_QUOTA,
            AG_GUARD_WORKSPACE_ASSISTANT_QUOTA,
            AG_GUARD_WORKSPACE_TRANSLATION_QUOTA,
            AG_RD_EXEC_METRIC_APPROVED_VERSIONS,
            AG_RD_EXEC_METRIC_INVOCATION_STATUS,
            AG_RD_EXEC_METRIC_INVOCATION_MONTH,
            AG_RD_GATEWAY_RESERVATION_FACTS,
            AG_RD_OWNER_WRITE_NOOP,
            AG_RD_HOSPITALITY_WORKSPACE_TURNS,
        ] {
            let statement = crate::adapters::native_read_sql::read_statement(kind).unwrap();
            let executable = if is_guard(statement.sql) {
                pg_sql(&guard_sql(statement.sql))
            } else {
                pg_sql(statement.sql)
            };
            assert_eq!(executable.matches('$').count(), statement.bind_count, "{kind}");
            assert!(returns_rows(statement.sql) ^ is_guard(statement.sql), "{kind}");
            if returns_rows(statement.sql) {
                reads += 1;
            } else {
                guards += 1;
            }
        }
        assert_eq!(reads, 36);
        assert_eq!(guards, 14);
        for kind in [
            crate::adapters::native_lock_sql::AG_LOCK_PRIVATE_SESSION,
            crate::adapters::native_lock_sql::AG_LOCK_APPROVED_ASSIGNMENT,
            crate::adapters::native_lock_sql::AG_LOCK_ASSIGNED_POOL,
            crate::adapters::native_lock_sql::AG_LOCK_GATEWAY_HOLDING,
            crate::adapters::native_lock_sql::AG_LOCK_REQUEST_BUDGET,
            crate::adapters::native_lock_sql::AG_LOCK_PROVIDER_SOURCES,
        ] {
            let lock = crate::adapters::native_lock_sql::lock_statement(kind).unwrap();
            assert_eq!(
                pg_sql(lock.sql).matches('$').count(),
                lock.bind_count,
                "{kind}"
            );
            assert!(returns_rows(lock.sql) || is_lock(lock.sql), "{kind}");
        }
    }

    fn lazy_pool(database: &str) -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url(&format!("postgres://unused.invalid/{database}")).unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    fn pool_database(pool: &DatabasePool) -> Option<String> {
        pool.raw()
            .connect_options()
            .get_database()
            .map(str::to_owned)
    }

    #[tokio::test]
    async fn scoped_executor_selects_holding_and_control_pools() {
        let executor = PgAgentPlanExecutor::scoped(
            [
                ("acme".to_owned(), lazy_pool("acme_plan_db")),
                ("northstar".to_owned(), lazy_pool("northstar_plan_db")),
            ],
            lazy_pool("control_plan_db"),
        );
        assert_eq!(
            pool_database(&executor.pool_for("acme", false).unwrap()).as_deref(),
            Some("acme_plan_db")
        );
        assert_eq!(
            pool_database(&executor.pool_for("northstar", false).unwrap()).as_deref(),
            Some("northstar_plan_db")
        );
        assert_eq!(
            pool_database(&executor.pool_for("acme", true).unwrap()).as_deref(),
            Some("control_plan_db")
        );
        assert_eq!(
            pool_database(&executor.pool_for("missing", true).unwrap()).as_deref(),
            Some("control_plan_db")
        );
        assert_eq!(
            executor.pool_for("missing", false).err().unwrap().code,
            "AGENT_PLAN_EXECUTE_UNAVAILABLE"
        );
        assert_eq!(
            executor.pool_for("", false).err().unwrap().code,
            "AGENT_PLAN_EXECUTE_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn single_pool_executor_keeps_legacy_selection() {
        let executor = PgAgentPlanExecutor::new(lazy_pool("solo_plan_db"));
        for (slug, control) in [("acme", false), ("acme", true), ("missing", false)] {
            assert_eq!(
                pool_database(&executor.pool_for(slug, control).unwrap()).as_deref(),
                Some("solo_plan_db")
            );
        }
    }

    #[tokio::test]
    async fn scoped_execute_without_tenant_context_fails_closed() {
        let executor = PgAgentPlanExecutor::scoped(
            [("acme".to_owned(), lazy_pool("acme_plan_db"))],
            lazy_pool("control_plan_db"),
        );
        let error = executor
            .execute("ag_guard_private_session", &[])
            .await
            .unwrap_err();
        assert_eq!(error.code, "AGENT_PLAN_EXECUTE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn scoped_execute_plan_rejects_unknown_holding_and_kind() {
        use erpx_platform_runtime_server::public::http_support::HeaderMap;
        let executor = PgAgentPlanExecutor::scoped(
            [("acme".to_owned(), lazy_pool("acme_plan_db"))],
            lazy_pool("control_plan_db"),
        );
        let headers = HeaderMap::new();
        let request = |slug: &'static str, kind: &'static str| AgentPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: slug,
            headers: &headers,
            kind,
            sql: "",
            values: &[],
            control: false,
        };
        let unknown = executor
            .execute_plan(request("missing", "ag_guard_private_session"))
            .await
            .unwrap_err();
        assert_eq!(unknown.code, "AGENT_PLAN_EXECUTE_UNAVAILABLE");
        let invalid = executor
            .execute_plan(request("acme", "ag_bogus_kind"))
            .await
            .unwrap_err();
        assert_eq!(invalid.code, "AGENT_PLAN_EXECUTE_INVALID");
    }
}
