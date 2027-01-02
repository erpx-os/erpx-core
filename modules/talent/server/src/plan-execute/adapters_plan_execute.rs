use crate::native_talent_read_sql::adapters_native_talent_read_sql::{
    guard_condition, read_statement, witness_guard_condition,
};
use crate::native_talent_read_sql::adapters_native_talent_write_sql::write_statement;
use crate::requisition::adapters_requisition_http::{
    TalentPlanExecuteFuture, TalentPlanExecutePort, TalentPlanExecuteRequest,
};
use crate::native_talent_evidence::domain_native_talent_exec::EVIDENCE_ACTOR_AUTHORITY_SQL;
use crate::requisition::domain_requisition::request_invalid;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 16 * 1024;

pub fn invalid() -> BusinessError {
    request_invalid()
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_COMMAND_PLAN_UNAVAILABLE",
        "The Talent command plan execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_COMMAND_PLAN_TRANSACTION_REQUIRED",
        "The Talent command plan lock requires the caller's transaction.",
    )
}

pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TALENT_COMMAND_PLAN_FORBIDDEN",
        "The Talent command plan actor is not authorized for this Company scope.",
    )
}

const PLAN_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const PLAN_ACTOR: HeaderName = HeaderName::from_static("x-erpx-context-actor");
const PLAN_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const PLAN_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const PLAN_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const PLAN_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentPlanActor {
    pub company_id: String,
    pub actor_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

fn plan_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn plan_actor_text(value: &str) -> Result<(), BusinessError> {
    if value.is_empty() || value.chars().count() > 200 || value.contains('\u{0000}') {
        return Err(invalid());
    }
    Ok(())
}

impl TalentPlanActor {
    pub fn from_headers(headers: &HeaderMap) -> Result<Self, BusinessError> {
        let company_id = plan_header(headers, PLAN_COMPANY)?.ok_or_else(invalid)?;
        let actor_id = plan_header(headers, PLAN_ACTOR)?.ok_or_else(invalid)?;
        let assignment_id = plan_header(headers, PLAN_ASSIGNMENT)?.ok_or_else(invalid)?;
        let role = plan_header(headers, PLAN_ROLE)?.ok_or_else(invalid)?;
        let branch_id = plan_header(headers, PLAN_BRANCH)?;
        let department_id = plan_header(headers, PLAN_DEPARTMENT)?;
        plan_actor_text(company_id)?;
        plan_actor_text(actor_id)?;
        plan_actor_text(assignment_id)?;
        plan_actor_text(role)?;
        if let Some(value) = branch_id {
            plan_actor_text(value)?;
        }
        if let Some(value) = department_id {
            plan_actor_text(value)?;
        }
        Ok(Self {
            company_id: company_id.to_owned(),
            actor_id: actor_id.to_owned(),
            assignment_id: assignment_id.to_owned(),
            role: role.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
        })
    }
}

pub async fn require_plan_authority(
    connection: &mut PgConnection,
    actor: &TalentPlanActor,
) -> Result<(), BusinessError> {
    let allowed = sqlx::query_scalar::<_, bool>(EVIDENCE_ACTOR_AUTHORITY_SQL)
        .bind(actor.assignment_id.as_str())
        .bind(actor.actor_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.clone())
        .bind(actor.department_id.clone())
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if allowed { Ok(()) } else { Err(forbidden()) }
}

fn check_row_company(result: &Value, actor: &TalentPlanActor) -> Result<(), BusinessError> {
    if let Some(rows) = result.get("rows").and_then(Value::as_array) {
        for row in rows {
            if let Some(company) = row.get("company_id").and_then(Value::as_str)
                && company != actor.company_id
            {
                return Err(forbidden());
            }
        }
    }
    Ok(())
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
                if text.chars().count() > MAX_TEXT || text.contains('\u{0000}') {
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
    let (sql, binds) = if write {
        let statement = write_statement(kind).ok_or_else(invalid)?;
        (statement.sql.to_owned(), statement.bind_count)
    } else if guard {
        match guard_condition(kind) {
            Some(resolved) => (resolved.condition.to_owned(), resolved.bind_count),
            None => witness_guard_condition(kind).ok_or_else(invalid)?,
        }
    } else {
        let statement = read_statement(kind).ok_or_else(invalid)?;
        (statement.sql.to_owned(), statement.bind_count)
    };
    if values.len() != binds {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql,
        binds: values.to_vec(),
        guard,
        write,
    })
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
    actor: &TalentPlanActor,
    kind: &str,
    values: &[Value],
    guard: bool,
    write: bool,
) -> Result<Value, BusinessError> {
    if write {
        return Err(invalid());
    }
    let resolved = resolve_plan(kind, values, guard, write)?;
    require_plan_authority(connection, actor).await?;
    let result =
        execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await?;
    check_row_company(&result, actor)?;
    Ok(result)
}

pub struct PgTalentPlanExecutor {
    pool: DatabasePool,
}

impl PgTalentPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(
        &self,
        actor: &TalentPlanActor,
        kind: &str,
        values: &[Value],
        guard: bool,
        write: bool,
    ) -> Result<Value, BusinessError> {
        let resolved = resolve_plan(kind, values, guard, write)?;
        if write {
            return Err(invalid());
        }
        self.execute_resolved(actor, resolved.sql, resolved.binds, resolved.guard)
            .await
    }

    pub async fn execute_statement(
        &self,
        actor: &TalentPlanActor,
        sql: &str,
        values: &[Value],
        guard: bool,
    ) -> Result<Value, BusinessError> {
        if !guard && !returns_rows(sql) {
            return Err(invalid());
        }
        self.execute_resolved(actor, sql.to_owned(), values.to_vec(), guard)
            .await
    }

    async fn execute_resolved(
        &self,
        actor: &TalentPlanActor,
        sql: String,
        values: Vec<Value>,
        guard: bool,
    ) -> Result<Value, BusinessError> {
        let actor = actor.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let sql = sql.clone();
            let values = values.clone();
            let actor = actor.clone();
            Box::pin(async move {
                require_plan_authority(connection, &actor)
                    .await
                    .map_err(PgTransactionError::Business)?;
                let result = execute_plan_statement(connection, &sql, &values, guard).await?;
                check_row_company(&result, &actor).map_err(PgTransactionError::Business)?;
                Ok(result)
            })
        })
        .await
        .map_err(persistence)
    }
}

impl TalentPlanExecutePort for PgTalentPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: TalentPlanExecuteRequest<'a>,
    ) -> TalentPlanExecuteFuture<'a> {
        Box::pin(async move {
            let actor = TalentPlanActor::from_headers(request.headers)?;
            self.execute(
                &actor,
                request.kind,
                request.values,
                request.guard,
                request.write,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bind_values_accept_scalars_and_count_text_in_scalars() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("\u{0e01}".repeat(MAX_TEXT)),
                json!("\u{1f600}".repeat(MAX_TEXT)),
            ])
            .is_ok()
        );
        assert!(bind_values(&[json!("\u{0e01}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
        assert!(bind_values(&[json!("a\u{0000}b")]).is_err());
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
    fn resolve_covers_read_guard_witness_and_write_branches() {
        let read = resolve_plan("talent_rd_offers", &[json!("app-1")], false, false).unwrap();
        assert_eq!(
            read.sql,
            "SELECT * FROM talent_offers WHERE application_id=?"
        );
        assert!(!read.guard && !read.write);
        let guard = resolve_plan(
            "talent_gd_hire_not_consumed",
            &[json!("handoff-1")],
            true,
            false,
        )
        .unwrap();
        assert!(guard.sql.starts_with("NOT EXISTS"));
        assert!(guard.guard && !guard.write);
        let witness = resolve_plan(
            "talent_gd_candidate_source_image",
            &[json!("c"), json!("co"), json!("w")],
            true,
            false,
        )
        .unwrap();
        assert!(witness.sql.starts_with("(SELECT "));
        assert!(witness.sql.ends_with(")=?"));
        assert_eq!(witness.binds.len(), 3);
        assert!(witness.guard && !witness.write);
        let write = resolve_plan(
            "talent_write_attachment_version_candidate",
            &[json!(1), json!("cand-1"), json!(1)],
            false,
            true,
        )
        .unwrap();
        assert!(write.sql.starts_with("UPDATE talent_candidates"));
        assert!(write.write && !write.guard);
    }

    #[test]
    fn resolve_rejects_forged_kinds_wrong_arity_and_mixed_branches() {
        for (kind, values, guard, write) in [
            ("talent_rd_offers_missing", vec![json!("a")], false, false),
            ("SELECT * FROM talent_offers", vec![], false, false),
            (
                "talent_write_attachment_version_candidate",
                vec![json!(1)],
                false,
                true,
            ),
            (
                "talent_rd_sensitive_offer",
                vec![json!("o"), json!("c")],
                false,
                true,
            ),
            ("talent_gd_hire_not_consumed", vec![json!("h")], true, true),
            (
                "talent_rd_offers",
                vec![json!("a"), json!("b")],
                false,
                false,
            ),
            ("talent_gd_hire_source", vec![json!("h")], true, false),
            ("", vec![], false, false),
        ] {
            assert!(
                resolve_plan(kind, &values, guard, write).is_err(),
                "{kind} guard={guard} write={write}"
            );
        }
    }

    #[test]
    fn every_registered_branch_resolves_with_exact_arity() {
        for kind in [
            "talent_rd_application_events",
            "talent_rd_proposals",
            "talent_rd_offers",
            "talent_rd_privacy_history",
            "talent_rd_workspace_requisitions",
            "talent_rd_workspace_candidates",
        ] {
            let statement = read_statement(kind).expect("registered read");
            let values = vec![Value::Null; statement.bind_count];
            let resolved = resolve_plan(kind, &values, false, false).expect("read resolves");
            assert_eq!(resolved.sql, statement.sql, "{kind}");
            assert_eq!(pg_sql(&resolved.sql).matches('?').count(), 0, "{kind}");
            assert_eq!(
                pg_sql(&resolved.sql).matches('$').count(),
                statement.bind_count,
                "{kind}"
            );
        }
        for kind in [
            "talent_gd_sensitive_candidate_version",
            "talent_gd_sensitive_offer_version",
            "talent_gd_hire_source",
            "talent_gd_hire_not_consumed",
            "talent_gd_file_authority",
        ] {
            let guard = guard_condition(kind).expect("registered guard");
            let values = vec![Value::Null; guard.bind_count];
            let resolved = resolve_plan(kind, &values, true, false).expect("guard resolves");
            assert_eq!(resolved.sql, guard.condition, "{kind}");
        }
        for kind in [
            "talent_write_attachment_version_candidate",
            "talent_write_attachment_version_offer",
            "talent_write_hire_consumption_receipt",
        ] {
            let statement = write_statement(kind).expect("registered write");
            let values = vec![Value::Null; statement.bind_count];
            let resolved = resolve_plan(kind, &values, false, true).expect("write resolves");
            assert_eq!(resolved.sql, statement.sql, "{kind}");
        }
    }

    #[tokio::test]
    async fn pg_plan_executor_port_re_resolves_kind_before_any_sql() {
        let config = erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
            "postgres://erpx:erpx@127.0.0.1:1/erpx",
        )
        .unwrap();
        let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            Default::default(),
        )
        .unwrap();
        let executor = PgTalentPlanExecutor::new(pool);
        for (kind, values, guard, write) in [
            (
                "SELECT * FROM talent_offers",
                vec![json!("app-1")],
                false,
                false,
            ),
            (
                "talent_rd_offers_missing",
                vec![json!("app-1")],
                false,
                false,
            ),
            ("talent_rd_offers", vec![], false, false),
            (
                "talent_write_attachment_version_offer",
                vec![json!(1), json!("offer-1"), json!(1)],
                true,
                true,
            ),
        ] {
            let error = executor
                .execute_plan(TalentPlanExecuteRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    headers: &erpx_platform_runtime_server::public::http_support::HeaderMap::new(),
                    kind,
                    values: &values,
                    sql: "SELECT forged",
                    guard,
                    write,
                })
                .await
                .expect_err("forged plan must fail closed before execution");
            assert_eq!(error.code, "TALENT_REQUISITION_INVALID", "{kind}");
        }
    }

    #[test]
    fn plan_actor_requires_every_context_header() {
        assert!(TalentPlanActor::from_headers(&HeaderMap::new()).is_err());
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-actor", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-role", "role-1"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(value),
            );
        }
        let actor = TalentPlanActor::from_headers(&headers).unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(actor.actor_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.role, "role-1");
        assert!(actor.branch_id.is_none());
    }

    #[tokio::test]
    async fn pg_plan_executor_refuses_write_kinds_before_any_sql() {
        let config = erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
            "postgres://erpx:erpx@127.0.0.1:1/erpx",
        )
        .unwrap();
        let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            Default::default(),
        )
        .unwrap();
        let executor = PgTalentPlanExecutor::new(pool);
        let actor = TalentPlanActor {
            company_id: "company-1".into(),
            actor_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            role: "role-1".into(),
            branch_id: None,
            department_id: None,
        };
        let error = executor
            .execute(
                &actor,
                "talent_write_attachment_version_offer",
                &[json!(1), json!("offer-1"), json!(1)],
                false,
                true,
            )
            .await
            .expect_err("write kinds must be refused on the read-plan path");
        assert_eq!(error.code, "TALENT_REQUISITION_INVALID");
        let error = executor
            .execute_statement(
                &actor,
                "UPDATE talent_offers SET status='open'",
                &[json!("offer-1")],
                false,
            )
            .await
            .expect_err("write statements must be refused");
        assert_eq!(error.code, "TALENT_REQUISITION_INVALID");
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        let lock = read_statement("talent_rd_owner_source_locks").expect("lock read");
        assert!(is_lock_sql(lock.sql));
        assert!(!returns_rows(lock.sql));
        let read = read_statement("talent_rd_offers").expect("read");
        assert!(!is_lock_sql(read.sql));
        assert!(returns_rows(read.sql));
        let write = write_statement("talent_write_attachment_version_offer").expect("write");
        assert!(!is_lock_sql(write.sql));
        assert!(!returns_rows(write.sql));
        let receipt = write_statement("talent_write_hire_consumption_receipt").expect("write");
        assert!(!returns_rows(receipt.sql));
    }

    #[test]
    fn every_registered_kind_resolves_with_exact_arity() {
        use crate::native_talent_read_sql::adapters_native_talent_read_sql::{
            all_guards, all_read_statements, all_witness_guards,
        };
        let statements = all_read_statements();
        assert_eq!(statements.len(), 91);
        for statement in statements {
            let values = vec![Value::Null; statement.bind_count];
            let resolved = resolve_plan(statement.kind, &values, false, false)
                .unwrap_or_else(|_| panic!("{} must resolve", statement.kind));
            assert_eq!(resolved.sql, statement.sql, "{}", statement.kind);
            assert_eq!(
                statement.sql.matches('?').count(),
                statement.bind_count,
                "{}",
                statement.kind
            );
            assert_eq!(
                pg_sql(&resolved.sql).matches('$').count(),
                statement.bind_count,
                "{}",
                statement.kind
            );
            if statement.bind_count > 0 {
                assert!(
                    resolve_plan(statement.kind, &values[..values.len() - 1], false, false)
                        .is_err(),
                    "{} must reject short binds",
                    statement.kind
                );
            }
        }
        let guards = all_guards();
        assert_eq!(guards.len(), 5);
        for guard in guards {
            let values = vec![Value::Null; guard.bind_count];
            let resolved = resolve_plan(guard.kind, &values, true, false)
                .unwrap_or_else(|_| panic!("{} must resolve", guard.kind));
            assert_eq!(resolved.sql, guard.condition, "{}", guard.kind);
            assert_eq!(
                pg_sql(&resolved.sql).matches('$').count(),
                guard.bind_count,
                "{}",
                guard.kind
            );
            assert!(
                resolve_plan(guard.kind, &values, true, true).is_err(),
                "{} must reject the write branch",
                guard.kind
            );
        }
        let witnesses = all_witness_guards();
        assert_eq!(witnesses.len(), 12);
        for (guard_kind, read_kind) in witnesses {
            let statement = read_statement(read_kind).expect("witness image read");
            let values = vec![Value::Null; statement.bind_count + 1];
            let resolved = resolve_plan(guard_kind, &values, true, false)
                .unwrap_or_else(|_| panic!("{guard_kind} must resolve"));
            assert_eq!(
                resolved.sql,
                format!("({})=?", statement.sql),
                "{guard_kind}"
            );
            assert_eq!(
                resolved.binds.len(),
                statement.bind_count + 1,
                "{guard_kind}"
            );
            assert!(
                resolve_plan(guard_kind, &values[..values.len() - 1], true, false).is_err(),
                "{guard_kind} must reject short binds"
            );
            assert!(
                resolve_plan(read_kind, &values, true, false).is_err(),
                "{read_kind} must not resolve as a guard"
            );
        }
        for kind in [
            "talent_write_attachment_version_candidate",
            "talent_write_attachment_version_offer",
            "talent_write_hire_consumption_receipt",
        ] {
            let statement = write_statement(kind).expect("registered write");
            let values = vec![Value::Null; statement.bind_count];
            let resolved = resolve_plan(kind, &values, false, true)
                .unwrap_or_else(|_| panic!("{kind} must resolve"));
            assert_eq!(resolved.sql, statement.sql, "{kind}");
            assert!(
                resolve_plan(kind, &values, false, false).is_err(),
                "{kind} must reject the read branch"
            );
            assert!(
                resolve_plan(kind, &values, true, true).is_err(),
                "{kind} must reject the guard branch"
            );
        }
    }
}
