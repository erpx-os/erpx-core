use crate::adapters::native_operations_plan_sql::{
    lock_plan, lock_plan_bind_count, write_plan, write_plan_bind_count,
};
use crate::adapters::native_operations_read_exec::{
    is_executable, resolve_read, row_json, sql_with_dollar_binds,
};
use crate::adapters::native_operations_read_sql::read_statement;
use crate::adapters::operations_http::{
    OperationsPlanExecuteFuture, OperationsPlanExecutePort, OperationsPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use std::collections::BTreeMap;
use sqlx::{Arguments, AssertSqlSafe, Connection};

pub const MAX_ROWS: usize = 5000;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "OPERATIONS_PLAN_EXECUTE_INVALID",
        "Use one executable planned Operations statement.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_PLAN_EXECUTE_UNAVAILABLE",
        "The Operations plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Operations plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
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
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| invalid())?,
            Value::Array(_) | Value::Object(_) => arguments
                .add(value.to_string())
                .map_err(|_| invalid())?,
        }
    }
    Ok(arguments)
}

pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE")
        || sql.contains("FOR SHARE")
        || sql.contains("LOCK TABLE")
        || sql.contains("pg_advisory_xact_lock")
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    head.starts_with("SELECT")
        || head.starts_with("WITH")
        || head.contains(" RETURNING ")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPlan {
    pub kind: String,
    pub sql: String,
    pub binds: Vec<Value>,
    pub lock: bool,
    pub write: bool,
}

fn resolved(
    kind: &str,
    sql: &str,
    binds: Vec<Value>,
    lock: bool,
    write: bool,
) -> Result<ResolvedPlan, BusinessError> {
    if placeholder_count(sql) != binds.len() {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql: sql.to_owned(),
        binds,
        lock,
        write,
    })
}

pub fn resolve_plan(
    kind: &str,
    values: &[Value],
    runtime_predicate: Option<&str>,
    runtime_prefix: Option<&str>,
    runtime_scheduled: Option<&str>,
) -> Result<ResolvedPlan, BusinessError> {
    if let Some(sql) = lock_plan(kind) {
        if lock_plan_bind_count(kind) != Some(values.len()) {
            return Err(invalid());
        }
        return resolved(kind, sql, values.to_vec(), true, false);
    }
    if let Some(sql) = write_plan(kind) {
        if write_plan_bind_count(kind) != Some(values.len()) {
            return Err(invalid());
        }
        return resolved(kind, sql, values.to_vec(), false, true);
    }
    let (sql, binds) = resolve_read(
        kind,
        values,
        runtime_predicate,
        runtime_prefix,
        runtime_scheduled,
    )
    .ok_or_else(invalid)?;
    if !is_executable(&sql) {
        return Err(invalid());
    }
    resolved(kind, &sql, binds, false, false)
}

pub fn executes_read(kind: &str) -> bool {
    read_statement(kind).is_some_and(|statement| is_executable(statement.sql))
}

pub fn executes_plan(kind: &str) -> bool {
    lock_plan(kind).is_some() || write_plan(kind).is_some() || executes_read(kind)
}

pub fn resolves(kind: &str) -> bool {
    executes_plan(kind)
}

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if placeholder_count(sql) != values.len() {
        return Err(invalid());
    }
    let arguments = bind_values(values)?;
    let converted = sql_with_dollar_binds(sql);
    if returns_rows(sql) {
        let rows = sqlx::query_with(AssertSqlSafe(converted), arguments)
            .persistent(false)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows.iter().map(row_json).collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(AssertSqlSafe(converted), arguments)
            .persistent(false)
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
    runtime_predicate: Option<&str>,
    runtime_prefix: Option<&str>,
    runtime_scheduled: Option<&str>,
) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(
        kind,
        values,
        runtime_predicate,
        runtime_prefix,
        runtime_scheduled,
    )?;
    execute_plan_statement(connection, &resolved.sql, &resolved.binds).await
}

pub struct PgOperationsPlanExecutor {
    pools: BTreeMap<(String, String), DatabasePool>,
}

impl PgOperationsPlanExecutor {
    pub fn new(pools: BTreeMap<(String, String), DatabasePool>) -> Self {
        Self { pools }
    }

    pub fn for_target(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        pool: DatabasePool,
    ) -> Self {
        let mut pools = BTreeMap::new();
        pools.insert((host.into(), holding_slug.into()), pool);
        Self { pools }
    }

    pub fn resolves(kind: &str) -> bool {
        resolves(kind)
    }
}

impl OperationsPlanExecutePort for PgOperationsPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: OperationsPlanExecuteRequest<'a>,
    ) -> OperationsPlanExecuteFuture<'a> {
        Box::pin(async move {
            let resolved = resolve_plan(
                request.kind,
                request.values,
                request.runtime_predicate,
                request.runtime_prefix,
                request.runtime_scheduled,
            )?;
            let pool = self
                .pools
                .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
                .cloned()
                .ok_or_else(unavailable)?;
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let resolved = resolved.clone();
                Box::pin(async move {
                    execute_plan_statement(connection, &resolved.sql, &resolved.binds)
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
    use crate::adapters::native_operations_read_sql::{
        RD_APP_UPLOAD_TASK_STATE, RD_BETA_MANAGEMENT_TASK_FILE_OWNER,
        RD_STAFF_TASK_READ_ROW_FRAG, read_statement,
    };
    use serde_json::json;

    fn dummies(count: usize) -> Vec<Value> {
        (0..count)
            .map(|index| json!(format!("value-{index}")))
            .collect()
    }

    #[test]
    fn placeholder_count_ignores_literals() {
        assert_eq!(placeholder_count("SELECT '?' , ?::text, \"a?b\", (?,?)"), 3);
        assert_eq!(placeholder_count("SELECT 'it''s ?', ?"), 1);
        assert_eq!(placeholder_count("LOCK TABLE staff_tasks IN SHARE MODE"), 0);
        assert_eq!(
            placeholder_count("UPDATE staff_tasks SET version=version+1,updated_at=? WHERE id=? AND version=?"),
            3
        );
    }

    #[test]
    fn bind_values_accept_scalars_and_json_text_forms() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("company-1"),
                json!(["a", "b"]),
                json!([1, 1.5, 2]),
                json!([]),
                json!({}),
                json!({"k": "v"}),
            ])
            .is_ok()
        );
    }

    #[test]
    fn resolve_covers_read_lock_and_write_kinds() {
        let read = resolve_plan(RD_APP_UPLOAD_TASK_STATE, &dummies(2), None, None, None).unwrap();
        let statement = read_statement(RD_APP_UPLOAD_TASK_STATE).expect("read kind");
        assert_eq!(read.sql, statement.sql);
        assert_eq!(read.binds, dummies(2));
        assert!(!read.lock && !read.write);
        let lock =
            resolve_plan("operations_lock_command_receipts", &[], None, None, None).unwrap();
        assert!(lock.lock && !lock.write);
        assert_eq!(lock.sql, "LOCK TABLE command_receipts IN SHARE MODE");
        let write = resolve_plan(
            "operations_write_staff_task_version_step",
            &dummies(3),
            None,
            None,
            None,
        )
        .unwrap();
        assert!(write.write && !write.lock);
        assert!(write
            .sql
            .starts_with("UPDATE staff_tasks SET version=version+1"));
        let fragment = resolve_plan(
            RD_STAFF_TASK_READ_ROW_FRAG,
            &dummies(11),
            Some("t.company_id=?"),
            None,
            None,
        )
        .unwrap();
        assert!(fragment.sql.contains("t.company_id=?"));
        assert_eq!(fragment.binds.len(), 11);
        assert!(!fragment.lock && !fragment.write);
    }

    #[test]
    fn resolve_rejects_correlated_fragments_forged_kinds_and_wrong_arity() {
        for kind in ["", "operations_rd_unknown", "SELECT * FROM staff_tasks"] {
            assert_eq!(
                resolve_plan(kind, &dummies(2), None, None, None)
                    .unwrap_err()
                    .code,
                "OPERATIONS_PLAN_EXECUTE_INVALID",
                "{kind}"
            );
            assert!(!executes_plan(kind), "{kind}");
            assert!(!PgOperationsPlanExecutor::resolves(kind), "{kind}");
        }
        assert_eq!(
            resolve_plan(RD_BETA_MANAGEMENT_TASK_FILE_OWNER, &[], None, None, None)
                .unwrap_err()
                .code,
            "OPERATIONS_PLAN_EXECUTE_INVALID"
        );
        assert!(!executes_read(RD_BETA_MANAGEMENT_TASK_FILE_OWNER));
        assert!(!executes_plan(RD_BETA_MANAGEMENT_TASK_FILE_OWNER));
        assert!(resolve_plan(RD_APP_UPLOAD_TASK_STATE, &dummies(1), None, None, None).is_err());
        assert!(resolve_plan(RD_APP_UPLOAD_TASK_STATE, &dummies(3), None, None, None).is_err());
        assert!(resolve_plan(
            RD_STAFF_TASK_READ_ROW_FRAG,
            &dummies(10),
            None,
            None,
            None
        )
        .is_err());
        assert!(resolve_plan("operations_lock_command_receipts", &dummies(1), None, None, None)
            .is_err());
        assert!(resolve_plan(
            "operations_write_staff_task_version_step",
            &dummies(2),
            None,
            None,
            None
        )
        .is_err());
        assert!(resolve_plan(
            RD_APP_UPLOAD_TASK_STATE,
            &dummies(2),
            Some("TRUE"),
            None,
            None
        )
        .is_err());
    }

    #[test]
    fn every_lock_and_write_kind_resolves_with_exact_arity() {
        for kind in [
            "operations_lock_legacy_routine_sources",
            "operations_lock_project_task_source",
            "operations_lock_project_settlement_sources",
            "operations_lock_work_settlement_sources",
            "operations_lock_command_receipts",
            "operations_lock_task_attachment_sources",
            "operations_lock_task_attachment_read_sources",
            "operations_lock_work_task_alert_sources",
            "operations_lock_work_task_purchase_sources",
            "operations_lock_evaluation_task_sources",
        ] {
            let resolved = resolve_plan(kind, &[], None, None, None)
                .unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.lock && !resolved.write, "{kind}");
            assert!(resolved.sql.starts_with("LOCK TABLE "), "{kind}");
            assert_eq!(placeholder_count(&resolved.sql), 0, "{kind}");
            assert!(executes_plan(kind) && resolves(kind), "{kind}");
        }
        let write = resolve_plan(
            "operations_write_staff_task_version_step",
            &dummies(3),
            None,
            None,
            None,
        )
        .unwrap();
        assert!(write.write && !write.lock);
        assert!(executes_plan("operations_write_staff_task_version_step"));
        assert!(executes_plan(RD_APP_UPLOAD_TASK_STATE));
        assert!(executes_read(RD_APP_UPLOAD_TASK_STATE));
        assert!(PgOperationsPlanExecutor::resolves(
            RD_APP_UPLOAD_TASK_STATE
        ));
    }

    #[test]
    fn lock_and_returning_classification_separates_effects_from_reads() {
        assert!(is_lock_sql("LOCK TABLE staff_tasks IN SHARE MODE"));
        assert!(is_lock_sql("SELECT id FROM t WHERE id=? FOR UPDATE"));
        assert!(is_lock_sql("SELECT id FROM t WHERE id=? FOR SHARE"));
        assert!(!is_lock_sql("SELECT state FROM staff_tasks WHERE id=?"));
        assert!(returns_rows("SELECT 1"));
        assert!(returns_rows("  select id from t"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(returns_rows("UPDATE t SET x=1 RETURNING id"));
        assert!(!returns_rows("UPDATE t SET x=1"));
        assert!(!returns_rows("LOCK TABLE t IN SHARE MODE"));
        assert_eq!(
            transaction_required().code,
            "OPERATIONS_PLAN_EXECUTE_TRANSACTION_REQUIRED"
        );
        assert_eq!(unavailable().code, "OPERATIONS_PLAN_EXECUTE_UNAVAILABLE");
        assert_eq!(invalid().code, "OPERATIONS_PLAN_EXECUTE_INVALID");
    }
}


