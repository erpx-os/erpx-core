use crate::adapters::native_read_sql::{PlanClass, PlanStatement, plan_statement};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MAINTENANCE_PLAN_QUERY_INVALID",
        "Use one registered Maintenance plan kind and its bounded values.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_MAINTENANCE_PLAN_UNAVAILABLE",
        "The native Maintenance plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MAINTENANCE_PLAN_TRANSACTION_REQUIRED",
        "The Maintenance plan lock requires the caller's transaction.",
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
            Value::Array(_) | Value::Object(_) => return Err(invalid()),
        }
    }
    Ok(arguments)
}

pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<&'static PlanStatement, BusinessError> {
    let statement = plan_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    Ok(statement)
}

pub fn returns_rows(statement: &PlanStatement) -> bool {
    matches!(statement.class, PlanClass::Read | PlanClass::Guard)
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
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    statement: &PlanStatement,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if statement.class == PlanClass::Lock && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(values)?;
    let sql = pg_sql(statement.sql);
    if returns_rows(statement) {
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

pub async fn execute_plan(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let statement = resolve_plan(kind, values)?;
    execute_plan_statement(connection, statement, values).await
}

pub struct PgMaintenancePlanExecutor {
    pool: DatabasePool,
}

impl PgMaintenancePlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(&self, kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
        let statement = resolve_plan(kind, values)?;
        let values = values.to_vec();
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let values = values.clone();
            Box::pin(async move {
                execute_plan_statement(connection, statement, &values)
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
    use crate::adapters::native_read_sql::STATEMENTS;
    use serde_json::json;

    #[test]
    fn bind_values_accept_scalars_and_reject_composite_values() {
        let arguments = bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("h001"),
        ]);
        assert!(arguments.is_ok());
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
    }

    #[test]
    fn every_registered_kind_resolves_and_converts_with_exact_arity() {
        assert_eq!(STATEMENTS.len(), 38);
        for statement in STATEMENTS {
            let values = vec![Value::Null; statement.bind_count];
            assert_eq!(
                resolve_plan(statement.kind, &values).unwrap().kind,
                statement.kind
            );
            let converted = pg_sql(statement.sql);
            let mut bind = 0usize;
            let mut chars = converted.chars().peekable();
            while let Some(character) = chars.next() {
                match character {
                    '\'' | '"' => {
                        while let Some(next) = chars.next() {
                            if next == character {
                                if chars.peek() == Some(&character) {
                                    chars.next();
                                    continue;
                                }
                                break;
                            }
                        }
                    }
                    '?' => panic!("unconverted placeholder in {}", statement.kind),
                    '$' => {
                        let mut digits = String::new();
                        while let Some(next) = chars.peek() {
                            if next.is_ascii_digit() {
                                digits.push(chars.next().unwrap());
                            } else {
                                break;
                            }
                        }
                        bind += 1;
                        assert_eq!(digits, bind.to_string(), "{}", statement.kind);
                    }
                    _ => {}
                }
            }
            assert_eq!(bind, statement.bind_count, "{}", statement.kind);
        }
    }

    #[test]
    fn resolve_rejects_unknown_kind_wrong_arity_and_composite_binds() {
        assert!(resolve_plan("maintenance_rd_missing", &[]).is_err());
        assert!(resolve_plan("maintenance_rd_work_history", &[]).is_err());
        assert!(
            resolve_plan("maintenance_rd_work_history", &[json!(["a"]), json!(["b"])]).is_err()
        );
        let statement = resolve_plan("maintenance_rd_work_history", &[json!([1, 2])]).unwrap();
        assert_eq!(statement.class, PlanClass::Read);
        assert!(bind_values(&[json!([1, 2])]).is_err());
    }

    #[test]
    fn class_routing_separates_rows_from_effects() {
        for kind in [
            "maintenance_rd_work_history",
            "maintenance_gd_attachment_work",
        ] {
            let statement = plan_statement(kind).unwrap();
            assert!(returns_rows(statement), "{kind}");
        }
        for kind in [
            "maintenance_wr_attachment_work_version",
            "maintenance_lk_package_sources",
        ] {
            let statement = plan_statement(kind).unwrap();
            assert!(!returns_rows(statement), "{kind}");
        }
    }
}
