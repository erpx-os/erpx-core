pub use crate::adapters::native_command_postgres::{MAX_TEXT, bind_values};
use crate::adapters::record_registry_http::{
    RecordPlanExecutePort, RecordPlanExecuteRequest, RecordsRegistryHttpFuture,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Column, Connection, PgConnection, Row, TypeInfo};

pub const MAX_ROWS: usize = 500;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "RECORDS_PLAN_EXECUTE_INVALID",
        "Use one executable planned Records statement.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_PLAN_EXECUTE_UNAVAILABLE",
        "The Records plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Records plan lock requires the caller's transaction.",
    )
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

fn dollar_max(sql: &str) -> usize {
    let mut max = 0_usize;
    let mut chars = sql.chars().peekable();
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
            '$' => {
                let digits: String = chars.by_ref().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(value) = digits.parse::<usize>() {
                    max = max.max(value);
                }
            }
            _ => {}
        }
    }
    max
}

pub fn placeholder_count(sql: &str) -> usize {
    let questions = convert(sql).1;
    if questions > 0 {
        questions
    } else {
        dollar_max(sql)
    }
}

pub fn pg_sql(sql: &str, binds: usize) -> Result<String, BusinessError> {
    let (converted, questions) = convert(sql);
    if questions > 0 {
        if questions != binds {
            return Err(invalid());
        }
        return Ok(converted);
    }
    if dollar_max(sql) != binds {
        return Err(invalid());
    }
    Ok(converted)
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || head.get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
}

pub fn is_guard_condition(sql: &str) -> bool {
    let head = sql.trim_start();
    head.starts_with('(')
        || head
            .get(..6)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("exists"))
}

pub fn is_write_sql(sql: &str) -> bool {
    let head = sql.trim_start();
    ["insert", "update", "delete"].iter().any(|verb| {
        head.get(..verb.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(verb))
    })
}

pub fn is_lock_sql(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("FOR UPDATE")
        || upper.contains("FOR SHARE")
        || upper.contains("LOCK TABLE")
        || upper.contains("PG_ADVISORY_XACT_LOCK")
}

fn head_is(sql: &str, verb: &str) -> bool {
    sql.trim_start()
        .get(..verb.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(verb))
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

async fn fetch_rows(
    connection: &mut PgConnection,
    sql: String,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let arguments = bind_values(values).map_err(|_| invalid())?;
    let rows = sqlx::query_with(AssertSqlSafe(sql), arguments)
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
}

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let converted = pg_sql(sql, values.len())?;
    if is_guard_condition(sql) && !returns_rows(sql) {
        let effective = format!("SELECT ({converted}) AS allowed");
        return fetch_rows(connection, effective, values).await;
    }
    if returns_rows(sql) {
        return fetch_rows(connection, converted, values).await;
    }
    if is_write_sql(sql) || is_lock_sql(sql) {
        if sql.to_ascii_uppercase().contains("RETURNING") {
            return fetch_rows(connection, converted, values).await;
        }
        let arguments = bind_values(values).map_err(|_| invalid())?;
        let result = sqlx::query_with(AssertSqlSafe(converted), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        return Ok(serde_json::json!({"affected": result.rows_affected()}));
    }
    Err(invalid())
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

fn resolved(
    kind: &str,
    sql: &str,
    binds: Vec<Value>,
    guard: bool,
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
        guard,
        lock,
        write,
    })
}

pub fn is_fragment_kind(kind: &str) -> bool {
    crate::adapters::native_records_read_sql::is_fragment_read(kind)
        || crate::adapters::talent_record_scope::talent_source_scope_fragment_kind(kind).is_some()
        || crate::adapters::manufacturing_record_scope::manufacturing_source_scope_fragment_kind(
            kind,
        )
        .is_some()
        || crate::adapters::field_service_record_scope::field_service_source_scope_fragment_kind(
            kind,
        )
        .is_some()
}

pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if let Some(sql) = crate::adapters::caller_unit_plans::records_caller_unit_plan(kind) {
        let lock = head_is(sql, "lock");
        return resolved(kind, sql, values.to_vec(), false, lock, !lock);
    }
    if let Some(guard) =
        crate::adapters::native_records_guard_sql::guard_statement(kind)
    {
        return resolved(kind, guard.condition, values.to_vec(), true, false, false);
    }
    if let Some(statement) = crate::adapters::native_command_sql::statement(kind) {
        return resolved(kind, statement.sql, values.to_vec(), false, false, true);
    }
    if is_fragment_kind(kind) {
        return Err(invalid());
    }
    let statement =
        crate::adapters::native_records_read_sql::read_statement(kind).ok_or_else(invalid)?;
    resolved(kind, statement.sql, values.to_vec(), false, false, false)
}

pub fn executes_read(kind: &str) -> bool {
    !is_fragment_kind(kind)
        && crate::adapters::native_records_read_sql::read_statement(kind).is_some()
}

pub fn executes_guard(kind: &str) -> bool {
    crate::adapters::native_records_guard_sql::guard_statement(kind).is_some()
}

pub fn executes_write(kind: &str) -> bool {
    crate::adapters::native_command_sql::statement(kind).is_some()
}

pub fn executes_lock(kind: &str) -> bool {
    crate::adapters::caller_unit_plans::records_caller_unit_plan(kind)
        .is_some_and(|sql| head_is(sql, "lock"))
}

pub fn executes_caller_unit(kind: &str) -> bool {
    crate::adapters::caller_unit_plans::records_caller_unit_plan(kind).is_some()
}

pub fn executes_plan(kind: &str) -> bool {
    executes_read(kind)
        || executes_guard(kind)
        || executes_write(kind)
        || executes_caller_unit(kind)
}

pub async fn execute_plan(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(kind, values)?;
    execute_plan_statement(connection, &resolved.sql, &resolved.binds).await
}

pub async fn execute_caller_unit_plan(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let sql = crate::adapters::caller_unit_plans::records_caller_unit_plan(kind)
        .ok_or_else(invalid)?;
    if placeholder_count(sql) != values.len() {
        return Err(invalid());
    }
    if !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    execute_plan_statement(connection, sql, values).await
}

pub struct PgRecordPlanExecutor {
    pool: DatabasePool,
}

impl PgRecordPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn resolves(kind: &str) -> bool {
        executes_plan(kind)
    }
}

impl RecordPlanExecutePort for PgRecordPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: RecordPlanExecuteRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, Value> {
        Box::pin(async move {
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let mut transaction = connection
                .begin()
                .await
                .map_err(|_| unavailable())?;
            let value = execute_plan_statement(
                &mut transaction,
                request.sql,
                request.values,
            )
            .await?;
            transaction.commit().await.map_err(|_| unavailable())?;
            Ok(value)
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::caller_unit_plans::{
        PLAN_ATTACHMENT_VERSION_STEP, PLAN_COMMERCE_OWNER_SOURCE_LOCK,
        PLAN_LEGAL_APPROVAL_SOURCE_LOCK, PLAN_LEGAL_REQUEST_SOURCE_LOCK,
    };
    use crate::adapters::native_records_read_sql::{
        RD_EMPLOYEE_REQUEST_ROW, RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY,
        RD_WORKSPACE_RECORD_COMPANY,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use serde_json::json;
    use sqlx::Connection;

    fn dummies(count: usize) -> Vec<Value> {
        (0..count).map(|index| json!(index)).collect()
    }

    #[test]
    fn pg_sql_renumbers_positional_binds_in_order() {
        assert_eq!(
            pg_sql("SELECT * FROM t WHERE a=? AND b=?", 2).unwrap(),
            "SELECT * FROM t WHERE a=$1 AND b=$2"
        );
        assert_eq!(pg_sql("SELECT 1", 0).unwrap(), "SELECT 1");
        assert!(pg_sql("SELECT * FROM t WHERE a=?", 2).is_err());
        assert!(pg_sql("SELECT * FROM t WHERE a=? AND b=?", 1).is_err());
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals_only() {
        assert_eq!(pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)", 3).unwrap(), "SELECT '?' , $1::text, \"a?b\", ($2,$3)");
        assert_eq!(pg_sql("SELECT 'it''s ?', ?", 1).unwrap(), "SELECT 'it''s ?', $1");
        assert_eq!(placeholder_count("SELECT ? , ?"), 2);
        assert_eq!(placeholder_count("LOCK TABLE t"), 0);
    }

    #[test]
    fn pg_sql_accepts_dollar_dialect_write_statements() {
        let statement = crate::adapters::native_command_sql::statement("records_stmt_17").unwrap();
        assert_eq!(placeholder_count(statement.sql), statement.bind_count);
        assert_eq!(
            pg_sql(statement.sql, statement.bind_count).unwrap(),
            statement.sql
        );
        assert!(pg_sql(statement.sql, statement.bind_count - 1).is_err());
    }

    #[test]
    fn statement_classification_accepts_only_row_returning_heads() {
        assert!(returns_rows("SELECT * FROM workspace_records"));
        assert!(returns_rows("  select id FROM employee_requests"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM employee_requests)"));
        assert!(!returns_rows("(NOT (x) OR EXISTS(SELECT 1))"));
        assert!(!returns_rows("UPDATE workspace_records SET title=?"));
    }

    #[test]
    fn classification_separates_guards_writes_and_locks() {
        let guard = crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION;
        let condition = crate::adapters::native_records_guard_sql::guard_statement(guard)
            .unwrap()
            .condition;
        assert!(is_guard_condition(condition) && !returns_rows(condition));
        let write = crate::adapters::native_command_sql::statement("records_stmt_5").unwrap();
        assert!(is_write_sql(write.sql) && write.sql.contains("RETURNING"));
        let step = crate::adapters::caller_unit_plans::records_caller_unit_plan(
            PLAN_ATTACHMENT_VERSION_STEP,
        )
        .unwrap();
        assert!(is_write_sql(step) && !is_lock_sql(step));
        let lock =
            crate::adapters::caller_unit_plans::records_caller_unit_plan(
                PLAN_COMMERCE_OWNER_SOURCE_LOCK,
            )
            .unwrap();
        assert!(is_lock_sql(lock) && !returns_rows(lock));
        assert!(is_lock_sql("SELECT id FROM t WHERE id=? FOR UPDATE"));
        assert!(!is_guard_condition("SELECT * FROM employee_requests"));
    }

    #[test]
    fn resolve_covers_reads_guards_writes_and_caller_unit_plans() {
        let read = resolve_plan(RD_EMPLOYEE_REQUEST_ROW, &dummies(2)).unwrap();
        assert!(!read.guard && !read.lock && !read.write);
        assert_eq!(read.sql, "SELECT * FROM employee_requests WHERE id=? AND company_id=?");
        let guard = resolve_plan(
            crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION,
            &dummies(5),
        )
        .unwrap();
        assert!(guard.guard && !guard.lock && !guard.write);
        let write = resolve_plan("records_stmt_17", &dummies(4)).unwrap();
        assert!(write.write && !write.guard && !write.lock);
        assert!(write.sql.starts_with("UPDATE employee_requests SET purchase_order_id="));
        let step = resolve_plan(PLAN_ATTACHMENT_VERSION_STEP, &dummies(3)).unwrap();
        assert!(step.write && !step.lock);
        assert_eq!(step.sql, "UPDATE employee_requests SET version=version+1,updated_at=? WHERE id=? AND version=?");
        assert!(executes_caller_unit(PLAN_ATTACHMENT_VERSION_STEP));
        assert!(executes_plan(PLAN_ATTACHMENT_VERSION_STEP));
        assert!(PgRecordPlanExecutor::resolves(PLAN_ATTACHMENT_VERSION_STEP));
        for kind in [
            PLAN_COMMERCE_OWNER_SOURCE_LOCK,
            PLAN_LEGAL_REQUEST_SOURCE_LOCK,
            PLAN_LEGAL_APPROVAL_SOURCE_LOCK,
        ] {
            let lock = resolve_plan(kind, &[]).unwrap();
            assert!(lock.lock && !lock.write && lock.sql.starts_with("LOCK TABLE "), "{kind}");
            assert!(executes_lock(kind) && executes_plan(kind));
        }
    }

    #[test]
    fn resolve_rejects_fragments_forged_kinds_and_wrong_arity() {
        for kind in [
            RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY,
            crate::adapters::talent_record_scope::FRAG_TALENT_SOURCE_RECORDS,
            crate::adapters::manufacturing_record_scope::FRAG_MANUFACTURING_SOURCE_RECORDS,
            crate::adapters::field_service_record_scope::FRAG_FIELD_SERVICE_SOURCE_RECORDS,
        ] {
            assert_eq!(
                resolve_plan(kind, &[]).unwrap_err().code,
                "RECORDS_PLAN_EXECUTE_INVALID",
                "{kind}"
            );
            assert!(is_fragment_kind(kind), "{kind}");
            assert!(!executes_plan(kind), "{kind}");
            assert!(!PgRecordPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in ["", "bogus", "SELECT * FROM employee_requests", "records_rd_unknown"] {
            assert_eq!(
                resolve_plan(kind, &dummies(2)).unwrap_err().code,
                "RECORDS_PLAN_EXECUTE_INVALID",
                "{kind}"
            );
            assert!(!executes_plan(kind), "{kind}");
        }
        assert!(resolve_plan(RD_EMPLOYEE_REQUEST_ROW, &dummies(1)).is_err());
        assert!(resolve_plan(RD_EMPLOYEE_REQUEST_ROW, &dummies(3)).is_err());
        assert!(resolve_plan("records_stmt_17", &dummies(3)).is_err());
        assert!(resolve_plan(PLAN_ATTACHMENT_VERSION_STEP, &dummies(2)).is_err());
    }

    #[test]
    fn every_registered_kind_resolves_with_exact_arity() {
        assert!(
            crate::adapters::native_records_read_sql::read_statement(
                crate::adapters::native_records_read_sql::RD_LEGAL_REQUEST_SOURCE_IMAGE
            )
            .is_none()
        );
        assert!(!executes_plan(
            crate::adapters::native_records_read_sql::RD_LEGAL_REQUEST_SOURCE_IMAGE
        ));
        let reads: &[(&str, usize)] = &[
            (RD_EMPLOYEE_REQUEST_ROW, 2),
            (crate::adapters::native_records_read_sql::RD_EMPLOYEE_REQUEST_EVENTS, 2),
            (crate::adapters::native_records_read_sql::RD_EMPLOYEE_REQUEST_CHILDREN, 2),
            (crate::adapters::native_records_read_sql::RD_WORKFLOW_DOCUMENT_REQUEST, 2),
            (crate::adapters::native_records_read_sql::RD_WORKFLOW_DOCUMENT_RECORD, 2),
            (crate::adapters::native_records_read_sql::RD_WORKFLOW_DOCUMENT_PAGE_REQUEST, 2),
            (crate::adapters::native_records_read_sql::RD_WORKFLOW_DOCUMENT_PAGE_RECORD, 2),
            (crate::adapters::native_records_read_sql::RD_FLOW_ROUTING_WORKFLOW_REQUESTS, 1),
            (crate::adapters::native_records_read_sql::RD_FLOW_ROUTING_DEFINITIONS_REQUEST, 2),
            (crate::adapters::native_records_read_sql::RD_SOURCE_POLICY_ASSIGNMENT_GRANT, 6),
            (RD_WORKSPACE_RECORD_COMPANY, 3),
            (crate::adapters::native_records_read_sql::RD_WORKSPACE_RECORD_BRANCH, 4),
            (crate::adapters::native_records_read_sql::RD_WORKSPACE_RECORD_DEPARTMENT, 4),
            (crate::adapters::native_records_read_sql::RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST, 2),
            (crate::adapters::field_service_record_scope::RD_FIELD_WORKSPACE_RECORD_PROBE, 1),
        ];
        for (kind, binds) in reads {
            let statement =
                crate::adapters::native_records_read_sql::read_statement(kind).expect(kind);
            assert_eq!(statement.bind_count, *binds, "{kind}");
            assert_eq!(placeholder_count(statement.sql), *binds, "{kind}");
            let plan = resolve_plan(kind, &dummies(*binds)).unwrap_or_else(|_| panic!("{kind}"));
            assert_eq!(plan.sql, statement.sql, "{kind}");
            assert!(!plan.guard && !plan.lock && !plan.write, "{kind}");
            assert!(executes_read(kind) && executes_plan(kind), "{kind}");
        }
        for kind in [
            crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION,
            crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_OWNER_VERSION,
            crate::adapters::native_records_guard_sql::GUARD_SOURCE_POLICY_PMS_RECORD,
        ] {
            let guard = crate::adapters::native_records_guard_sql::guard_statement(kind)
                .expect(kind);
            assert_eq!(placeholder_count(guard.condition), guard.bind_count, "{kind}");
            let plan = resolve_plan(kind, &dummies(guard.bind_count))
                .unwrap_or_else(|_| panic!("{kind}"));
            assert!(plan.guard && plan.sql == guard.condition, "{kind}");
            assert!(executes_guard(kind) && executes_plan(kind), "{kind}");
        }
        for index in 1..=21 {
            let kind = format!("records_stmt_{index}");
            let statement = crate::adapters::native_command_sql::statement(&kind).expect(&kind);
            assert_eq!(placeholder_count(statement.sql), statement.bind_count, "{kind}");
            let plan = resolve_plan(&kind, &dummies(statement.bind_count))
                .unwrap_or_else(|_| panic!("{kind}"));
            assert!(plan.write && plan.sql == statement.sql, "{kind}");
            assert!(executes_write(&kind) && executes_plan(&kind), "{kind}");
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('other-company','company','other-company','Other','other-company',NULL),\
             ('branch-1','branch','one','Branch One','company','branch-1'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1');\
             INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,description,impact,state,version,evidence_version,items_json,approval_json,currency,needed_date,blocked_reason,requester_user_id,created_by,created_at,updated_at) VALUES \
             ('req-1','company','branch-1','dept-1','purchase','purchasing','Cables','Need cables','urgent','in_progress',2,1,'[]','{}','THB','2026-11-10',NULL,'requester-1','creator-1',10,111);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn planned_reads_guards_writes_and_caller_steps_execute_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            let read = execute_plan(
                &mut connection,
                RD_EMPLOYEE_REQUEST_ROW,
                &[json!("req-1"), json!("company")],
            )
            .await
            .unwrap();
            assert_eq!(read["rows"].as_array().unwrap().len(), 1);
            assert_eq!(read["rows"][0]["id"], "req-1");
            assert_eq!(read["rows"][0]["company_id"], "company");

            let foreign = execute_plan(
                &mut connection,
                RD_EMPLOYEE_REQUEST_ROW,
                &[json!("req-1"), json!("other-company")],
            )
            .await
            .unwrap();
            assert_eq!(foreign["rows"].as_array().unwrap().len(), 0);

            let guard_kind =
                crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION;
            let allowed = execute_plan(
                &mut connection,
                guard_kind,
                &[
                    json!("req-1"),
                    json!("company"),
                    json!(2),
                    json!("in_progress"),
                    json!(1),
                ],
            )
            .await
            .unwrap();
            assert_eq!(allowed["rows"][0]["allowed"], true);
            let denied = execute_plan(
                &mut connection,
                guard_kind,
                &[
                    json!("req-1"),
                    json!("other-company"),
                    json!(2),
                    json!("in_progress"),
                    json!(1),
                ],
            )
            .await
            .unwrap();
            assert_eq!(denied["rows"][0]["allowed"], false);

            let steps_outside = execute_caller_unit_plan(
                &mut *connection,
                PLAN_ATTACHMENT_VERSION_STEP,
                &[json!(500), json!("req-1"), json!(2)],
            )
            .await
            .unwrap_err();
            assert_eq!(steps_outside.code, "RECORDS_PLAN_EXECUTE_TRANSACTION_REQUIRED");
            let lock_outside = execute_plan(&mut connection, PLAN_COMMERCE_OWNER_SOURCE_LOCK, &[])
                .await
                .unwrap_err();
            assert_eq!(lock_outside.code, "RECORDS_PLAN_EXECUTE_TRANSACTION_REQUIRED");

            let mut transaction = connection.begin().await.unwrap();
            let locked = execute_caller_unit_plan(
                &mut transaction,
                PLAN_COMMERCE_OWNER_SOURCE_LOCK,
                &[],
            )
            .await
            .unwrap();
            assert_eq!(locked["affected"], 0);
            let stepped = execute_caller_unit_plan(
                &mut transaction,
                PLAN_ATTACHMENT_VERSION_STEP,
                &[json!(500), json!("req-1"), json!(2)],
            )
            .await
            .unwrap();
            assert_eq!(stepped["affected"], 1);
            let stale = execute_caller_unit_plan(
                &mut transaction,
                PLAN_ATTACHMENT_VERSION_STEP,
                &[json!(501), json!("req-1"), json!(2)],
            )
            .await
            .unwrap();
            assert_eq!(stale["affected"], 0);
            transaction.rollback().await.unwrap();

            let after_rollback = execute_plan(
                &mut connection,
                RD_EMPLOYEE_REQUEST_ROW,
                &[json!("req-1"), json!("company")],
            )
            .await
            .unwrap();
            assert_eq!(after_rollback["rows"][0]["version"], 2);

            let linked = execute_plan(
                &mut connection,
                "records_stmt_17",
                &[
                    json!("po-1"),
                    json!(900),
                    json!("req-1"),
                    json!("company"),
                ],
            )
            .await
            .unwrap();
            assert_eq!(linked["affected"], 1);
            let foreign_link = execute_plan(
                &mut connection,
                "records_stmt_17",
                &[
                    json!("po-2"),
                    json!(901),
                    json!("req-1"),
                    json!("other-company"),
                ],
            )
            .await
            .unwrap();
            assert_eq!(foreign_link["affected"], 0);

            let executor = PgRecordPlanExecutor::new(pool.clone());
            let headers = erpx_platform_runtime_server::public::http_support::HeaderMap::new();
            let executed = executor
                .execute_plan(crate::adapters::record_registry_http::RecordPlanExecuteRequest {
                    host: "holding.test",
                    holding_slug: "acme",
                    headers: &headers,
                    kind: guard_kind,
                    sql: crate::adapters::native_records_guard_sql::guard_statement(
                        guard_kind,
                    )
                    .unwrap()
                    .condition,
                    values: &[
                        json!("req-1"),
                        json!("company"),
                        json!(3),
                        json!("in_progress"),
                        json!(1),
                    ],
                    actor: None,
                })
                .await
                .unwrap();
            assert_eq!(executed["rows"][0]["allowed"], true);
        })
        .await;
    }
}
