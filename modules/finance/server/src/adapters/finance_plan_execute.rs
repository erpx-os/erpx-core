use crate::adapters::finance_actor_context::scope_mismatch;
use crate::adapters::finance_owner_write_http::{
    FinancePlanExecuteFuture, FinancePlanExecutePort, FinancePlanExecuteRequest,
    plan_company_binds, plan_company_unchecked,
};
use crate::domain::finance_owner_write::MAX_VALUE_BYTES;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, AssertSqlSafe, Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub struct PgFinancePlanExecutor {
    pool: DatabasePool,
}

impl PgFinancePlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FINANCE_PLAN_EXECUTE_INVALID",
        "Review the Finance plan request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PLAN_EXECUTE_UNAVAILABLE",
        "The native Finance plan execution is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
    )
}

fn persistence(error: &sqlx::Error) -> BusinessError {
    if let Some(code) = error
        .as_database_error()
        .and_then(|database| database.code())
    {
        if code == "23514" || code == "23505" {
            return conflict();
        }
    }
    unavailable()
}

fn bounded_text(text: &str) -> Result<(), BusinessError> {
    if text.chars().count() > MAX_VALUE_BYTES {
        return Err(invalid());
    }
    Ok(())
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
                if let Some(integer) = number.as_i64() {
                    arguments.add(integer).map_err(|_| invalid())?;
                } else if let Some(unsigned) = number.as_u64() {
                    arguments.add(unsigned as i64).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => {
                bounded_text(text)?;
                arguments.add(text.clone()).map_err(|_| invalid())?;
            }
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts: Vec<String> = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        bounded_text(text)?;
                        texts.push(text.to_owned());
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                    let numbers: Vec<i64> = items.iter().filter_map(Value::as_i64).collect();
                    if numbers.len() != items.len() {
                        return Err(invalid());
                    }
                    arguments.add(numbers).map_err(|_| invalid())?;
                } else {
                    let text = Value::Array(items.clone()).to_string();
                    bounded_text(&text)?;
                    arguments.add(text).map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => {
                let text = value.to_string();
                bounded_text(&text)?;
                arguments.add(text).map_err(|_| invalid())?;
            }
        }
    }
    Ok(arguments)
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_lowercase();
    head.starts_with("select") || head.starts_with("with") || head.contains(" returning ")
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
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT8" => Ok(row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "FLOAT4" => match row
            .try_get::<Option<f32>, _>(name)
            .map_err(|_| unavailable())?
        {
            None => Ok(Value::Null),
            Some(value) => serde_json::Number::from_f64(f64::from(value))
                .map(Value::Number)
                .ok_or_else(unavailable),
        },
        "FLOAT8" => match row
            .try_get::<Option<f64>, _>(name)
            .map_err(|_| unavailable())?
        {
            None => Ok(Value::Null),
            Some(value) => serde_json::Number::from_f64(value)
                .map(Value::Number)
                .ok_or_else(unavailable),
        },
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
            if let Ok(Some(integer)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(integer));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return Ok(serde_json::Number::from_f64(float)
                    .map(Value::Number)
                    .ok_or_else(unavailable)?);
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
            match row.try_get::<Option<Value>, _>(name) {
                Ok(value) => Ok(value.unwrap_or(Value::Null)),
                Err(_) => Err(unavailable()),
            }
        }
    }
}

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = cell(row, column)?;
        object.insert(name, value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let arguments = bind_values(values)?;
    let sql = pg_sql(sql);
    if returns_rows(&sql) {
        let rows = sqlx::query_with(AssertSqlSafe(sql), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| persistence(&error))?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(AssertSqlSafe(sql), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|error| persistence(&error))?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

impl FinancePlanExecutePort for PgFinancePlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: FinancePlanExecuteRequest<'a>,
    ) -> FinancePlanExecuteFuture<'a> {
        let sql = request.sql.to_owned();
        let values = request.values.to_vec();
        let kind = request.kind.to_owned();
        let actor = request.actor.clone();
        let pool = self.pool.clone();
        Box::pin(async move {
            actor.validate()?;
            for position in plan_company_binds(&kind, &sql) {
                match values.get(position) {
                    Some(Value::String(company)) if *company == actor.company_id => {}
                    _ => return Err(scope_mismatch()),
                }
            }
            if plan_company_unchecked(&kind, &sql) {
                return Err(scope_mismatch());
            }
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let sql = sql.clone();
                    let values = values.clone();
                    Box::pin(async move {
                        execute_statement(connection, &sql, &values)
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
    use super::*;
    use serde_json::json;

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("UPDATE t SET x=?"), "UPDATE t SET x=$1");
        assert_eq!(
            pg_sql("SELECT * FROM t WHERE a=? AND b='it''s ?' AND c=?"),
            "SELECT * FROM t WHERE a=$1 AND b='it''s ?' AND c=$2"
        );
    }

    #[test]
    fn bind_values_accept_scalars_and_owner_arrays() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("company-1"),
                json!(["a", "b"]),
                json!([1, 2]),
                json!([]),
                json!({}),
            ])
            .is_ok()
        );
    }

    #[test]
    fn bind_values_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1F600}".repeat(MAX_VALUE_BYTES))]).is_ok());
        assert!(bind_values(&[json!("\u{1F600}".repeat(MAX_VALUE_BYTES + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1F600}".repeat(MAX_VALUE_BYTES)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{1F600}".repeat(MAX_VALUE_BYTES + 1)])]).is_err());
        assert!(bind_values(&[json!(u64::MAX)]).is_ok());
    }

    #[test]
    fn returns_rows_classifies_reads_and_writes() {
        assert!(returns_rows("SELECT 1"));
        assert!(returns_rows("  select id from t"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(returns_rows("UPDATE t SET x=1 RETURNING id"));
        assert!(!returns_rows("UPDATE t SET x=1"));
        assert!(!returns_rows("INSERT INTO t VALUES(1)"));
        assert!(!returns_rows("LOCK TABLE finance_charts IN SHARE MODE"));
        assert!(!returns_rows(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (true) THEN 1 ELSE 0 END)"
        ));
    }

    #[tokio::test]
    async fn pg_executor_reads_by_tenant_guard_and_lock() {
        use erpx_platform_runtime_server::public::http_support::HeaderMap;
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool,
        };
        use sqlx::{Connection, Row, postgres::PgConnectOptions};
        use std::str::FromStr;
        use std::time::Duration;
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        let mut admin = sqlx::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        let token = format!(
            "{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let name = format!("erpx_dev_finance_plan_{token}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        let mut ddl = String::from(
            "CREATE TABLE finance_asset_policy_editions(id text PRIMARY KEY,company_id text NOT NULL);\
             CREATE TABLE command_assertions(command_id text NOT NULL,step text NOT NULL,ok bigint NOT NULL CHECK(ok=1),PRIMARY KEY(command_id,step));\
             INSERT INTO finance_asset_policy_editions VALUES('policy-1','company-1'),('policy-2','company-2');",
        );
        for table in [
            "finance_charts",
            "finance_accounts",
            "finance_periods",
            "finance_dimension_definitions",
            "finance_dimension_values",
            "finance_book_rules",
            "finance_book_account_mappings",
            "finance_book_adjustments",
            "company_money_settings",
            "company_currency_scales",
            "company_fx_rates",
        ] {
            ddl.push_str(&format!("CREATE TABLE {table}(id text PRIMARY KEY);"));
        }
        sqlx::raw_sql(sqlx::AssertSqlSafe(ddl))
            .execute(pool.raw())
            .await
            .unwrap();
        let executor = PgFinancePlanExecutor::new(pool.clone());
        let headers = HeaderMap::new();
        let run = |kind: &'static str, sql: String, values: Vec<Value>| {
            let executor = &executor;
            let headers = &headers;
            async move {
                executor
                    .execute_plan(FinancePlanExecuteRequest {
                        host: "acme.example.test",
                        holding_slug: "acme",
                        headers,
                        kind,
                        sql: &sql,
                        values: &values,
                        actor: crate::adapters::finance_actor_context::FinanceActorContext::new(
                            "user-1",
                            "assignment-1",
                            "company-1",
                            None,
                            None,
                            vec!["finance.read".to_owned(), "finance.write".to_owned()],
                        ),
                    })
                    .await
            }
        };
        let read_sql =
            crate::adapters::native_finance_read_sql::read_statement("finance_rd_asset_policy_row")
                .expect("registered read")
                .sql
                .to_owned();
        let found = run(
            "finance_rd_asset_policy_row",
            read_sql.clone(),
            vec![json!("company-1"), json!("policy-1")],
        )
        .await
        .unwrap();
        assert_eq!(found["rows"][0]["id"], "policy-1");
        assert_eq!(found["rows"][0]["company_id"], "company-1");
        let foreign = run(
            "finance_rd_asset_policy_row",
            read_sql,
            vec![json!("company-2"), json!("policy-1")],
        )
        .await
        .unwrap_err();
        assert_eq!(foreign.kind, FailureKind::Forbidden);
        assert_eq!(foreign.code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let guard_sql = "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (EXISTS(SELECT 1 FROM finance_asset_policy_editions WHERE company_id=? AND id=?)) THEN 1 ELSE 0 END)".to_owned();
        let granted = run(
            "finance_guard_test",
            guard_sql.clone(),
            vec![
                json!("key-granted"),
                json!("finance.test"),
                json!("company-1"),
                json!("policy-1"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(granted["affected"], 1);
        let denied = run(
            "finance_guard_test",
            guard_sql,
            vec![
                json!("key-denied"),
                json!("finance.test"),
                json!("company-2"),
                json!("policy-1"),
            ],
        )
        .await
        .unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let foreign_in = run(
            "finance_guard_test",
            "SELECT id FROM finance_asset_policy_editions WHERE company_id IN (?,?)".to_owned(),
            vec![json!("company-2"), json!("company-2")],
        )
        .await
        .unwrap_err();
        assert_eq!(foreign_in.kind, FailureKind::Forbidden);
        assert_eq!(foreign_in.code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let granted_in = run(
            "finance_guard_test",
            "SELECT id FROM finance_asset_policy_editions WHERE company_id IN (?,?) AND id=?".to_owned(),
            vec![json!("company-1"), json!("company-1"), json!("policy-1")],
        )
        .await
        .unwrap();
        assert_eq!(granted_in["rows"][0]["id"], "policy-1");
        let unchecked_any = run(
            "finance_guard_test",
            "SELECT id FROM finance_asset_policy_editions WHERE company_id = ANY(?)".to_owned(),
            vec![json!(["company-1"])],
        )
        .await
        .unwrap_err();
        assert_eq!(unchecked_any.kind, FailureKind::Forbidden);
        assert_eq!(unchecked_any.code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let assertions: i64 = sqlx::query_scalar("SELECT count(*) FROM command_assertions")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(assertions, 1);
        let lock_sql = crate::adapters::native_finance_lock_sql::lock_statement(
            "finance_lock_charts_dimensions_share",
        )
        .expect("registered lock")
        .sql
        .to_owned();
        let locked = run("finance_lock_charts_dimensions_share", lock_sql, Vec::new())
            .await
            .unwrap();
        assert_eq!(locked["affected"], 0);
        let row = sqlx::query(
            "SELECT id FROM finance_asset_policy_editions WHERE company_id='company-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("id"), "policy-1");
        pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
