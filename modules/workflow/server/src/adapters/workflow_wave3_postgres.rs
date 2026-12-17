use crate::{
    application::workflow_wave3::{WorkflowWave3Command, plan_workflow_wave3},
    domain::workflow_wave3::WorkflowWave3Statement,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_WAVE3_WRITE_INVALID",
        "Review the Workflow owner write request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_WAVE3_UNAVAILABLE",
        "The native Workflow store is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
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
                    let numbers: Vec<i64> =
                        items.iter().filter_map(Value::as_i64).collect();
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

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_lowercase();
    head.starts_with("select") || head.starts_with("with")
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
                return Ok(Value::from(float));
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = cell(row, column)?;
        object.insert(name, value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_workflow_wave3_statement(
    connection: &mut PgConnection,
    statement: &WorkflowWave3Statement,
) -> Result<Value, BusinessError> {
    let arguments = bind_values(&statement.values)?;
    let sql = pg_sql(&statement.sql);
    if returns_rows(&statement.sql) {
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
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub async fn execute_workflow_wave3(
    connection: &mut PgConnection,
    command: &WorkflowWave3Command,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let statement = plan_workflow_wave3(command).map_err(PgTransactionError::Business)?;
    execute_workflow_wave3_statement(connection, &statement)
        .await
        .map_err(PgTransactionError::Business)
}

pub async fn workflow_wave3_statement(
    connection: &mut PgConnection,
    command: &WorkflowWave3Command,
) -> Result<WorkflowWave3Statement, PgTransactionError<BusinessError>> {
    let _ = connection;
    plan_workflow_wave3(command).map_err(PgTransactionError::Business)
}

pub struct PgWorkflowWave3Executor {
    pool: DatabasePool,
}

impl PgWorkflowWave3Executor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(&self, command: &WorkflowWave3Command) -> Result<Value, BusinessError> {
        let statement = plan_workflow_wave3(command)?;
        PgUnitOfWork::new(self.pool.clone())
            .run(TransactionOptions::default(), move |connection| {
                let statement = statement.clone();
                Box::pin(async move {
                    execute_workflow_wave3_statement(connection, &statement)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)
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
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("UPDATE t SET x=?"), "UPDATE t SET x=$1");
    }

    #[test]
    fn bind_values_accept_scalars_and_owner_arrays() {
        assert!(bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("company-1"),
            json!(["a", "b"]),
            json!([1, 2]),
            json!([]),
            json!({"a": 1}),
        ])
        .is_ok());
    }

    #[test]
    fn planned_statement_converts_with_exact_bind_count() {
        let command = WorkflowWave3Command {
            kind: crate::domain::workflow_wave3::COMMAND_RECEIPT.to_owned(),
            values: vec![
                json!("key-00001"),
                json!("flow.assign"),
                json!("user-1"),
                json!("f".repeat(64)),
                json!("record-1"),
                json!("{}"),
                json!(42),
                json!("{}"),
            ],
            now: 42,
        };
        let statement = plan_workflow_wave3(&command).unwrap();
        let converted = pg_sql(&statement.sql);
        assert!(!converted.contains('?'), "{converted}");
        for index in 1..=statement.values.len() {
            assert!(converted.contains(&format!("${index}")), "{converted}");
        }
        assert_eq!(returns_rows(&statement.sql), false);
    }

    #[test]
    fn row_returning_classification_covers_select_and_with() {
        assert!(returns_rows("SELECT 1"));
        assert!(returns_rows("  select id from t"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("UPDATE t SET x=1"));
        assert!(!returns_rows("INSERT INTO t VALUES(1) RETURNING id"));
    }
}
