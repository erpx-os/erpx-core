use crate::adapters::command_http::{
    BenefitsPlanExecuteFuture, BenefitsPlanExecutePort, BenefitsPlanExecuteRequest,
};
use crate::adapters::native_benefit_lock_sql::lock_statement;
use crate::adapters::native_owner_read_sql::{
    is_eng, plan_eng_statement, read_statement, write_statement,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::encode::{Encode, IsNull};
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgArguments, PgConnection, PgTypeInfo};
use sqlx::{Arguments, Column, Connection, Postgres, Row, Type, TypeInfo};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 1_048_576;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "BENEFITS_PLAN_EXECUTE_INVALID",
        "Use one executable planned Benefits read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BENEFITS_PLAN_EXECUTE_UNAVAILABLE",
        "The Benefits plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BENEFITS_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Benefits plan lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn is_lock_sql(sql: &str) -> bool {
    sql.trim_start()
        .get(..10)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("LOCK TABLE"))
}

pub fn is_guard_sql(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("EXISTS("))
        || head
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("(SELECT"))
}

fn is_fragment_kind(kind: &str) -> bool {
    kind.contains("scope_fragment")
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPlan {
    pub kind: String,
    pub sql: String,
    pub binds: Vec<Value>,
    pub lock: bool,
    pub write: bool,
    pub guard: bool,
}

fn resolved(
    kind: &str,
    sql: &str,
    binds: Vec<Value>,
    lock: bool,
    write: bool,
    guard: bool,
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
        guard,
    })
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || head
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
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

struct Null;

impl Encode<'_, Postgres> for Null {
    fn encode_by_ref(&self, _buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        Ok(IsNull::Yes)
    }

    fn size_hint(&self) -> usize {
        0
    }
}

impl Type<Postgres> for Null {
    fn type_info() -> PgTypeInfo {
        PgTypeInfo::with_oid(sqlx::postgres::types::Oid(0))
    }

    fn compatible(_ty: &PgTypeInfo) -> bool {
        true
    }
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments.add(Null).map_err(|_| invalid())?,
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

pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if is_fragment_kind(kind) {
        return Err(invalid());
    }
    if let Some(statement) = lock_statement(kind) {
        if values.len() != statement.bind_count {
            return Err(invalid());
        }
        return resolved(kind, statement.sql, values.to_vec(), true, false, false);
    }
    if let Some(statement) = write_statement(kind) {
        if values.len() != statement.bind_count {
            return Err(invalid());
        }
        return resolved(kind, statement.sql, values.to_vec(), false, true, false);
    }
    if is_eng(kind) {
        let (sql, binds) = plan_eng_statement(kind, values.to_vec()).ok_or_else(invalid)?;
        if returns_rows(&sql) {
            return resolved(kind, &sql, binds, false, false, false);
        }
        if is_guard_sql(&sql) {
            return resolved(kind, &sql, binds, false, false, true);
        }
        return Err(invalid());
    }
    let statement = read_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    if returns_rows(statement.sql) {
        return resolved(kind, statement.sql, values.to_vec(), false, false, false);
    }
    if is_guard_sql(statement.sql) {
        return resolved(kind, statement.sql, values.to_vec(), false, false, true);
    }
    Err(invalid())
}

pub fn command_plan_executes(kind: &str, values: &[Value]) -> bool {
    match resolve_plan(kind, values) {
        Ok(plan) => !plan.lock && !plan.write,
        Err(_) => false,
    }
}

pub fn resolve(kind: &str, values: &[Value]) -> Result<(String, Vec<Value>), BusinessError> {
    let plan = resolve_plan(kind, values)?;
    if plan.lock || plan.write {
        return Err(invalid());
    }
    let sql = if plan.guard {
        format!("SELECT ({}) AS allowed", plan.sql)
    } else {
        plan.sql
    };
    Ok((sql, plan.binds))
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = cell(row, column)?;
        object.insert(name, value);
    }
    Ok(Value::Object(object))
}

async fn execute_resolved(
    connection: &mut PgConnection,
    plan: &ResolvedPlan,
) -> Result<Value, BusinessError> {
    if plan.lock && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if placeholder_count(&plan.sql) != plan.binds.len() {
        return Err(invalid());
    }
    let arguments = bind_values(&plan.binds)?;
    let converted = pg_sql(&plan.sql);
    if plan.guard {
        let effective = format!("SELECT ({converted}) AS allowed");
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
        return Ok(Value::Array(rows));
    }
    if plan.write || plan.lock {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(converted), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        return Ok(serde_json::json!({"affected": result.rows_affected()}));
    }
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(converted), arguments)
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

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let plan = resolve_plan(kind, values)?;
    execute_resolved(connection, &plan).await
}

pub struct PgBenefitsPlanExecutor {
    pool: DatabasePool,
}

impl PgBenefitsPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl BenefitsPlanExecutePort for PgBenefitsPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: BenefitsPlanExecuteRequest<'a>,
    ) -> BenefitsPlanExecuteFuture<'a> {
        Box::pin(async move {
            let plan = resolve_plan(request.kind, request.values)?;
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let plan = plan.clone();
                    Box::pin(async move {
                        execute_resolved(&mut *connection, &plan)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(persistence)
        })
    }
}

pub struct PlanDispatch {
    targets: BTreeMap<(String, String), Arc<dyn BenefitsPlanExecutePort>>,
}

impl PlanDispatch {
    pub fn new(
        targets: Vec<((String, String), Arc<dyn BenefitsPlanExecutePort>)>,
    ) -> Self {
        Self {
            targets: targets.into_iter().collect(),
        }
    }

    pub fn pools(targets: Vec<((String, String), DatabasePool)>) -> Self {
        Self::new(
            targets
                .into_iter()
                .map(|(target, pool)| (target, Arc::new(PgBenefitsPlanExecutor::new(pool)) as Arc<dyn BenefitsPlanExecutePort>))
                .collect(),
        )
    }
}

impl BenefitsPlanExecutePort for PlanDispatch {
    fn execute_plan<'a>(
        &'a self,
        request: BenefitsPlanExecuteRequest<'a>,
    ) -> BenefitsPlanExecuteFuture<'a> {
        match self
            .targets
            .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
        {
            Some(executor) => executor.execute_plan(request),
            None => Box::pin(async { Err(unavailable()) }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_benefit_lock_sql::LK_PACKAGE_OBLIGATIONS_SHARE;
    use crate::adapters::native_owner_read_sql::{
        GUARD_ATTACHMENT_PLAN_VERSION, GUARD_PAYROLL_INPUT_COUNT, RD_ATTACHMENT_BENEFIT_DEPENDENTS,
        RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN, RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR,
        RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, WRITE_ATTACHMENT_VERSION_STEP_PLAN,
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
    fn returns_rows_only_for_row_returning_heads() {
        assert!(returns_rows("SELECT id FROM benefit_plans"));
        assert!(returns_rows("  select id FROM benefit_plans"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM benefit_plans)"));
        assert!(!returns_rows("(NOT EXISTS(SELECT 1 FROM benefit_plans))"));
        assert!(!returns_rows("UPDATE benefit_plans SET version=version+1"));
        assert!(!returns_rows("LOCK TABLE benefit_plans IN SHARE MODE"));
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
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
    }

    #[test]
    fn resolve_executes_only_registered_row_reads_with_exact_arity() {
        let (sql, bound) =
            resolve(RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN, &[json!("company-1")]).unwrap();
        assert!(returns_rows(&sql));
        assert_eq!(bound, vec![json!("company-1")]);
        assert!(resolve(RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN, &[]).is_err());
        assert!(
            resolve(
                RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
                &[json!("a"), json!("b")]
            )
            .is_err()
        );
        assert!(resolve("benefits_rd_missing_kind", &[]).is_err());
        let (sql, bound) = resolve(
            RD_ATTACHMENT_BENEFIT_DEPENDENTS,
            &[json!("user-1"), json!("target-1"), json!("company-1")],
        )
        .unwrap();
        assert!(sql.starts_with("SELECT d.company_id,"));
        assert_eq!(bound.len(), 3);
    }

    #[test]
    fn resolve_plan_covers_locks_writes_guards_and_rows_with_exact_arity() {
        let lock_error = resolve_plan(LK_PACKAGE_OBLIGATIONS_SHARE, &[json!(1)]).unwrap_err();
        assert_eq!(lock_error.code, "BENEFITS_PLAN_EXECUTE_INVALID");
        let lock = resolve_plan(LK_PACKAGE_OBLIGATIONS_SHARE, &[]).unwrap();
        assert!(lock.lock && !lock.write && !lock.guard);
        assert!(lock.sql.starts_with("LOCK TABLE "));
        assert_eq!(placeholder_count(&lock.sql), 0);
        let write = resolve_plan(
            WRITE_ATTACHMENT_VERSION_STEP_PLAN,
            &[json!(1), json!("target-1"), json!(7)],
        )
        .unwrap();
        assert!(write.write && !write.lock && !write.guard);
        assert!(write.sql.starts_with("UPDATE benefit_plans"));
        assert!(resolve_plan(WRITE_ATTACHMENT_VERSION_STEP_PLAN, &[json!(1)]).is_err());
        let guard = resolve_plan(
            GUARD_ATTACHMENT_PLAN_VERSION,
            &[json!("target-1"), json!("company-1"), json!(7)],
        )
        .unwrap();
        assert!(guard.guard && !guard.lock && !guard.write);
        assert!(guard.sql.starts_with("EXISTS(SELECT 1 FROM benefit_plans"));
        let count = resolve_plan(
            GUARD_PAYROLL_INPUT_COUNT,
            &[
                json!("eng-1"),
                json!("THB"),
                json!("2026-12-31"),
                json!("2026-01-01"),
                json!(1),
            ],
        )
        .unwrap();
        assert!(count.guard && !count.lock && !count.write);
        assert!(count.sql.starts_with("(SELECT COUNT(*)"));
        let read = resolve_plan(RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN, &[json!("company-1")]).unwrap();
        assert!(!read.guard && !read.lock && !read.write);
    }

    #[test]
    fn resolve_rejects_scope_fragments_and_wraps_guards_for_legacy_callers() {
        let fragment: Vec<Value> = (0..24).map(|_| json!("x")).collect();
        assert!(resolve_plan(RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR, &fragment).is_err());
        assert!(resolve(RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR, &fragment).is_err());
        let mut eng_fragment: Vec<Value> = (0..24).map(|_| json!("x")).collect();
        eng_fragment.push(json!("FALSE"));
        assert!(
            resolve_plan("benefits_rd_scope_fragment_eng_records_perm_rev_noauth_nohr", &eng_fragment)
                .is_err()
        );
        assert!(resolve(LK_PACKAGE_OBLIGATIONS_SHARE, &[]).is_err());
        assert!(
            resolve(
                WRITE_ATTACHMENT_VERSION_STEP_PLAN,
                &[json!(1), json!("target-1"), json!(7)],
            )
            .is_err()
        );
        let (sql, binds) = resolve(
            GUARD_ATTACHMENT_PLAN_VERSION,
            &[json!("target-1"), json!("company-1"), json!(7)],
        )
        .unwrap();
        assert!(sql.starts_with("SELECT (EXISTS(SELECT 1 FROM benefit_plans"));
        assert!(sql.ends_with(") AS allowed"));
        assert_eq!(binds.len(), 3);
    }

    #[test]
    fn lock_guard_and_placeholder_classification_separates_fragments() {
        assert!(is_lock_sql("LOCK TABLE benefit_plans IN SHARE MODE"));
        assert!(is_lock_sql("  lock table benefit_plans"));
        assert!(!is_lock_sql("SELECT id FROM benefit_plans"));
        assert!(is_guard_sql("EXISTS(SELECT 1 FROM benefit_plans)"));
        assert!(is_guard_sql("(SELECT COUNT(*) FROM benefit_payroll_inputs) = ?"));
        assert!(!is_guard_sql("(NOT EXISTS(SELECT 1 FROM benefit_plans))"));
        assert!(!is_guard_sql("(staff_notifications.record_type <> 'benefit_election')"));
        assert!(!is_guard_sql("(e.source_type <> 'benefit_election')"));
        assert!(!is_guard_sql("SELECT EXISTS(SELECT 1 FROM benefit_plans)"));
        assert_eq!(placeholder_count("SELECT '?' , ?::text, \"a?b\", (?,?)"), 3);
        assert_eq!(placeholder_count("SELECT 'it''s ?', ?"), 1);
        assert_eq!(
            transaction_required().code,
            "BENEFITS_PLAN_EXECUTE_TRANSACTION_REQUIRED"
        );
    }

    #[test]
    fn resolve_plans_eng_reads_with_full_payload() {
        let mut values: Vec<Value> = (0..26).map(|_| json!("x")).collect();
        values.push(json!("FALSE"));
        let (sql, binds) = resolve(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &values).unwrap();
        assert!(returns_rows(&sql));
        assert_eq!(binds.len(), 26);
        assert!(sql.contains("AND FALSE) allowed"));
        let mut bad = values.clone();
        bad[26] = json!("FALSE; DROP");
        assert!(resolve(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &bad).is_err());
        assert!(resolve(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &values[..26]).is_err());
    }

    #[test]
    fn command_plan_executes_only_registered_reads_and_guards() {
        assert!(command_plan_executes(
            RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
            &[json!("company-1")],
        ));
        assert!(!command_plan_executes(
            RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
            &[]
        ));
        assert!(command_plan_executes(
            GUARD_ATTACHMENT_PLAN_VERSION,
            &[json!("target-1"), json!("company-1"), json!(7)],
        ));
        assert!(command_plan_executes(
            GUARD_PAYROLL_INPUT_COUNT,
            &[
                json!("eng-1"),
                json!("THB"),
                json!("2026-12-31"),
                json!("2026-01-01"),
                json!(1),
            ],
        ));
        let mut eng_values: Vec<Value> = (0..26).map(|_| json!("x")).collect();
        eng_values.push(json!("FALSE"));
        assert!(command_plan_executes(
            RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR,
            &eng_values,
        ));
        assert!(!command_plan_executes(
            RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR,
            &eng_values[..26],
        ));
        assert!(!command_plan_executes(LK_PACKAGE_OBLIGATIONS_SHARE, &[]));
        assert!(!command_plan_executes(
            WRITE_ATTACHMENT_VERSION_STEP_PLAN,
            &[json!(1), json!("target-1"), json!(7)],
        ));
        let fragment: Vec<Value> = (0..24).map(|_| json!("x")).collect();
        assert!(!command_plan_executes(
            RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR,
            &fragment,
        ));
        assert!(!command_plan_executes("benefits_rd_missing_kind", &[]));
    }

    struct Probe {
        name: &'static str,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl BenefitsPlanExecutePort for Probe {
        fn execute_plan<'a>(
            &'a self,
            request: BenefitsPlanExecuteRequest<'a>,
        ) -> BenefitsPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{}|{}|{}", self.name, request.holding_slug, request.kind));
                Ok(json!([{"by": self.name}]))
            })
        }
    }

    #[tokio::test]
    async fn dispatch_hits_exact_target_and_fails_closed_elsewhere() {
        use erpx_platform_runtime_server::public::http_support::HeaderMap;
        let acme_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let globex_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let dispatch = PlanDispatch::new(vec![
            (
                ("acme.example.test".to_owned(), "acme".to_owned()),
                Arc::new(Probe {
                    name: "acme",
                    seen: acme_seen.clone(),
                }) as Arc<dyn BenefitsPlanExecutePort>,
            ),
            (
                ("globex.example.test".to_owned(), "globex".to_owned()),
                Arc::new(Probe {
                    name: "globex",
                    seen: globex_seen.clone(),
                }) as Arc<dyn BenefitsPlanExecutePort>,
            ),
        ]);
        let headers = HeaderMap::new();
        let values = [json!("company-1")];
        async fn run(
            dispatch: &PlanDispatch,
            headers: &HeaderMap,
            values: &[Value],
            host: &str,
            slug: &str,
        ) -> Result<Value, BusinessError> {
            dispatch
                .execute_plan(BenefitsPlanExecuteRequest {
                    host,
                    holding_slug: slug,
                    headers,
                    kind: RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
                    values,
                })
                .await
        }
        assert_eq!(
            run(&dispatch, &headers, &values, "acme.example.test", "acme")
                .await
                .unwrap(),
            json!([{"by": "acme"}])
        );
        assert_eq!(
            run(
                &dispatch,
                &headers,
                &values,
                "globex.example.test",
                "globex"
            )
            .await
            .unwrap(),
            json!([{"by": "globex"}])
        );
        assert_eq!(
            run(
                &dispatch,
                &headers,
                &values,
                "acme.example.test",
                "globex"
            )
            .await
            .unwrap_err()
            .code,
            unavailable().code
        );
        assert_eq!(
            run(
                &dispatch,
                &headers,
                &values,
                "unknown.example.test",
                "acme"
            )
            .await
            .unwrap_err()
            .code,
            unavailable().code
        );
        assert_eq!(
            acme_seen.lock().unwrap().as_slice(),
            [format!("acme|acme|{RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN}")]
        );
        assert_eq!(
            globex_seen.lock().unwrap().as_slice(),
            [format!("globex|globex|{RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN}")]
        );
    }
}
