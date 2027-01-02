use crate::adapters::native_read_http::{
    LegalPlanBranch, LegalPlanExecuteFuture, LegalPlanExecutePort, LegalPlanExecuteRequest,
};
use crate::adapters::native_read_plan::{plan_legal_guard, plan_legal_read, plan_legal_write};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 10_001;
pub const MAX_TEXT: usize = 1_048_576;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_READ_PLAN_INVALID",
        "Use one bounded native Legal read plan.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PLAN_EXECUTE_UNAVAILABLE",
        "The Legal plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Legal plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn is_lock_sql(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("FOR UPDATE")
        || upper.contains("FOR SHARE")
        || upper.contains("LOCK TABLE")
        || upper.contains("PG_ADVISORY_XACT_LOCK")
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || head.get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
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
            Value::String(text) => {
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text.clone()).map_err(|_| invalid())?;
            }
            Value::Null => {
                arguments
                    .add(Option::<String>::None)
                    .map_err(|_| invalid())?;
            }
            Value::Bool(flag) => {
                arguments.add(*flag).map_err(|_| invalid())?;
            }
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    Ok(arguments)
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

pub fn row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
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
    guard: bool,
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if guard || returns_rows(sql) {
        let (converted, count) = convert(sql);
        if count != values.len() {
            return Err(invalid());
        }
        let effective = if guard {
            format!("SELECT ({converted}) AS allowed")
        } else {
            converted
        };
        let arguments = bind_values(values)?;
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments)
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
        let (converted, count) = convert(sql);
        if count != values.len() {
            return Err(invalid());
        }
        let arguments = bind_values(values)?;
        let result = sqlx::query_with(sqlx::AssertSqlSafe(converted), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub fn resolve(
    branch: LegalPlanBranch,
    kind: &str,
    values: &[Value],
) -> Result<(String, Vec<Value>, bool), BusinessError> {
    match branch {
        LegalPlanBranch::Read => {
            let statement = plan_legal_read(kind, values)?;
            Ok((statement.sql, statement.values, false))
        }
        LegalPlanBranch::Guard => {
            let statement = plan_legal_guard(kind, values)?;
            Ok((statement.sql, statement.values, true))
        }
        LegalPlanBranch::Write => {
            let statement = plan_legal_write(kind, values)?;
            Ok((statement.sql, statement.values, false))
        }
    }
}

pub async fn execute_plan(
    connection: &mut PgConnection,
    branch: LegalPlanBranch,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let (sql, planned, guard) = resolve(branch, kind, values)?;
    execute_plan_statement(connection, &sql, &planned, guard).await
}

pub struct PgLegalPlanExecutor {
    pool: DatabasePool,
}

impl PgLegalPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LegalPlanExecutePort for PgLegalPlanExecutor {
    fn execute_plan<'a>(&'a self, request: LegalPlanExecuteRequest<'a>) -> LegalPlanExecuteFuture<'a> {
        Box::pin(async move {
            let (sql, planned, guard) = resolve(request.branch, request.kind, request.values)?;
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let sql = sql.clone();
                    let planned = planned.clone();
                    Box::pin(async move {
                        execute_plan_statement(&mut *connection, &sql, &planned, guard)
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
    use serde_json::json;

    #[test]
    fn pg_sql_renumbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(
            pg_sql("UPDATE t SET a=? WHERE id=?"),
            "UPDATE t SET a=$1 WHERE id=$2"
        );
    }

    #[test]
    fn bind_values_count_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(
            bind_values(&[json!("company-1"), Value::Null, json!(7), json!(true)]).is_ok()
        );
        assert!(bind_values(&[json!({"x": 1})]).is_err());
        assert!(bind_values(&[json!([1, 2])]).is_err());
    }

    #[test]
    fn statement_classification_accepts_only_row_returning_or_guard_heads() {
        assert!(returns_rows("SELECT * FROM legal_items"));
        assert!(returns_rows("  select id FROM legal_documents"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM legal_items)"));
        assert!(!returns_rows("UPDATE legal_law_revisions SET state=?"));
        assert!(is_lock_sql("SELECT * FROM legal_items FOR UPDATE"));
        assert!(is_lock_sql("SELECT pg_advisory_xact_lock(1)"));
        assert!(!is_lock_sql("SELECT * FROM legal_items WHERE id=?"));
    }

    #[test]
    fn resolve_dispatches_each_branch_and_rejects_cross_branch_kinds() {
        let (read_sql, read_values, guard) =
            resolve(LegalPlanBranch::Read, "legal_rd_portal_document_summary", &[json!("doc-1")])
                .unwrap();
        assert!(read_sql.starts_with("SELECT"));
        assert_eq!(read_values, vec![json!("doc-1")]);
        assert!(!guard);
        let (guard_sql, _, guard) = resolve(
            LegalPlanBranch::Guard,
            "legal_guard_settings_enabled",
            &[json!("company-1")],
        )
        .unwrap();
        assert!(guard_sql.starts_with("EXISTS"));
        assert!(guard);
        let (write_sql, _, guard) = resolve(
            LegalPlanBranch::Write,
            "legal_write_doc_review_update",
            &[json!("approved"), json!("user-1"), json!(1), json!("done reviewing"), json!("rev-1")],
        )
        .unwrap();
        assert!(write_sql.starts_with("UPDATE"));
        assert!(!guard);
        assert!(
            resolve(LegalPlanBranch::Guard, "legal_rd_portal_document_summary", &[json!("doc-1")])
                .is_err()
        );
        assert!(
            resolve(LegalPlanBranch::Read, "legal_guard_settings_enabled", &[json!("company-1")])
                .is_err()
        );
        assert!(resolve(LegalPlanBranch::Read, "legal_kind_does_not_exist", &[]).is_err());
    }
}
