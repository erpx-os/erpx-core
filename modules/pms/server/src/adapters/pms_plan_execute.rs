use crate::adapters::native_read_dynamic::is_dynamic_read;
use crate::adapters::native_read_sql::{guard_statement, lock_statement, read_statement, write_statement};
use crate::adapters::pms_http::{PmsPlanExecuteFuture, PmsPlanExecutePort, PmsPlanExecuteRequest};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_BOARD_REQUEST_INVALID",
        "Use one bounded room board selection.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_PLAN_UNAVAILABLE",
        "The native PMS plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_PLAN_TRANSACTION_REQUIRED",
        "The PMS plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn resolves(kind: &str) -> bool {
    guard_statement(kind).is_some()
        || write_statement(kind).is_some()
        || read_statement(kind).is_some()
        || lock_statement(kind).is_some()
        || is_dynamic_read(kind)
}

fn convert(sql: &str) -> (String, usize) {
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
    (out, bind)
}

pub fn pg_sql(sql: &str) -> String {
    convert(sql).0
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
                    arguments
                        .add(i64::try_from(unsigned).map_err(|_| invalid())?)
                        .map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| invalid())?,
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let texts: Vec<String> = items
                        .iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect();
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                    let numbers: Vec<i64> = items.iter().filter_map(Value::as_i64).collect();
                    if numbers.len() != items.len() {
                        return Err(invalid());
                    }
                    arguments.add(numbers).map_err(|_| invalid())?;
                } else {
                    arguments
                        .add(Value::Array(items.clone()).to_string())
                        .map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => arguments
                .add(value.to_string())
                .map_err(|_| invalid())?,
        }
    }
    Ok(arguments)
}

pub fn is_lock_sql(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("FOR UPDATE")
        || upper.contains("FOR SHARE")
        || upper.contains("FOR KEY SHARE")
        || upper.contains("LOCK TABLE")
        || upper.contains("PG_ADVISORY_XACT_LOCK")
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    head.starts_with("SELECT")
        || head.starts_with("WITH")
        || head.contains(" RETURNING ")
        || head.contains(" RETURNING\n")
}

fn cell(row: &PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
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
        "FLOAT4" => Ok(row
            .try_get::<Option<f32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(f64::from(value)))
            .unwrap_or(Value::Null)),
        "FLOAT8" => Ok(row
            .try_get::<Option<f64>, _>(name)
            .map_err(|_| unavailable())?
            .and_then(|value| serde_json::Number::from_f64(value).map(Value::Number))
            .unwrap_or(Value::Null)),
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
                    .unwrap_or(Value::Null));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            match row.try_get::<Option<Value>, _>(name) {
                Ok(value) => Ok(value.unwrap_or(Value::Null)),
                Err(_) => Err(unavailable()),
            }
        }
    }
}

pub fn row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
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
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(values)?;
    let (converted, count) = convert(sql);
    if count != values.len() {
        return Err(invalid());
    }
    if returns_rows(sql) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(converted), arguments)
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
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(converted), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub struct PgPmsPlanExecutor {
    pool: DatabasePool,
}

impl PgPmsPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn resolves(kind: &str) -> bool {
        resolves(kind)
    }
}

impl PmsPlanExecutePort for PgPmsPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: PmsPlanExecuteRequest<'a>,
    ) -> PmsPlanExecuteFuture<'a> {
        Box::pin(async move {
            if !resolves(request.kind) {
                return Err(invalid());
            }
            if request.lock && lock_statement(request.kind).is_none() {
                return Err(invalid());
            }
            let sql = request.sql.to_owned();
            let values = request.values.to_vec();
            let unit = PgUnitOfWork::new(self.pool.clone());
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let sql = sql.clone();
                let values = values.clone();
                Box::pin(async move {
                    execute_statement(connection, &sql, &values)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_sql::{
        PMS_GUARD_ROLLOUT_VERSION, PMS_LOCK_PROPERTY_ID, PMS_RD_BOOKING_CHANGE,
        PMS_WR_ATTACHMENT_VERSION_STEP_GUEST,
    };

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(convert("SELECT ? , ?").1, 2);
    }

    #[test]
    fn bind_values_covers_every_json_kind() {
        let values = vec![
            Value::Null,
            Value::Bool(true),
            Value::from(7i64),
            Value::from(3u64),
            serde_json::json!(1.5),
            Value::String("\u{00e9}\u{1f600}".to_owned()),
            serde_json::json!(["a", "b"]),
            serde_json::json!([1, 2]),
            serde_json::json!([1, "a"]),
            serde_json::json!({"k": 1}),
        ];
        assert!(bind_values(&values).is_ok());
        assert!(bind_values(&[serde_json::json!([1.5])]).is_err());
    }

    #[test]
    fn statement_shapes_classify_rows_locks_and_writes() {
        assert!(returns_rows("SELECT id FROM t WHERE id=?"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(returns_rows("UPDATE t SET a=? RETURNING id"));
        assert!(!returns_rows("UPDATE t SET a=?"));
        assert!(!returns_rows("INSERT INTO t VALUES(?)"));
        assert!(!returns_rows("LOCK TABLE t IN SHARE MODE"));
        assert!(is_lock_sql("SELECT * FROM t WHERE id=? FOR UPDATE"));
        assert!(is_lock_sql("SELECT * FROM t WHERE id=? FOR KEY SHARE"));
        assert!(is_lock_sql("LOCK TABLE t IN SHARE MODE"));
        assert!(!is_lock_sql("SELECT id FROM t"));
    }

    #[test]
    fn resolves_covers_read_guard_write_lock_and_dynamic_kinds() {
        assert!(PgPmsPlanExecutor::resolves(PMS_RD_BOOKING_CHANGE));
        assert!(PgPmsPlanExecutor::resolves(PMS_GUARD_ROLLOUT_VERSION));
        assert!(PgPmsPlanExecutor::resolves(
            PMS_WR_ATTACHMENT_VERSION_STEP_GUEST
        ));
        assert!(PgPmsPlanExecutor::resolves(PMS_LOCK_PROPERTY_ID));
        assert!(PgPmsPlanExecutor::resolves(
            crate::adapters::native_read_dynamic::PMS_RD_ROLLOUT_ACTIVE
        ));
        for kind in ["bogus.read", "", "SELECT * FROM pms_records", "pms_rd_unknown"] {
            assert!(!PgPmsPlanExecutor::resolves(kind), "{kind}");
        }
    }

    #[test]
    fn lock_sql_from_registry_is_transaction_shaped() {
        let lock = lock_statement(PMS_LOCK_PROPERTY_ID).expect("lock kind");
        assert!(is_lock_sql(lock.sql));
        assert!(returns_rows(lock.sql));
        assert_eq!(convert(lock.sql).1, lock.bind_count);
    }
}



