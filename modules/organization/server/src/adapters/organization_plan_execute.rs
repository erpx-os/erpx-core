use crate::adapters::organization_owner_write::{
    eng_guard_module, lock_supported, owner_statement, statement_supported, supported,
    ATTACHMENT_OWNER_VERSION_STEP, ATTACHMENT_VERSION_TABLES, COMMAND_RECEIPT,
};
use crate::adapters::organization_owner_write_http::{
    OrganizationPlanExecuteFuture, OrganizationPlanExecutePort, OrganizationPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 256 * 1024;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "ORGANIZATION_PLAN_EXECUTE_INVALID",
        "Use one executable planned Organization statement.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_PLAN_EXECUTE_UNAVAILABLE",
        "The Organization plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Organization plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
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

pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE")
        || sql.contains("FOR SHARE")
        || sql.contains("LOCK TABLE")
        || sql.contains("pg_advisory_xact_lock")
        || sql.contains("pg_try_advisory_xact_lock")
}

fn convert(sql: &str) -> (String, usize) {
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
    (out, bind)
}

pub fn pg_sql(sql: &str) -> String {
    convert(sql).0
}

pub fn placeholder_count(sql: &str) -> usize {
    convert(sql).1
}

fn bounded_text(text: &str) -> Result<String, BusinessError> {
    if text.chars().count() > MAX_TEXT {
        return Err(invalid());
    }
    Ok(text.to_owned())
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
            Value::String(text) => arguments
                .add(bounded_text(text)?)
                .map_err(|_| invalid())?,
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        texts.push(bounded_text(item.as_str().unwrap_or_default())?);
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if let Some(ints) =
                    items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>()
                {
                    arguments.add(ints).map_err(|_| invalid())?;
                } else {
                    arguments
                        .add(bounded_text(&value.to_string())?)
                        .map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => arguments
                .add(bounded_text(&value.to_string())?)
                .map_err(|_| invalid())?,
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

fn classify(sql: &str) -> (bool, bool) {
    let head = sql.trim_start();
    if returns_rows(sql) {
        (false, false)
    } else if head.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("insert"))
        || head.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("update"))
        || head.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("delete"))
    {
        (false, true)
    } else {
        (true, false)
    }
}

pub fn resolves(kind: &str) -> bool {
    kind != COMMAND_RECEIPT && statement_supported(kind)
}

pub fn executes_lock(kind: &str) -> bool {
    lock_supported(kind)
}

pub fn executes_read(kind: &str) -> bool {
    resolves(kind)
        && !lock_supported(kind)
        && supported(kind)
        && crate::adapters::organization_owner_write::sql_for(kind, &[])
            .is_some_and(|sql| !classify(&sql).0 && !classify(&sql).1)
}

pub fn executes_guard(kind: &str) -> bool {
    resolves(kind)
        && !lock_supported(kind)
        && crate::adapters::organization_owner_write::sql_for(kind, &[])
            .is_some_and(|sql| classify(&sql).0)
}

pub fn executes_write(kind: &str) -> bool {
    resolves(kind)
        && !lock_supported(kind)
        && crate::adapters::organization_owner_write::sql_for(kind, &[])
            .is_some_and(|sql| classify(&sql).1)
}

pub fn executes_plan(kind: &str) -> bool {
    executes_read(kind) || executes_guard(kind) || executes_write(kind)
}

pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if kind == COMMAND_RECEIPT || !statement_supported(kind) {
        return Err(invalid());
    }
    let (sql, bound) = owner_statement(kind, values).map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => invalid(),
    })?;
    if placeholder_count(&sql) != bound.len() {
        return Err(invalid());
    }
    let lock = lock_supported(kind);
    let (guard, write) = if lock {
        (false, false)
    } else {
        classify(&sql)
    };
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql,
        binds: bound,
        guard,
        lock,
        write,
    })
}

pub fn resolve(kind: &str, values: &[Value]) -> Result<(String, Vec<Value>), BusinessError> {
    let plan = resolve_plan(kind, values)?;
    Ok((plan.sql, plan.binds))
}

pub fn resolve_bound_plan(
    kind: &str,
    sql: &str,
    values: &[Value],
) -> Result<ResolvedPlan, BusinessError> {
    if !resolves(kind) || values.len() > 64 || placeholder_count(sql) != values.len() {
        return Err(invalid());
    }
    let stripping = kind == ATTACHMENT_OWNER_VERSION_STEP || eng_guard_module(kind).is_some();
    if stripping {
        if kind == ATTACHMENT_OWNER_VERSION_STEP {
            let table = sql.split_whitespace().nth(1).unwrap_or_default();
            if !ATTACHMENT_VERSION_TABLES.contains(&table) {
                return Err(invalid());
            }
        }
    } else {
        let (expected, _) = owner_statement(kind, values).map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => invalid(),
        })?;
        if expected != sql {
            return Err(invalid());
        }
    }
    let lock = lock_supported(kind);
    let (guard, write) = if lock {
        (false, false)
    } else {
        classify(sql)
    };
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql: sql.to_owned(),
        binds: values.to_vec(),
        guard,
        lock,
        write,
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

pub fn row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_resolved_plan(
    connection: &mut PgConnection,
    plan: &ResolvedPlan,
) -> Result<Value, BusinessError> {
    if (plan.lock || is_lock_sql(&plan.sql)) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if placeholder_count(&plan.sql) != plan.binds.len() {
        return Err(invalid());
    }
    let arguments = bind_values(&plan.binds)?;
    let converted = pg_sql(&plan.sql);
    let effective = if plan.guard {
        format!("SELECT ({converted}) AS allowed")
    } else {
        converted
    };
    if plan.guard || returns_rows(&plan.sql) {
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

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let plan = resolve_plan(kind, values)?;
    execute_resolved_plan(connection, &plan).await
}

pub struct PgOrganizationPlanExecutor {
    pool: DatabasePool,
}

impl PgOrganizationPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn resolves(kind: &str) -> bool {
        resolves(kind)
    }
}

impl OrganizationPlanExecutePort for PgOrganizationPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: OrganizationPlanExecuteRequest<'a>,
    ) -> OrganizationPlanExecuteFuture<'a> {
        Box::pin(async move {
            let plan = match request.sql {
                Some(sql) => resolve_bound_plan(request.kind, sql, request.values)?,
                None => resolve_plan(request.kind, request.values)?,
            };
            let unit = PgUnitOfWork::new(self.pool.clone());
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let plan = plan.clone();
                Box::pin(async move {
                    execute_resolved_plan(connection, &plan)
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
    use crate::adapters::organization_owner_write::{
        ATTACHMENT_OWNER_VERSION_STEP, COMMAND_RECEIPT, KINDS, NODE_ARCHIVE, ORG_GUARD_BRANCH_ACTIVE,
        ORG_LOCK_DRAFT_DRAIN_ADVISORY, ORG_LOCK_LEGACY_AUTHORITY, ORG_LOCK_PMS_BRANCH_ACTIVE,
        ORG_READ_SYSTEM_BRANCH_COMPANY, ORG_READ_SYSTEM_COMMERCIAL_COMPANIES,
        ROSTER_READ_NOTIFY_MANAGERS,
    };
    use serde_json::json;

    fn dummies(count: usize) -> Vec<Value> {
        (0..count).map(|index| json!(index)).collect()
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(placeholder_count("SELECT ? , ?"), 2);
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
    fn bind_values_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1f600}".repeat(MAX_TEXT)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{00e9}".repeat(MAX_TEXT + 1)])]).is_err());
        assert!(bind_values(&[
            json!(vec!["a", "b"]),
            json!(vec![1, 2]),
            json!(true),
            Value::Null,
            json!({"k": "v"}),
            json!(["a", 1]),
        ])
        .is_ok());
        assert!(bind_values(&[json!({"k": "\u{00e9}".repeat(MAX_TEXT)})]).is_err());
    }

    #[test]
    fn resolve_covers_reads_guards_writes_and_locks() {
        let (sql, bound) = resolve(ORG_READ_SYSTEM_COMMERCIAL_COMPANIES, &[]).unwrap();
        assert!(returns_rows(&sql));
        assert!(bound.is_empty());
        let (sql, bound) = resolve(ORG_READ_SYSTEM_BRANCH_COMPANY, &[json!("branch-1")]).unwrap();
        assert!(sql.contains('?'));
        assert_eq!(bound, vec![json!("branch-1")]);
        assert!(resolve(ORG_READ_SYSTEM_BRANCH_COMPANY, &[]).is_err());
        assert!(resolve(ORG_READ_SYSTEM_BRANCH_COMPANY, &[json!("a"), json!("b")]).is_err());
        assert!(resolve("org_read_missing_kind", &[]).is_err());
        let read = resolve_plan(ORG_READ_SYSTEM_BRANCH_COMPANY, &[json!("branch-1")]).unwrap();
        assert!(!read.guard && !read.lock && !read.write);
        let guard =
            resolve_plan(ORG_GUARD_BRANCH_ACTIVE, &[json!("company"), json!("branch")]).unwrap();
        assert!(guard.guard && !guard.lock && !guard.write);
        assert_eq!(guard.binds.len(), 2);
        let write = resolve_plan(NODE_ARCHIVE, &dummies(2)).unwrap();
        assert!(write.write && !write.guard && !write.lock);
        assert_eq!(write.binds.len(), 2);
        let table_lock = resolve_plan(ORG_LOCK_LEGACY_AUTHORITY, &[]).unwrap();
        assert!(table_lock.lock && table_lock.sql.starts_with("LOCK TABLE "));
        let row_lock =
            resolve_plan(ORG_LOCK_PMS_BRANCH_ACTIVE, &[json!("branch"), json!("company")]).unwrap();
        assert!(row_lock.lock && row_lock.sql.contains("FOR SHARE"));
        let advisory = resolve_plan(ORG_LOCK_DRAFT_DRAIN_ADVISORY, &[]).unwrap();
        assert!(advisory.lock && advisory.sql.contains("pg_try_advisory_xact_lock"));
        let roster = resolve_plan(ROSTER_READ_NOTIFY_MANAGERS, &dummies(8)).unwrap();
        assert!(!roster.guard && !roster.write && !roster.lock);
        assert_eq!(roster.binds.len(), 8);
    }

    #[test]
    fn resolve_rejects_receipt_forged_kinds_and_wrong_arity() {
        assert!(resolve_plan(COMMAND_RECEIPT, &dummies(5)).is_err());
        assert!(!resolves(COMMAND_RECEIPT));
        assert!(!PgOrganizationPlanExecutor::resolves(COMMAND_RECEIPT));
        for kind in ["", "bogus", "SELECT * FROM organization_nodes"] {
            assert!(resolve_plan(kind, &dummies(2)).is_err());
            assert!(!resolves(kind));
        }
        assert!(resolve_plan(ORG_LOCK_PMS_BRANCH_ACTIVE, &dummies(1)).is_err());
        assert!(resolve_plan(ORG_LOCK_PMS_BRANCH_ACTIVE, &dummies(3)).is_err());
        assert!(resolve_plan(ORG_GUARD_BRANCH_ACTIVE, &dummies(1)).is_err());
        assert!(resolves(ORG_LOCK_LEGACY_AUTHORITY));
        assert!(PgOrganizationPlanExecutor::resolves(ORG_GUARD_BRANCH_ACTIVE));
        assert!(executes_lock(ORG_LOCK_LEGACY_AUTHORITY));
        assert!(executes_guard(ORG_GUARD_BRANCH_ACTIVE));
    }

    #[test]
    fn every_registered_kind_resolves_with_exact_arity() {
        for kind in KINDS {
            if *kind == COMMAND_RECEIPT {
                assert!(!resolves(kind), "{kind}");
                continue;
            }
            if *kind == ATTACHMENT_OWNER_VERSION_STEP
                || *kind == crate::adapters::organization_owner_write::FRONT_ACTIVE_COMPANIES
                || *kind == crate::adapters::organization_owner_write::WORKSPACE_CHOICE_NODES
                || *kind == crate::adapters::organization_owner_write::ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_BUILT
                || *kind == crate::adapters::organization_owner_write::ORG_GUARD_EXECUTIVE_WORKSPACE_ROLLOUT_ENG
                || *kind == crate::adapters::organization_owner_write::ORG_GUARD_CONVERSATION_ROLLOUT_BUILT
                || *kind == crate::adapters::organization_owner_write::ORG_GUARD_CONVERSATION_ROLLOUT_ENG
            {
                assert!(resolves(kind), "{kind}");
                continue;
            }
            let sql = crate::adapters::organization_owner_write::sql_for(kind, &[])
                .unwrap_or_else(|| panic!("{kind}"));
            let binds = placeholder_count(&sql);
            let plan = resolve_plan(kind, &dummies(binds))
                .unwrap_or_else(|_| panic!("{kind} binds {binds}"));
            assert_eq!(plan.binds.len(), binds, "{kind}");
            assert!(resolves(kind), "{kind}");
        }
        for lock in [
            ORG_LOCK_LEGACY_AUTHORITY,
            ORG_LOCK_PMS_BRANCH_ACTIVE,
            ORG_LOCK_DRAFT_DRAIN_ADVISORY,
        ] {
            let statement = crate::adapters::organization_owner_write::lock_statement(lock)
                .expect(lock);
            let plan = resolve_plan(lock, &dummies(statement.bind_count)).unwrap();
            assert!(plan.lock && plan.sql == statement.sql, "{lock}");
        }
        let attachment = resolve_plan(
            ATTACHMENT_OWNER_VERSION_STEP,
            &[
                json!("organization_node_changes"),
                json!(1),
                json!("change-1"),
                json!(1),
            ],
        )
        .unwrap();
        assert!(attachment.write && attachment.binds.len() == 3);
        assert!(attachment
            .sql
            .starts_with("UPDATE organization_node_changes SET version=version+1"));
    }

    #[test]
    fn bound_plan_accepts_backend_sql_and_rejects_forged_sql() {
        let write = resolve_plan(NODE_ARCHIVE, &dummies(2)).unwrap();
        let bound = resolve_bound_plan(NODE_ARCHIVE, &write.sql, &dummies(2)).unwrap();
        assert!(bound.write && bound.sql == write.sql);
        assert!(resolve_bound_plan(NODE_ARCHIVE, "UPDATE organization_nodes SET status='x' WHERE id=? AND company_id=?", &dummies(2)).is_err());
        assert!(resolve_bound_plan(NODE_ARCHIVE, &write.sql, &dummies(1)).is_err());
        let attachment_sql =
            "UPDATE organization_node_changes SET version=version+1,updated_at=? WHERE id=? AND version=?";
        let attachment = resolve_bound_plan(ATTACHMENT_OWNER_VERSION_STEP, attachment_sql, &dummies(3)).unwrap();
        assert!(attachment.write && attachment.binds.len() == 3);
        assert!(resolve_bound_plan(
            ATTACHMENT_OWNER_VERSION_STEP,
            "UPDATE organization_nodes SET version=version+1,updated_at=? WHERE id=? AND version=?",
            &dummies(3),
        )
        .is_err());
        assert!(resolve_bound_plan(COMMAND_RECEIPT, "SELECT 1", &[]).is_err());
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        let share = resolve_plan(ORG_LOCK_PMS_BRANCH_ACTIVE, &dummies(2)).unwrap();
        assert!(is_lock_sql(&share.sql) && returns_rows(&share.sql));
        let table = resolve_plan(ORG_LOCK_LEGACY_AUTHORITY, &[]).unwrap();
        assert!(is_lock_sql(&table.sql) && !returns_rows(&table.sql));
        let read = resolve_plan(ORG_READ_SYSTEM_BRANCH_COMPANY, &[json!("b")]).unwrap();
        assert!(!is_lock_sql(&read.sql) && returns_rows(&read.sql));
        let guard = resolve_plan(ORG_GUARD_BRANCH_ACTIVE, &dummies(2)).unwrap();
        assert!(!returns_rows(&guard.sql) && !is_lock_sql(&guard.sql));
        let write = resolve_plan(NODE_ARCHIVE, &dummies(2)).unwrap();
        assert!(!returns_rows(&write.sql) && !is_lock_sql(&write.sql));
        assert_eq!(transaction_required().code, "ORGANIZATION_PLAN_EXECUTE_TRANSACTION_REQUIRED");
    }
}
