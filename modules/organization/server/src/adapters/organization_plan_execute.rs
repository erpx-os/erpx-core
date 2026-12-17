use crate::adapters::organization_owner_write::{
    lock_supported, owner_statement, statement_supported,
};
use crate::adapters::organization_owner_write_http::{
    OrganizationPlanExecuteFuture, OrganizationPlanExecutePort, OrganizationPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "ORGANIZATION_PLAN_EXECUTE_INVALID",
        "Use one executable planned Organization read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_PLAN_EXECUTE_UNAVAILABLE",
        "The Organization plan execution is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || head.get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
}

pub fn pg_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = 0_usize;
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

pub fn resolve(kind: &str, values: &[Value]) -> Result<(String, Vec<Value>), BusinessError> {
    if lock_supported(kind) || !statement_supported(kind) {
        return Err(invalid());
    }
    let (sql, bound) = owner_statement(kind, values).map_err(business)?;
    if !returns_rows(&sql) {
        return Err(invalid());
    }
    Ok((sql, bound))
}

fn cell(row: &sqlx::postgres::PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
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
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let (sql, bound) = resolve(kind, values)?;
    let arguments = bind_values(&bound)?;
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(pg_sql(&sql)), arguments)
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
    Ok(Value::Array(rows))
}

pub struct PgOrganizationPlanExecutor {
    pool: DatabasePool,
}

impl PgOrganizationPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OrganizationPlanExecutePort for PgOrganizationPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: OrganizationPlanExecuteRequest<'a>,
    ) -> OrganizationPlanExecuteFuture<'a> {
        Box::pin(async move {
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            execute_plan_statement(&mut connection, request.kind, request.values).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::organization_owner_write::{
        ORG_GUARD_BRANCH_ACTIVE, ORG_LOCK_LEGACY_AUTHORITY, ORG_READ_SYSTEM_BRANCH_COMPANY,
        ORG_READ_SYSTEM_COMMERCIAL_COMPANIES,
    };
    use serde_json::json;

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
    fn statement_classification_accepts_only_row_returning_heads() {
        assert!(returns_rows("SELECT id FROM organization_nodes"));
        assert!(returns_rows("  select id FROM organization_nodes"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM organization_nodes)"));
        assert!(!returns_rows("(NOT (x) OR EXISTS(SELECT 1))"));
        assert!(!returns_rows("UPDATE organization_nodes SET display_name=?"));
        assert!(!returns_rows("LOCK TABLE organization_nodes IN SHARE MODE"));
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
                json!("company-1"),
            ])
            .is_ok()
        );
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
    }

    #[test]
    fn resolve_executes_only_registered_read_kinds_with_exact_arity() {
        let (sql, bound) = resolve(ORG_READ_SYSTEM_COMMERCIAL_COMPANIES, &[]).unwrap();
        assert!(returns_rows(&sql));
        assert!(bound.is_empty());
        let (sql, bound) = resolve(ORG_READ_SYSTEM_BRANCH_COMPANY, &[json!("branch-1")]).unwrap();
        assert!(sql.contains('?'));
        assert_eq!(bound, vec![json!("branch-1")]);
        assert!(resolve(ORG_READ_SYSTEM_BRANCH_COMPANY, &[]).is_err());
        assert!(resolve(ORG_READ_SYSTEM_BRANCH_COMPANY, &[json!("a"), json!("b")]).is_err());
        assert!(resolve("org_read_missing_kind", &[]).is_err());
    }

    #[test]
    fn resolve_rejects_locks_guards_and_writes() {
        assert!(resolve(ORG_LOCK_LEGACY_AUTHORITY, &[]).is_err());
        assert!(
            resolve(ORG_GUARD_BRANCH_ACTIVE, &[json!("company"), json!("branch")]).is_err()
        );
    }
}
