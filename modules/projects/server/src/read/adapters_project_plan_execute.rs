use crate::read::adapters_native_guard_sql::guard_statement;
use crate::read::adapters_native_lock_sql::lock_statement;
use crate::read::adapters_native_read_sql::{read_statement, write_statement};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

#[path = "adapters_native_read_plan.rs"]
mod eng_plan;

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 16 * 1024;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PROJECTS_PLAN_EXECUTE_INVALID",
        "Use one executable planned Projects statement.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_PLAN_EXECUTE_UNAVAILABLE",
        "The Projects plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Projects plan lock requires the caller's transaction.",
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
            Value::String(text) => {
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text.clone()).map_err(|_| invalid())?;
            }
            Value::Array(_) | Value::Object(_) => return Err(invalid()),
        }
    }
    Ok(arguments)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPlan {
    pub kind: String,
    pub sql: String,
    pub binds: Vec<Value>,
    pub guard: bool,
    pub write: bool,
}

pub fn resolve_plan(
    kind: &str,
    values: &[Value],
    guard: bool,
    write: bool,
) -> Result<ResolvedPlan, BusinessError> {
    if guard && write {
        return Err(invalid());
    }
    if guard {
        let statement = guard_statement(kind).ok_or_else(invalid)?;
        if values.len() != statement.bind_count {
            return Err(invalid());
        }
        return Ok(ResolvedPlan {
            kind: kind.to_owned(),
            sql: statement.condition.to_owned(),
            binds: values.to_vec(),
            guard,
            write,
        });
    }
    if write {
        let statement = write_statement(kind).ok_or_else(invalid)?;
        if values.len() != statement.bind_count {
            return Err(invalid());
        }
        return Ok(ResolvedPlan {
            kind: kind.to_owned(),
            sql: statement.sql.to_owned(),
            binds: values.to_vec(),
            guard,
            write,
        });
    }
    if eng_plan::eng_template(kind).is_some() {
        let planned = eng_plan::plan_eng_read(kind, values).map_err(|_| invalid())?;
        return Ok(ResolvedPlan {
            kind: kind.to_owned(),
            sql: planned.sql,
            binds: planned.values,
            guard,
            write,
        });
    }
    if let Some(statement) = lock_statement(kind) {
        if values.len() != statement.bind_count {
            return Err(invalid());
        }
        return Ok(ResolvedPlan {
            kind: kind.to_owned(),
            sql: statement.sql.to_owned(),
            binds: values.to_vec(),
            guard,
            write,
        });
    }
    let statement = read_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql: statement.sql.to_owned(),
        binds: values.to_vec(),
        guard,
        write,
    })
}

pub fn resolve_read(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    let resolved = resolve_plan(kind, values, false, false)?;
    if !returns_rows(&resolved.sql) || is_lock_sql(&resolved.sql) {
        return Err(invalid());
    }
    Ok(resolved)
}

pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE")
        || sql.contains("FOR SHARE")
        || sql.contains("LOCK TABLE")
        || sql.contains("pg_advisory_xact_lock")
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    (head.starts_with("SELECT") || head.starts_with("WITH"))
        && !sql.contains("pg_advisory_xact_lock")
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

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
    guard: bool,
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(values)?;
    let converted = pg_sql(sql);
    let effective = if guard {
        format!("SELECT ({converted}) AS allowed")
    } else {
        converted
    };
    if guard || returns_rows(sql) {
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
        let result = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments)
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
    guard: bool,
    write: bool,
) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(kind, values, guard, write)?;
    execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await
}

pub async fn execute_read(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let resolved = resolve_read(kind, values)?;
    let reply =
        execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await?;
    reply
        .get("rows")
        .cloned()
        .ok_or_else(unavailable)
}

pub struct PgProjectsPlanExecutor {
    pool: DatabasePool,
}

impl PgProjectsPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(
        &self,
        kind: &str,
        values: &[Value],
        guard: bool,
        write: bool,
    ) -> Result<Value, BusinessError> {
        let resolved = resolve_plan(kind, values, guard, write)?;
        self.execute_resolved(resolved.sql, resolved.binds, resolved.guard)
            .await
    }

    pub async fn execute_read_pool(
        &self,
        kind: &str,
        values: &[Value],
    ) -> Result<Value, BusinessError> {
        let resolved = resolve_read(kind, values)?;
        let reply = self
            .execute_resolved(resolved.sql, resolved.binds, resolved.guard)
            .await?;
        reply.get("rows").cloned().ok_or_else(unavailable)
    }

    pub async fn execute_statement(
        &self,
        sql: &str,
        values: &[Value],
        guard: bool,
    ) -> Result<Value, BusinessError> {
        self.execute_resolved(sql.to_owned(), values.to_vec(), guard)
            .await
    }

    async fn execute_resolved(
        &self,
        sql: String,
        values: Vec<Value>,
        guard: bool,
    ) -> Result<Value, BusinessError> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let sql = sql.clone();
            let values = values.clone();
            Box::pin(async move {
                execute_plan_statement(connection, &sql, &values, guard)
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
    use crate::read::adapters_native_guard_sql::GUARD_ATTACHMENT_PROJECT_VERSION;
    use crate::read::adapters_native_lock_sql::PROJECTS_LOCK_PROJECT_SHARE;
    use crate::read::adapters_native_lock_sql::PROJECTS_LOCK_PROJECT_MEMBERS_SHARE;
    use super::eng_plan::RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG;
    use crate::read::adapters_native_read_sql::{
        RD_FRAGMENT_TASK_OWNER_HT, RD_TASK_ALERT_IMAGE, WRITE_ATTACHMENT_VERSION_STEP,
        read_statement,
    };
    use serde_json::json;

    #[test]
    fn bind_values_accept_scalars_and_count_text_in_scalars() {
        assert!(bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("\u{0e01}".repeat(MAX_TEXT)),
            json!("\u{1f600}".repeat(MAX_TEXT)),
        ])
        .is_ok());
        assert!(bind_values(&[json!("\u{0e01}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
        assert_eq!(
            bind_values(&[json!("\u{0e01}".repeat(MAX_TEXT + 1))])
                .unwrap_err()
                .code,
            "PROJECTS_PLAN_EXECUTE_INVALID"
        );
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
    fn resolve_covers_read_guard_lock_and_write_branches() {
        let read = resolve_plan(RD_TASK_ALERT_IMAGE, &[json!("task-1"), json!("company-1")], false, false).unwrap();
        assert_eq!(read.sql, read_statement(RD_TASK_ALERT_IMAGE).unwrap().sql);
        assert!(!read.guard && !read.write);
        let guard = resolve_plan(
            GUARD_ATTACHMENT_PROJECT_VERSION,
            &[json!("project-1"), json!("company-1"), json!(3)],
            true,
            false,
        )
        .unwrap();
        assert!(guard.sql.starts_with("EXISTS(SELECT 1"));
        assert!(guard.guard && !guard.write);
        let lock = resolve_plan(
            PROJECTS_LOCK_PROJECT_SHARE,
            &[json!("project-1"), json!("company-1")],
            false,
            false,
        )
        .unwrap();
        assert!(lock.sql.ends_with("FOR SHARE"));
        assert!(!lock.guard && !lock.write);
        let write = resolve_plan(
            WRITE_ATTACHMENT_VERSION_STEP,
            &[json!("now"), json!("project-1"), json!(1), json!("company-1")],
            false,
            true,
        )
        .unwrap();
        assert!(write.sql.starts_with("UPDATE staff_projects"));
        assert!(write.write && !write.guard);
    }

    #[test]
    fn resolve_rejects_forged_kinds_wrong_arity_and_mixed_branches() {
        let cases: Vec<(&str, Vec<Value>, bool, bool)> = vec![
            ("projects_rd_missing_kind", vec![json!("a")], false, false),
            ("SELECT * FROM staff_projects", vec![], false, false),
            (WRITE_ATTACHMENT_VERSION_STEP, vec![json!(1)], false, true),
            (RD_TASK_ALERT_IMAGE, vec![json!("t"), json!("c")], false, true),
            (RD_TASK_ALERT_IMAGE, vec![json!("t")], false, false),
            (RD_TASK_ALERT_IMAGE, vec![json!("t"), json!("c"), json!("x")], false, false),
            (GUARD_ATTACHMENT_PROJECT_VERSION, vec![json!("p")], true, false),
            (GUARD_ATTACHMENT_PROJECT_VERSION, vec![json!("p"), json!("c"), json!(1)], false, false),
            (GUARD_ATTACHMENT_PROJECT_VERSION, vec![json!("p"), json!("c"), json!(1)], true, true),
            (PROJECTS_LOCK_PROJECT_SHARE, vec![json!("p"), json!("c")], true, false),
            (PROJECTS_LOCK_PROJECT_SHARE, vec![json!("p")], false, false),
            (WRITE_ATTACHMENT_VERSION_STEP, vec![json!("n"), json!("p"), json!(1)], false, false),
            ("", vec![], false, false),
        ];
        for (kind, values, guard, write) in cases {
            assert!(
                resolve_plan(kind, &values, guard, write).is_err(),
                "{kind} guard={guard} write={write}"
            );
        }
    }

    #[test]
    fn resolve_read_accepts_row_reads_and_rejects_fragments_locks_guards_writes() {
        let read = resolve_read(RD_TASK_ALERT_IMAGE, &[json!("task-1"), json!("company-1")]).unwrap();
        assert!(returns_rows(&read.sql));
        assert!(resolve_read(RD_FRAGMENT_TASK_OWNER_HT, &[]).is_err());
        assert!(resolve_read(PROJECTS_LOCK_PROJECT_SHARE, &[json!("p"), json!("c")]).is_err());
        assert!(resolve_read(PROJECTS_LOCK_PROJECT_MEMBERS_SHARE, &[]).is_err());
        assert!(
            resolve_read(
                GUARD_ATTACHMENT_PROJECT_VERSION,
                &[json!("p"), json!("c"), json!(1)]
            )
            .is_err()
        );
        assert!(
            resolve_read(
                WRITE_ATTACHMENT_VERSION_STEP,
                &[json!("n"), json!("p"), json!(1)]
            )
            .is_err()
        );
    }

    #[test]
    fn resolve_rejects_drifted_scheduled_eng_reads() {
        let template = eng_plan::eng_template(RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG).unwrap();
        let mut missing: Vec<Value> = (0..template.bind_count).map(|_| json!("x")).collect();
        assert!(resolve_plan(RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG, &missing, false, false).is_err());
        missing.push(json!("not-a-scheduled-predicate"));
        assert!(resolve_plan(RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG, &missing, false, false).is_err());
        missing.push(json!("extra"));
        assert!(resolve_plan(RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG, &missing, false, false).is_err());
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        let lock = resolve_plan(
            PROJECTS_LOCK_PROJECT_SHARE,
            &[json!("p"), json!("c")],
            false,
            false,
        )
        .unwrap();
        assert!(is_lock_sql(&lock.sql));
        assert!(returns_rows(&lock.sql));
        let table_lock = resolve_plan(PROJECTS_LOCK_PROJECT_MEMBERS_SHARE, &[], false, false).unwrap();
        assert!(is_lock_sql(&table_lock.sql));
        assert!(!returns_rows(&table_lock.sql));
        let read = resolve_plan(RD_TASK_ALERT_IMAGE, &[json!("t"), json!("c")], false, false).unwrap();
        assert!(!is_lock_sql(&read.sql));
        assert!(returns_rows(&read.sql));
        let write = resolve_plan(
            WRITE_ATTACHMENT_VERSION_STEP,
            &[json!("n"), json!("p"), json!(1), json!("c")],
            false,
            true,
        )
        .unwrap();
        assert!(!is_lock_sql(&write.sql));
        assert!(!returns_rows(&write.sql));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM staff_projects)"));
        assert!(returns_rows("  select id FROM staff_projects"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
    }
}
