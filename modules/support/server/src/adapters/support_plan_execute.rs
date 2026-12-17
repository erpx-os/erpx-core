use super::service_teams_http::{SupportPlanExecutePort, SupportPlanExecuteRequest};
use super::support_http::SupportHttpFuture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Column, Connection, PgConnection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 1_048_576;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "SUPPORT_PLAN_EXECUTE_INVALID",
        "Use one executable planned Support read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_PLAN_EXECUTE_UNAVAILABLE",
        "The Support plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Support plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || head
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
}

pub fn placeholder_count(sql: &str) -> usize {
    let mut count = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(character) = chars.next() {
        if in_single {
            if character == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        if in_double {
            if character == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                } else {
                    in_double = false;
                }
            }
            continue;
        }
        match character {
            '\'' => in_single = true,
            '"' => in_double = true,
            '?' => count += 1,
            _ => {}
        }
    }
    count
}

pub fn pg_sql(sql: &str, binds: usize) -> Result<String, BusinessError> {
    if placeholder_count(sql) != binds {
        return Err(invalid());
    }
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0_usize;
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
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            }
            _ => out.push(character),
        }
    }
    Ok(out)
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind(query: BoundQuery<'_>, value: Value) -> Result<BoundQuery<'_>, BusinessError> {
    match value {
        Value::Null => Ok(query.bind(Option::<&str>::None)),
        Value::Bool(flag) => Ok(query.bind(flag)),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => Ok(query.bind(integer)),
            None => match number.as_f64().filter(|value| value.is_finite()) {
                Some(float) => Ok(query.bind(float)),
                None => Err(invalid()),
            },
        },
        Value::String(text) => {
            if text.chars().count() > MAX_TEXT {
                return Err(invalid());
            }
            Ok(query.bind(text))
        }
        Value::Object(_) => Ok(query.bind(value)),
        Value::Array(_) => Err(invalid()),
    }
}

fn bind_batch(
    mut query: BoundQuery<'_>,
    values: Vec<Value>,
) -> Result<BoundQuery<'_>, BusinessError> {
    for value in values {
        query = bind(query, value)?;
    }
    Ok(query)
}

fn cell(
    row: &sqlx::postgres::PgRow,
    column: &sqlx::postgres::PgColumn,
) -> Result<Value, BusinessError> {
    let name = column.name();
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
    if !returns_rows(sql) {
        return Err(invalid());
    }
    let sql = pg_sql(sql, values.len())?;
    let query = bind_batch(sqlx::query(AssertSqlSafe(sql)), values.to_vec())?;
    let rows = query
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

pub fn is_lock_statement(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("lock"))
        && head
            .get(4..5)
            .is_some_and(|next| next.chars().next().is_some_and(char::is_whitespace))
}

fn is_lock_sql(sql: &str) -> bool {
    let head = sql.trim_start();
    is_lock_statement(head)
        || head
            .get(..28)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select pg_advisory_xact_lock"))
        || head
            .get(..24)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select pg_advisory_lock("))
        || head.trim_end().to_ascii_lowercase().ends_with("for share")
}

pub async fn execute_lock_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if !is_lock_sql(sql) {
        return Err(invalid());
    }
    let sql = pg_sql(sql, values.len())?;
    let query = bind_batch(sqlx::query(AssertSqlSafe(sql.clone())), values.to_vec())?;
    if returns_rows(&sql) {
        let rows = query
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
        Ok(serde_json::json!({"rows": rows, "locked": true}))
    } else {
        query
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"rows": [], "locked": true}))
    }
}

pub struct PgSupportPlanExecutor {
    pool: DatabasePool,
}

impl PgSupportPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn guard_binds(kind: &str, values: &[Value]) -> Vec<Value> {
    let mut binds = values.to_vec();
    if kind == crate::adapters::native_support_read_sql::GD_SERVICE_TEAM_AUTHORITY {
        if let Some(Value::String(text)) = binds.last() {
            if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                if parsed.is_object() || parsed.is_array() {
                    let last = binds.len() - 1;
                    binds[last] = parsed;
                }
            }
        }
    }
    binds
}

impl SupportPlanExecutePort for PgSupportPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: SupportPlanExecuteRequest<'a>,
    ) -> SupportHttpFuture<'a, Value> {
        Box::pin(async move {
            if request.kind.starts_with("support_lock_") {
                let lock =
                    crate::adapters::native_support_lock_sql::lock_statement(request.kind)
                        .ok_or_else(invalid)?;
                let sql = lock.sql.to_owned();
                let values = request.values.to_vec();
                let value = PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            let sql = sql.clone();
                            let values = values.clone();
                            Box::pin(async move {
                                execute_lock_statement(&mut *connection, &sql, &values)
                                    .await
                                    .map_err(PgTransactionError::Business)
                            })
                        },
                    )
                    .await
                    .map_err(persistence)?;
                return Ok(value["rows"].clone());
            }
            let binds = guard_binds(request.kind, request.values);
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let value = execute_plan_statement(&mut connection, request.sql, &binds).await?;
            Ok(value["rows"].clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pg_sql_renumbers_positional_binds_in_order() {
        assert_eq!(
            pg_sql("SELECT * FROM t WHERE a=? AND b=?", 2).unwrap(),
            "SELECT * FROM t WHERE a=$1 AND b=$2"
        );
        assert_eq!(pg_sql("SELECT 1", 0).unwrap(), "SELECT 1");
        assert!(pg_sql("SELECT * FROM t WHERE a=?", 2).is_err());
        assert!(pg_sql("SELECT * FROM t WHERE a=? AND b=?", 1).is_err());
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)", 3).unwrap(),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(
            pg_sql("SELECT 'it''s ?', ?", 1).unwrap(),
            "SELECT 'it''s ?', $1"
        );
        assert_eq!(placeholder_count("SELECT '?', ?"), 1);
    }

    #[test]
    fn composite_and_oversized_binds_are_rejected() {
        assert!(bind_batch(
            sqlx::query(AssertSqlSafe("SELECT 1")),
            vec![serde_json::json!([1, 2])]
        )
        .is_err());
        assert!(bind_batch(
            sqlx::query(AssertSqlSafe("SELECT 1")),
            vec![serde_json::json!(["a"])]
        )
        .is_err());
        assert!(bind_batch(
            sqlx::query(AssertSqlSafe("SELECT 1")),
            vec![serde_json::json!({"a": 1})]
        )
        .is_ok());
        assert!(bind_batch(
            sqlx::query(AssertSqlSafe("SELECT 1")),
            vec![serde_json::json!("é".repeat(MAX_TEXT))]
        )
        .is_ok());
        assert!(bind_batch(
            sqlx::query(AssertSqlSafe("SELECT 1")),
            vec![serde_json::json!("é".repeat(MAX_TEXT + 1))]
        )
        .is_err());
        assert!(bind_batch(
            sqlx::query(AssertSqlSafe("SELECT 1")),
            vec![serde_json::json!("😀".repeat(MAX_TEXT))]
        )
        .is_ok());
    }

    #[test]
    fn statement_classification_accepts_only_row_returning_heads() {
        assert!(returns_rows("SELECT * FROM support_tickets"));
        assert!(returns_rows("  select id FROM support_incidents"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM support_tickets)"));
        assert!(!returns_rows("(NOT (x) OR EXISTS(SELECT 1))"));
        assert!(!returns_rows("UPDATE support_tickets SET title=?"));
    }

    #[test]
    fn lock_classification_accepts_only_lock_heads() {
        assert!(is_lock_statement("LOCK TABLE support_tickets IN SHARE MODE"));
        assert!(is_lock_statement("  lock table support_tickets"));
        assert!(!is_lock_statement("locksmith support_tickets"));
        assert!(!is_lock_statement("LOCKED TABLE support_tickets"));
        assert!(!is_lock_statement("SELECT pg_advisory_xact_lock(?)"));
        assert!(!is_lock_statement("UPDATE support_tickets SET title=?"));
        assert!(!is_lock_statement("DELETE FROM support_tickets"));
        assert!(is_lock_sql("SELECT pg_advisory_xact_lock(?)"));
        assert!(is_lock_sql(
            "SELECT id FROM support_tickets WHERE id=? FOR SHARE"
        ));
        assert!(!is_lock_sql("SELECT id FROM support_tickets"));
    }

    #[test]
    fn guard_and_lock_statements_execute_against_postgres() {
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        sqlx::test_block_on(async move {
            use sqlx::postgres::PgConnectOptions;
            use std::str::FromStr;
            let mut admin_options =
                PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
            let name = format!("mig_support_v5_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            let mut admin = PgConnection::connect_with(&admin_options)
                .await
                .expect("test administrator unavailable");
            sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
                .execute(&mut admin)
                .await
                .expect("scratch database creation failed");
            admin_options = admin_options.database(&name);
            let mut connection = PgConnection::connect_with(&admin_options)
                .await
                .expect("scratch database unavailable");
            for ddl in [
                "CREATE TABLE support_incidents(id text PRIMARY KEY,company_id text NOT NULL,version bigint NOT NULL)",
                "CREATE TABLE support_tickets(id text PRIMARY KEY,company_id text NOT NULL)",
                "CREATE TABLE support_ticket_events(id text PRIMARY KEY)",
                "CREATE TABLE support_ticket_portal_bindings(id text PRIMARY KEY)",
                "CREATE TABLE support_ticket_portal_events(id text PRIMARY KEY)",
                "CREATE TABLE support_ticket_portal_identities(id text PRIMARY KEY)",
                "CREATE TABLE support_ticket_portal_reads(id text PRIMARY KEY)",
                "CREATE TABLE support_ticket_portal_responses(id text PRIMARY KEY)",
                "CREATE TABLE support_ticket_portal_acknowledgements(id text PRIMARY KEY)",
                "CREATE TABLE command_receipts(id text PRIMARY KEY)",
                "CREATE TABLE command_assertions(id text PRIMARY KEY)",
                "CREATE TABLE audit_events(id text PRIMARY KEY)",
                "CREATE TABLE outbox_events(id text PRIMARY KEY)",
                "CREATE TABLE support_sessions(id text PRIMARY KEY)",
                "CREATE TABLE support_capabilities(id text PRIMARY KEY)",
                "CREATE TABLE support_sla_alerts(id text PRIMARY KEY)",
                "INSERT INTO support_incidents VALUES('incident-1','company-1',3)",
                "INSERT INTO support_tickets VALUES('ticket-1','company-1')",
                "CREATE FUNCTION erpx_json_array_append(state jsonb, element anyelement) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $$ SELECT state || jsonb_build_array(element) $$",
                "CREATE AGGREGATE erpx_json_array_agg(anyelement) (SFUNC=erpx_json_array_append,STYPE=jsonb,INITCOND='[]')",
                "CREATE TABLE service_teams(id text PRIMARY KEY,company_id text NOT NULL,version bigint NOT NULL,active bigint NOT NULL)",
                "CREATE TABLE service_team_members(team_id text NOT NULL,company_id text NOT NULL,user_id text NOT NULL,responsibility text NOT NULL)",
                "CREATE TABLE service_team_coverage(team_id text NOT NULL,company_id text NOT NULL,category text NOT NULL,scope_kind text NOT NULL,scope_node_id text NOT NULL)",
                "CREATE TABLE handbook_editors(company_id text NOT NULL,user_id text NOT NULL,granted_by text NOT NULL,granted_at bigint NOT NULL)",
                "INSERT INTO service_teams VALUES('team-1','company-1',3,1)",
                "INSERT INTO service_team_members VALUES('team-1','company-1','user-1','lead')",
                "INSERT INTO service_team_coverage VALUES('team-1','company-1','it','holding','company-1')",
                "INSERT INTO handbook_editors VALUES('company-1','editor-1','owner-1',10)",
            ] {
                sqlx::query(sqlx::AssertSqlSafe(ddl))
                    .execute(&mut connection)
                    .await
                    .expect("scratch schema statement failed");
            }
            let guard = crate::adapters::native_support_read_sql::guard_statement(
                crate::adapters::native_support_read_sql::GD_ATTACHMENT_INCIDENT_VERSION,
            )
            .expect("registered guard");
            let wrapped = format!("SELECT ({})", guard.condition);
            let satisfied = execute_plan_statement(
                &mut connection,
                &wrapped,
                &[
                    serde_json::json!("incident-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!(3),
                ],
            )
            .await
            .expect("guard execution failed");
            eprintln!("DEBUG satisfied={satisfied} wrapped={wrapped}");
            assert_eq!(satisfied["rows"][0]["?column?"], serde_json::json!(true));
            let denied = execute_plan_statement(
                &mut connection,
                &wrapped,
                &[
                    serde_json::json!("incident-1"),
                    serde_json::json!("company-2"),
                    serde_json::json!(3),
                ],
            )
            .await
            .expect("guard execution failed");
            assert_eq!(denied["rows"][0]["?column?"], serde_json::json!(false));
            let authority = crate::adapters::native_support_read_sql::guard_statement(
                crate::adapters::native_support_read_sql::GD_SERVICE_TEAM_AUTHORITY,
            )
            .expect("registered authority guard");
            let snapshot = serde_json::json!({
                "teams":[{"id":"team-1","version":3,"active":1}],
                "members":[{"team":"team-1","user":"user-1","role":"lead"}],
                "coverage":[{"team":"team-1","category":"it","kind":"holding","node":"company-1"}],
                "editors":["editor-1"]
            });
            let wrapped_authority = format!("SELECT ({})", authority.condition);
            let satisfied = execute_plan_statement(
                &mut connection,
                &wrapped_authority,
                &[
                    serde_json::json!("company-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!("company-1"),
                    snapshot.clone(),
                ],
            )
            .await
            .expect("authority guard execution failed");
            assert_eq!(satisfied["rows"][0]["?column?"], serde_json::json!(true));
            let mut stale = snapshot;
            stale["teams"][0]["version"] = serde_json::json!(4);
            let denied = execute_plan_statement(
                &mut connection,
                &wrapped_authority,
                &[
                    serde_json::json!("company-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!("company-1"),
                    stale,
                ],
            )
            .await
            .expect("authority guard execution failed");
            assert_eq!(denied["rows"][0]["?column?"], serde_json::json!(false));
            let row_lock = crate::adapters::native_support_lock_sql::lock_statement(
                crate::adapters::native_support_lock_sql::LOCK_TICKET_SOURCE_ROW,
            )
            .expect("registered row lock");
            let no_transaction = execute_lock_statement(
                &mut connection,
                row_lock.sql,
                &[
                    serde_json::json!("ticket-1"),
                    serde_json::json!("company-1"),
                ],
            )
            .await
            .expect_err("lock outside a transaction must fail closed");
            assert_eq!(
                no_transaction.code,
                "SUPPORT_PLAN_EXECUTE_TRANSACTION_REQUIRED"
            );
            sqlx::query(sqlx::AssertSqlSafe("BEGIN"))
                .execute(&mut connection)
                .await
                .expect("transaction begin failed");
            let plain = execute_lock_statement(
                &mut connection,
                "SELECT id FROM support_tickets",
                &[],
            )
            .await
            .expect_err("plain read must not execute as a lock");
            assert_eq!(plain.code, "SUPPORT_PLAN_EXECUTE_INVALID");
            let locked = execute_lock_statement(
                &mut connection,
                row_lock.sql,
                &[
                    serde_json::json!("ticket-1"),
                    serde_json::json!("company-1"),
                ],
            )
            .await
            .expect("row lock execution failed");
            assert_eq!(locked["locked"], serde_json::json!(true));
            assert_eq!(locked["rows"].as_array().unwrap().len(), 1);
            let foreign = execute_lock_statement(
                &mut connection,
                row_lock.sql,
                &[
                    serde_json::json!("ticket-1"),
                    serde_json::json!("company-2"),
                ],
            )
            .await
            .expect("row lock execution failed");
            assert_eq!(foreign["rows"].as_array().unwrap().len(), 0);
            let unit_lock = crate::adapters::native_support_lock_sql::lock_statement(
                crate::adapters::native_support_lock_sql::LOCK_TICKET_PORTAL_UNIT,
            )
            .expect("registered unit lock");
            let locked = execute_lock_statement(&mut connection, unit_lock.sql, &[])
                .await
                .expect("table lock execution failed");
            assert_eq!(locked["locked"], serde_json::json!(true));
            let advisory = crate::adapters::native_support_lock_sql::lock_statement(
                crate::adapters::native_support_lock_sql::LOCK_TICKET_PORTAL_COMPANY,
            )
            .expect("registered advisory lock");
            let locked = execute_lock_statement(
                &mut connection,
                advisory.sql,
                &[serde_json::json!("company-1")],
            )
            .await
            .expect("advisory lock execution failed");
            assert_eq!(locked["locked"], serde_json::json!(true));
            sqlx::query(sqlx::AssertSqlSafe("COMMIT"))
                .execute(&mut connection)
                .await
                .expect("transaction commit failed");
            drop(connection);
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE {name} WITH (FORCE)"
            )))
            .execute(&mut admin)
            .await
            .expect("scratch database cleanup failed");
        });
    }
}
