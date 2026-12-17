use crate::adapters::native_command_http::{
    PeoplePayrollPlanExecuteFuture, PeoplePayrollPlanExecutePort, PeoplePayrollPlanExecuteRequest,
};
use crate::adapters::native_command_postgres::bind_batch;
use crate::domain::native_command::{invalid, unavailable};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT_SCALARS: usize = 16 * 1024;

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

pub(crate) fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    head.starts_with("SELECT") || head.starts_with("WITH")
}

pub(crate) fn tx_control(sql: &str) -> bool {
    sql.trim_start()
        .split_whitespace()
        .next()
        .is_some_and(|word| {
            matches!(
                word.to_ascii_uppercase().as_str(),
                "BEGIN" | "COMMIT" | "ROLLBACK" | "SET"
            )
        })
}

fn text_bounded(values: &[Value]) -> bool {
    values.iter().all(|value| match value {
        Value::String(text) => text.chars().count() <= MAX_TEXT_SCALARS,
        _ => true,
    })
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
        "FLOAT4" | "FLOAT8" => {
            let raw = row
                .try_get::<Option<f64>, _>(name)
                .map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(value) => serde_json::Number::from_f64(value)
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
                return Ok(Value::from(float));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

pub(crate) fn row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_plan_statement(
    pool: &DatabasePool,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if !text_bounded(values) {
        return Err(invalid());
    }
    let (converted, count) = convert(sql);
    if count != values.len() {
        return Err(invalid());
    }
    if tx_control(sql) {
        return Ok(serde_json::json!({"affected": 0}));
    }
    let query = sqlx::query(sqlx::AssertSqlSafe(converted));
    let bound = bind_batch(query, values.to_vec());
    if returns_rows(sql) {
        let rows = bound
            .fetch_all(pool.raw())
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
        let result = bound
            .execute(pool.raw())
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub struct PgPeoplePayrollPlanExecutor {
    pool: DatabasePool,
}

impl PgPeoplePayrollPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PeoplePayrollPlanExecutePort for PgPeoplePayrollPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: PeoplePayrollPlanExecuteRequest<'a>,
    ) -> PeoplePayrollPlanExecuteFuture<'a> {
        let pool = self.pool.clone();
        let sql = request.sql.to_owned();
        let values = request.values.to_vec();
        Box::pin(async move { execute_plan_statement(&pool, &sql, &values).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            convert("SELECT '?' , ?::text, \"a?b\", (?,?)").0,
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(convert("SELECT 'it''s ?', ?").0, "SELECT 'it''s ?', $1");
        assert_eq!(
            convert("SELECT * FROM hr_people WHERE company_id=? AND user_id=?").0,
            "SELECT * FROM hr_people WHERE company_id=$1 AND user_id=$2"
        );
        assert_eq!(convert("SELECT ?, ?").1, 2);
    }

    #[test]
    fn row_returning_classification_covers_select_and_with() {
        assert!(returns_rows("SELECT id FROM hr_people"));
        assert!(returns_rows("  with x as (select 1) select * from x"));
        assert!(!returns_rows("INSERT INTO t VALUES (?)"));
        assert!(!returns_rows("LOCK TABLE hr_people IN SHARE MODE"));
    }

    #[test]
    fn tx_control_covers_only_transaction_statements() {
        assert!(tx_control("BEGIN ISOLATION LEVEL SERIALIZABLE"));
        assert!(tx_control("  commit"));
        assert!(tx_control("ROLLBACK"));
        assert!(tx_control("SET CONSTRAINTS ALL IMMEDIATE"));
        assert!(!tx_control("SELECT id FROM hr_people"));
        assert!(!tx_control("LOCK TABLE hr_people IN SHARE MODE"));
        assert!(!tx_control("INSERT INTO t VALUES (?)"));
    }

    #[test]
    fn text_binds_count_unicode_scalars() {
        assert!(text_bounded(&[serde_json::json!("é".repeat(MAX_TEXT_SCALARS))]));
        assert!(!text_bounded(&[serde_json::json!("é".repeat(MAX_TEXT_SCALARS + 1))]));
        assert!(text_bounded(&[serde_json::json!(42)]));
    }
}
