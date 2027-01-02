use crate::adapters::native_command_http::{CrmPlanExecuteFuture, CrmPlanExecutePort, CrmPlanExecuteRequest};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 16 * 1024;

pub fn invalid() -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "CRM_PLAN_EXECUTE_INVALID", "Use one executable planned CRM statement.")
}
pub fn unavailable() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "CRM_PLAN_EXECUTE_UNAVAILABLE", "The CRM plan execution is unavailable.")
}
pub fn transaction_required() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "CRM_PLAN_EXECUTE_TRANSACTION_REQUIRED", "The CRM plan lock requires the caller's transaction.")
}
fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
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
pub fn placeholder_count(sql: &str) -> usize {
    convert(sql).1
}
pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments.add(Option::<String>::None).map_err(|_| invalid())?,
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
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        if text.chars().count() > MAX_TEXT {
                            return Err(invalid());
                        }
                        texts.push(text.to_owned());
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if let Some(ints) = items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>() {
                    arguments.add(ints).map_err(|_| invalid())?;
                } else {
                    let text = value.to_string();
                    if text.chars().count() > MAX_TEXT {
                        return Err(invalid());
                    }
                    arguments.add(text).map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => {
                let text = value.to_string();
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text).map_err(|_| invalid())?;
            }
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
    pub lock: bool,
    pub write: bool,
}
pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE") || sql.contains("FOR SHARE") || sql.contains("LOCK TABLE") || sql.contains("pg_advisory_xact_lock")
}
pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    (head.starts_with("SELECT") || head.starts_with("WITH")) && !sql.contains("pg_advisory_xact_lock")
}
pub fn is_fragment_read(kind: &str) -> bool {
    crate::adapters::native_read_sql::read_statement(kind).is_some_and(|statement| statement.bind_count == 0)
}
pub fn executes_read(kind: &str) -> bool {
    crate::adapters::native_read_sql::is_enforcement_mode_kind(kind)
        || crate::adapters::native_read_sql::read_statement(kind).is_some_and(|statement| statement.bind_count > 0)
}
pub fn executes_guard(kind: &str) -> bool {
    crate::adapters::native_guard_sql::guard_statement(kind).is_some()
}
pub fn executes_write(kind: &str) -> bool {
    crate::adapters::native_read_sql::write_statement(kind).is_some()
}
pub fn executes_plan(kind: &str) -> bool {
    executes_read(kind) || executes_guard(kind) || executes_write(kind)
}
pub fn executes_lock(kind: &str) -> bool {
    crate::adapters::native_lock_sql::lock_statement(kind).is_some()
}
pub fn resolves(kind: &str) -> bool {
    executes_plan(kind) || executes_lock(kind)
}
fn resolved(kind: &str, sql: &str, binds: Vec<Value>, guard: bool, lock: bool, write: bool) -> Result<ResolvedPlan, BusinessError> {
    if placeholder_count(sql) != binds.len() {
        return Err(invalid());
    }
    Ok(ResolvedPlan { kind: kind.to_owned(), sql: sql.to_owned(), binds, guard, lock, write })
}
pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if crate::adapters::native_read_sql::is_enforcement_mode_kind(kind) {
        let mode = values.first().and_then(Value::as_str).ok_or_else(invalid)?;
        let statement = crate::adapters::native_read_sql::enforcement_mode_statement(kind, mode).ok_or_else(invalid)?;
        if values.len() != statement.bind_count + 1 {
            return Err(invalid());
        }
        return resolved(kind, statement.sql, values[1..].to_vec(), false, false, false);
    }
    if let Some(lock) = crate::adapters::native_lock_sql::lock_statement(kind) {
        if values.len() != lock.bind_count {
            return Err(invalid());
        }
        return resolved(kind, lock.sql, values.to_vec(), false, true, false);
    }
    if let Some(guard) = crate::adapters::native_guard_sql::guard_statement(kind) {
        if values.len() != guard.bind_count {
            return Err(invalid());
        }
        return resolved(kind, guard.condition, values.to_vec(), true, false, false);
    }
    if let Some(write) = crate::adapters::native_read_sql::write_statement(kind) {
        if values.len() != write.bind_count {
            return Err(invalid());
        }
        return resolved(kind, write.sql, values.to_vec(), false, false, true);
    }
    let statement = crate::adapters::native_read_sql::read_statement(kind).ok_or_else(invalid)?;
    if statement.bind_count == 0 || values.len() != statement.bind_count {
        return Err(invalid());
    }
    resolved(kind, statement.sql, values.to_vec(), false, false, false)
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
        "BOOL" => Ok(row.try_get::<Option<bool>, _>(name).map_err(|_| unavailable())?.map(Value::from).unwrap_or(Value::Null)),
        "INT2" => Ok(row.try_get::<Option<i16>, _>(name).map_err(|_| unavailable())?.map(|value| Value::from(i64::from(value))).unwrap_or(Value::Null)),
        "INT4" => Ok(row.try_get::<Option<i32>, _>(name).map_err(|_| unavailable())?.map(|value| Value::from(i64::from(value))).unwrap_or(Value::Null)),
        "INT8" => Ok(row.try_get::<Option<i64>, _>(name).map_err(|_| unavailable())?.map(Value::from).unwrap_or(Value::Null)),
        "FLOAT4" | "FLOAT8" => {
            let raw = row.try_get::<Option<f64>, _>(name).map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(value) => serde_json::Number::from_f64(value).map(Value::Number).ok_or_else(unavailable),
            }
        }
        "JSON" | "JSONB" => Ok(row.try_get::<Option<Value>, _>(name).map_err(|_| unavailable())?.unwrap_or(Value::Null)),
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

pub async fn execute_plan_statement(connection: &mut PgConnection, sql: &str, values: &[Value], guard: bool) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if placeholder_count(sql) != values.len() {
        return Err(invalid());
    }
    let arguments = bind_values(values)?;
    let converted = pg_sql(sql);
    let effective = if guard { format!("SELECT ({converted}) AS allowed") } else { converted };
    if guard || returns_rows(sql) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments).fetch_all(&mut *connection).await.map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows.iter().map(row_to_json).collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments).execute(&mut *connection).await.map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}
pub async fn execute_plan(connection: &mut PgConnection, kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(kind, values)?;
    execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await
}
pub struct PgCrmPlanExecutor {
    pool: DatabasePool,
}
impl PgCrmPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
    pub fn resolves(kind: &str) -> bool {
        resolves(kind)
    }
}
impl CrmPlanExecutePort for PgCrmPlanExecutor {
    fn execute_plan<'a>(&'a self, request: CrmPlanExecuteRequest<'a>) -> CrmPlanExecuteFuture<'a> {
        Box::pin(async move {
            let resolved = resolve_plan(request.kind, request.values)?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let resolved = resolved.clone();
                Box::pin(async move { execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await.map_err(PgTransactionError::Business) })
            })
            .await
            .map_err(persistence)
        })
    }

    fn validate_plan<'a>(&'a self, _request: CrmPlanExecuteRequest<'a>) -> CrmPlanExecuteFuture<'a> {
        Box::pin(async move { Ok(serde_json::json!({})) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dummies(count: usize) -> Vec<Value> {
        (0..count).map(|index| json!(index)).collect()
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"), "SELECT '?' , $1::text, \"a?b\", ($2,$3)");
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(placeholder_count("SELECT ? , ?"), 2);
    }

    #[test]
    fn bind_values_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1f600}".repeat(MAX_TEXT)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{00e9}".repeat(MAX_TEXT + 1)])]).is_err());
        assert!(bind_values(&[json!(vec![1, 2]), json!(true), Value::Null]).is_ok());
        assert!(bind_values(&[json!({"k": "\u{00e9}".repeat(MAX_TEXT)})]).is_err());
    }

    #[test]
    fn resolve_covers_reads_modes_guards_writes_and_locks() {
        let read = resolve_plan("crm_rd_collab_notification_lead", &dummies(2)).unwrap();
        assert_eq!(read.sql, "SELECT lead_id FROM crm_lead_activities WHERE id=? AND company_id=?");
        assert!(!read.guard && !read.lock && !read.write);
        let mode_values = { let mut values = vec![json!("disabled")]; values.extend(dummies(7)); values };
        let mode = resolve_plan("crm_rd_lead_records", &mode_values).unwrap();
        assert_eq!(mode.sql, crate::adapters::native_read_sql::read_statement("crm_rd_lead_records").unwrap().sql);
        assert_eq!(mode.binds, dummies(7));
        let guard = resolve_plan(crate::adapters::native_guard_sql::CRM_GUARD_WORKFLOW_CONTEXT, &dummies(6)).unwrap();
        assert!(guard.guard && !guard.lock && !guard.write);
        let write = resolve_plan(crate::adapters::native_read_sql::CRM_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP, &dummies(3)).unwrap();
        assert!(write.write && !write.guard && !write.lock);
        assert_eq!(write.sql, "UPDATE crm_accounts SET version=version+1,updated_at=? WHERE id=? AND version=?");
        let table_lock = resolve_plan(crate::adapters::native_lock_sql::CRM_LOCK_PURCHASE_SOURCES, &[]).unwrap();
        assert!(table_lock.lock && table_lock.sql.starts_with("LOCK TABLE "));
        let row_lock = resolve_plan(crate::adapters::native_lock_sql::CRM_LOCK_WORKFLOW_ACTIVE_CONTEXT, &dummies(2)).unwrap();
        assert!(row_lock.lock && row_lock.sql.contains("FOR UPDATE"));
    }

    #[test]
    fn resolve_rejects_fragments_forged_kinds_and_wrong_arity() {
        for kind in ["crm_rd_select_body_head", "crm_rd_source_scope_records", "crm_rd_source_scope_staff_read_denied_pms_denied", "crm_rd_source_scope_inbox", "crm_rd_lead_projection_scope", "crm_rd_lead_projection_scope_read_denied"] {
            assert_eq!(resolve_plan(kind, &[]).unwrap_err().code, "CRM_PLAN_EXECUTE_INVALID", "{kind}");
            assert!(is_fragment_read(kind), "{kind}");
            assert!(!resolves(kind), "{kind}");
            assert!(!PgCrmPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in ["", "bogus", "SELECT * FROM crm_leads", "crm_rd_not_registered"] {
            assert_eq!(resolve_plan(kind, &dummies(2)).unwrap_err().code, "CRM_PLAN_EXECUTE_INVALID", "{kind}");
            assert!(!resolves(kind), "{kind}");
        }
        assert!(resolve_plan("crm_rd_collab_notification_lead", &dummies(1)).is_err());
        assert!(resolve_plan("crm_rd_collab_notification_lead", &dummies(3)).is_err());
        assert!(resolve_plan("crm_rd_lead_records", &dummies(7)).is_err());
        assert!(resolve_plan("crm_rd_lead_records", &{ let mut v = vec![json!("bogus")]; v.extend(dummies(7)); v }).is_err());
    }

    #[test]
    fn every_registered_kind_resolves_with_exact_arity() {
        let registries: &[&[crate::adapters::native_read_sql::NativeReadStatement]] = &[
            crate::adapters::native_read_access_sql::READS,
            crate::adapters::native_read_analytics_sql::READS,
            crate::adapters::native_read_identity_sql::READS,
            crate::adapters::native_read_lead_sql::READS,
            crate::adapters::native_read_records_sql::READS,
            crate::adapters::native_read_workspace_sql::READS,
        ];
        for registry in registries {
            for statement in *registry {
                assert!(statement.bind_count > 0, "{}", statement.kind);
                assert_eq!(placeholder_count(statement.sql), statement.bind_count, "{}", statement.kind);
                let resolved = if crate::adapters::native_read_sql::is_enforcement_mode_kind(statement.kind) {
                    let mut values = vec![json!("disabled")];
                    values.extend(dummies(statement.bind_count));
                    resolve_plan(statement.kind, &values).unwrap_or_else(|_| panic!("{}", statement.kind))
                } else {
                    resolve_plan(statement.kind, &dummies(statement.bind_count)).unwrap_or_else(|_| panic!("{}", statement.kind))
                };
                assert_eq!(resolved.sql, statement.sql, "{}", statement.kind);
                assert_eq!(resolved.binds.len(), statement.bind_count, "{}", statement.kind);
                assert!(resolves(statement.kind), "{}", statement.kind);
            }
        }
        for kind in [crate::adapters::native_guard_sql::CRM_GUARD_ATTACHMENT_ACCOUNT_VERSION, crate::adapters::native_guard_sql::CRM_GUARD_ATTACHMENT_OPPORTUNITY_VERSION, crate::adapters::native_guard_sql::CRM_GUARD_ATTACHMENT_FILE_AUTHORITY, crate::adapters::native_guard_sql::CRM_GUARD_ATTACHMENT_FILE_ACCOUNT_SOURCE, crate::adapters::native_guard_sql::CRM_GUARD_ATTACHMENT_FILE_OPPORTUNITY_SOURCE, crate::adapters::native_guard_sql::CRM_GUARD_WORKFLOW_CONTEXT, crate::adapters::native_guard_sql::CRM_GUARD_WORKFLOW_ASSIGNMENT_VERSION, crate::adapters::native_guard_sql::CRM_GUARD_IAM_CURRENT_AUTHORITY, crate::adapters::native_guard_sql::CRM_GUARD_HR_APPOINTMENT] {
            let guard = crate::adapters::native_guard_sql::guard_statement(kind).expect(kind);
            let resolved = resolve_plan(kind, &dummies(guard.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.guard && resolved.sql == guard.condition, "{kind}");
            assert!(executes_guard(kind) && resolves(kind), "{kind}");
        }
        for kind in [crate::adapters::native_read_sql::CRM_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP, crate::adapters::native_read_sql::CRM_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP, crate::adapters::native_read_sql::CRM_WRITE_COMMAND_ASSERTION_CLEAR] {
            let write = crate::adapters::native_read_sql::write_statement(kind).expect(kind);
            let resolved = resolve_plan(kind, &dummies(write.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.write && resolved.sql == write.sql, "{kind}");
            assert!(executes_write(kind) && resolves(kind), "{kind}");
        }
        for kind in [crate::adapters::native_lock_sql::CRM_LOCK_PURCHASE_SOURCES, crate::adapters::native_lock_sql::CRM_LOCK_MARKETING_PACKAGE_OBLIGATIONS, crate::adapters::native_lock_sql::CRM_LOCK_SALES_PACKAGE_OBLIGATIONS, crate::adapters::native_lock_sql::CRM_LOCK_WORKFLOW_ACTIVE_CONTEXT, crate::adapters::native_lock_sql::CRM_LOCK_ASSIGNMENT_SHARE, crate::adapters::native_lock_sql::CRM_LOCK_FINANCE_BOOK_PROJECTION_IMMEDIATE, crate::adapters::native_lock_sql::CRM_LOCK_FINANCE_BOOK_PROJECTION_DEFERRED, crate::adapters::native_lock_sql::CRM_LOCK_FINANCE_ALL_CONSTRAINTS_IMMEDIATE] {
            let lock = crate::adapters::native_lock_sql::lock_statement(kind).expect(kind);
            let resolved = resolve_plan(kind, &dummies(lock.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.lock && resolved.sql == lock.sql, "{kind}");
            assert!(executes_lock(kind) && resolves(kind), "{kind}");
        }
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        let share = crate::adapters::native_lock_sql::lock_statement(crate::adapters::native_lock_sql::CRM_LOCK_ASSIGNMENT_SHARE).unwrap();
        assert!(is_lock_sql(share.sql) && returns_rows(share.sql));
        let table = crate::adapters::native_lock_sql::lock_statement(crate::adapters::native_lock_sql::CRM_LOCK_PURCHASE_SOURCES).unwrap();
        assert!(is_lock_sql(table.sql) && !returns_rows(table.sql));
        let read = crate::adapters::native_read_sql::read_statement("crm_rd_collab_notification_lead").unwrap();
        assert!(!is_lock_sql(read.sql) && returns_rows(read.sql));
        let guard = crate::adapters::native_guard_sql::guard_statement(crate::adapters::native_guard_sql::CRM_GUARD_WORKFLOW_CONTEXT).unwrap();
        assert!(!returns_rows(guard.condition));
        let write = crate::adapters::native_read_sql::write_statement(crate::adapters::native_read_sql::CRM_WRITE_COMMAND_ASSERTION_CLEAR).unwrap();
        assert!(!returns_rows(write.sql) && !is_lock_sql(write.sql));
    }
}
