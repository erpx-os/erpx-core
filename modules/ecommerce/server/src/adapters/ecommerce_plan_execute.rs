use super::ecommerce_read_tail_r16;
use super::ecommerce_read_tail_r33;
use crate::domain::command::request_invalid;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::{Arguments, AssertSqlSafe, Column, Row, TypeInfo};
use std::future::Future;
use std::pin::Pin;

pub const MAX_ROWS: usize = 5000;

pub type EcommercePlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;

pub struct EcommercePlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
}

pub trait EcommercePlanExecutor: Send + Sync {
    fn execute_read<'a>(
        &'a self,
        request: EcommercePlanExecuteRequest<'a>,
    ) -> EcommercePlanExecuteFuture<'a>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_PLAN_UNAVAILABLE",
        "The native Ecommerce plan execution is unavailable.",
    )
}

pub fn resolve_read(kind: &str, values: &[Value]) -> Option<&'static str> {
    if let Some(statement) = ecommerce_read_tail_r16::plan(kind) {
        if statement.category == ecommerce_read_tail_r16::PlanCategory::Read
            && statement.bind_count == values.len()
        {
            return Some(statement.sql);
        }
        return None;
    }
    if let Some(statement) = ecommerce_read_tail_r33::plan(kind) {
        if statement.category == ecommerce_read_tail_r33::PlanCategory::Read
            && statement.tokens.is_empty()
            && statement.bind_count == values.len()
        {
            return Some(statement.sql);
        }
        return None;
    }
    None
}

pub fn command_plan_executes(kind: &str, values: &[Value]) -> bool {
    resolve_read(kind, values).is_some()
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
                .map_err(|_| request_invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| request_invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| request_invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| request_invalid())?;
                } else {
                    return Err(request_invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| request_invalid())?,
            Value::Array(_) | Value::Object(_) => return Err(request_invalid()),
        }
    }
    Ok(arguments)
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

pub struct PgEcommercePlanExecutor {
    pool: DatabasePool,
}

impl PgEcommercePlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(
        &self,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<Value>, BusinessError> {
        let Some(sql) = resolve_read(kind, values) else {
            return Ok(None);
        };
        let arguments = bind_values(values)?;
        let rows = sqlx::query_with(AssertSqlSafe(pg_sql(sql)), arguments)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(Value::Array(rows)))
    }
}

impl EcommercePlanExecutor for PgEcommercePlanExecutor {
    fn execute_read<'a>(
        &'a self,
        request: EcommercePlanExecuteRequest<'a>,
    ) -> EcommercePlanExecuteFuture<'a> {
        Box::pin(async move { self.execute(request.kind, request.values).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_standalone_reads_execute() {
        let texts = |n: usize| vec![json!("x"); n];
        for (kind, binds) in [
            ("ecommerce_rd_listing_witness", 2),
            ("ecommerce_rd_listing_image", 2),
            ("ecommerce_rd_listing_channel_row", 2),
            ("ecommerce_rd_purchase_module_assignment", 2),
            ("ecommerce_rd_purchase_receipt", 5),
        ] {
            assert!(command_plan_executes(kind, &texts(binds)), "{kind}");
            assert!(!command_plan_executes(kind, &texts(binds - 1)), "{kind}");
            assert!(!command_plan_executes(kind, &texts(binds + 1)), "{kind}");
        }
        for (kind, binds) in [
            ("ecommerce_guard_listing_version", 3),
            ("ecommerce_attachment_version_step", 3),
            ("ecommerce_rd_file_allowed", 3),
            ("ecommerce_rd_file_reviewer", 9),
            ("ecommerce_rd_purchase_release", 1),
            ("ecommerce_rd_package_obligations", 1),
            ("ecommerce_guard_file_authority", 6),
            ("ecommerce_guard_file_review", 9),
            ("ecommerce_guard_file_module", 3),
            ("ecommerce_unknown_kind", 0),
        ] {
            assert!(!command_plan_executes(kind, &texts(binds)), "{kind}");
            assert!(resolve_read(kind, &texts(binds)).is_none(), "{kind}");
        }
    }

    #[test]
    fn resolved_statements_are_the_frozen_standalone_templates() {
        let reads =
            resolve_read("ecommerce_rd_listing_witness", &[json!("a"), json!("b")]).unwrap();
        assert_eq!(reads, ecommerce_read_tail_r16::LISTING_WITNESS_READ);
        assert_eq!(reads.matches('?').count(), 2);
        let receipt = resolve_read(
            "ecommerce_rd_purchase_receipt",
            &[json!("a"), json!("b"), json!("c"), json!("d"), json!("e")],
        )
        .unwrap();
        assert_eq!(receipt, ecommerce_read_tail_r33::PURCHASE_RECEIPT_READ);
        assert!(!receipt.contains('{'));
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        for kind in [
            "ecommerce_rd_listing_witness",
            "ecommerce_rd_purchase_receipt",
        ] {
            let values = vec![json!("x"); if kind.ends_with("receipt") { 5 } else { 2 }];
            let sql = pg_sql(resolve_read(kind, &values).unwrap());
            assert!(!sql.contains('?'), "{kind}");
            assert_eq!(sql.matches('$').count(), values.len(), "{kind}");
        }
    }

    #[test]
    fn bind_values_accept_scalars_and_reject_composite_values() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("listing-1"),
            ])
            .is_ok()
        );
        assert_eq!(
            bind_values(&[json!([1, 2])]).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
        assert_eq!(
            bind_values(&[json!({"a": 1})]).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
    }
}
