use crate::adapters::learning_http::{
    LearningPlanExecuteFuture, LearningPlanExecutePort, LearningPlanExecuteRequest,
    LearningPlanScopeRequest,
};
use crate::adapters::native_plan_sql::{bind_count, plan_kind_compiled};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEARNING_PLAN_EXECUTE_INVALID",
        "Use one executable planned Learning read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEARNING_PLAN_EXECUTE_UNAVAILABLE",
        "The Learning plan execution is unavailable.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanExecKind {
    Read,
    Guard,
    Lock,
    Write,
}

pub fn classify(kind: &str) -> Option<PlanExecKind> {
    if kind.starts_with("learning_rd_") {
        Some(PlanExecKind::Read)
    } else if kind.starts_with("learning_guard_") {
        Some(PlanExecKind::Guard)
    } else if kind.starts_with("learning_lock_") {
        Some(PlanExecKind::Lock)
    } else if kind.starts_with("learning_wr_") {
        Some(PlanExecKind::Write)
    } else {
        None
    }
}

pub struct ExecPlan {
    pub kind: PlanExecKind,
    pub sql: String,
    pub values: Vec<Value>,
}

pub fn resolve_exec(kind: &str, values: &[Value]) -> Result<ExecPlan, BusinessError> {
    let exec_kind = classify(kind).ok_or_else(invalid)?;
    let (sql, bound) = plan_kind_compiled(kind, values).ok_or_else(invalid)?;
    let head = sql.trim_start();
    let sql = match exec_kind {
        PlanExecKind::Read => {
            if !returns_rows(&sql) {
                return Err(invalid());
            }
            sql
        }
        PlanExecKind::Guard => {
            if !head
                .get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("exists"))
            {
                return Err(invalid());
            }
            format!("SELECT ({sql}) AS allowed")
        }
        PlanExecKind::Lock => {
            if !head
                .get(..10)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("lock table"))
            {
                return Err(invalid());
            }
            sql
        }
        PlanExecKind::Write => {
            if !head
                .get(..6)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("update"))
            {
                return Err(invalid());
            }
            sql
        }
    };
    Ok(ExecPlan {
        kind: exec_kind,
        sql,
        values: bound,
    })
}

pub fn resolve(kind: &str, values: &[Value]) -> Result<(String, Vec<Value>), BusinessError> {
    let plan = resolve_exec(kind, values)?;
    if plan.kind != PlanExecKind::Read {
        return Err(invalid());
    }
    Ok((plan.sql, plan.values))
}

pub fn resolve_scope(
    surface: &str,
    sql: &str,
    values: &[Value],
) -> Result<(String, Vec<Value>), BusinessError> {
    if sql.chars().count() > 64_000
        || sql.contains(';')
        || !sql.starts_with("(NOT (")
        || bind_count(sql) != values.len()
        || !values.iter().all(|value| {
            value.is_null()
                || value
                    .as_str()
                    .is_some_and(|text| text.chars().count() <= 512)
        })
    {
        return Err(invalid());
    }
    let wrapped = match surface {
        "records" => format!("SELECT id FROM workspace_records WHERE {sql}"),
        "staff" => format!("SELECT record_id AS id FROM staff_notifications WHERE {sql}"),
        "inbox" => format!(
            "SELECT e.source_id AS id FROM (SELECT record_id AS source_id,record_type AS source_type,company_id FROM staff_notifications) e WHERE {sql}"
        ),
        _ => return Err(invalid()),
    };
    Ok((wrapped, values.to_vec()))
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

async fn fetch_rows(
    connection: &mut PgConnection,
    sql: &str,
    bound: &[Value],
) -> Result<Value, BusinessError> {
    let arguments = bind_values(bound)?;
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(pg_sql(sql)), arguments)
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
    let plan = resolve_exec(kind, values)?;
    match plan.kind {
        PlanExecKind::Read | PlanExecKind::Guard => {
            fetch_rows(connection, &plan.sql, &plan.values).await
        }
        PlanExecKind::Lock => {
            let arguments = bind_values(&plan.values)?;
            let mut transaction = connection.begin().await.map_err(|_| unavailable())?;
            sqlx::query_with(sqlx::AssertSqlSafe(pg_sql(&plan.sql)), arguments)
                .execute(&mut *transaction)
                .await
                .map_err(|_| unavailable())?;
            transaction.commit().await.map_err(|_| unavailable())?;
            Ok(serde_json::json!([{"locked": true}]))
        }
        PlanExecKind::Write => {
            let arguments = bind_values(&plan.values)?;
            let mut transaction = connection.begin().await.map_err(|_| unavailable())?;
            let result = sqlx::query_with(sqlx::AssertSqlSafe(pg_sql(&plan.sql)), arguments)
                .execute(&mut *transaction)
                .await
                .map_err(|_| unavailable())?;
            match result.rows_affected() {
                1 => {
                    transaction.commit().await.map_err(|_| unavailable())?;
                    Ok(serde_json::json!([{"affected": 1}]))
                }
                0 => {
                    let _ = transaction.rollback().await;
                    Err(not_found())
                }
                _ => {
                    let _ = transaction.rollback().await;
                    Err(unavailable())
                }
            }
        }
    }
}

pub async fn execute_scope_statement(
    connection: &mut PgConnection,
    surface: &str,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    let (wrapped, bound) = resolve_scope(surface, sql, values)?;
    fetch_rows(connection, &wrapped, &bound).await
}

pub struct PgLearningPlanExecutor {
    pool: DatabasePool,
}

impl PgLearningPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LearningPlanExecutePort for PgLearningPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: LearningPlanExecuteRequest<'a>,
    ) -> LearningPlanExecuteFuture<'a> {
        Box::pin(async move {
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            execute_plan_statement(&mut connection, request.kind, request.values).await
        })
    }

    fn execute_scope<'a>(
        &'a self,
        request: LearningPlanScopeRequest<'a>,
    ) -> LearningPlanExecuteFuture<'a> {
        Box::pin(async move {
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            execute_scope_statement(
                &mut connection,
                request.surface,
                request.sql,
                request.values,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_plan_sql::{
        LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
        LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES, LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS,
        LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED,
        LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION, statement,
    };
    use serde_json::json;

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(
            pg_sql("LOCK TABLE learning_courses"),
            "LOCK TABLE learning_courses"
        );
    }

    #[test]
    fn returns_rows_only_for_row_returning_heads() {
        assert!(returns_rows("SELECT id FROM learning_courses"));
        assert!(returns_rows("  select id FROM learning_courses"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM learning_courses)"));
        assert!(!returns_rows(
            "(NOT EXISTS(SELECT 1 FROM learning_courses))"
        ));
        assert!(!returns_rows(
            "UPDATE learning_courses SET version=version+1"
        ));
        assert!(!returns_rows("LOCK TABLE learning_courses IN SHARE MODE"));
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
                json!("course-1"),
            ])
            .is_ok()
        );
        assert_eq!(
            bind_values(&[json!([1, 2])]).unwrap_err().code,
            "LEARNING_PLAN_EXECUTE_INVALID"
        );
        assert_eq!(
            bind_values(&[json!({"a": 1})]).unwrap_err().code,
            "LEARNING_PLAN_EXECUTE_INVALID"
        );
    }

    #[test]
    fn resolve_executes_only_registered_row_reads_with_exact_arity() {
        let values = [json!("company-1"), json!("election-1")];
        let (sql, bound) = resolve(LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS, &values).unwrap();
        assert!(returns_rows(&sql));
        assert_eq!(
            sql,
            statement(LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS).unwrap()
        );
        assert_eq!(bound, values);
        assert_eq!(
            resolve(LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS, &values[..1])
                .unwrap_err()
                .code,
            "LEARNING_PLAN_EXECUTE_INVALID"
        );
        assert!(
            resolve(
                LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS,
                &[json!("a"), json!("b"), json!("c")]
            )
            .is_err()
        );
        assert!(resolve("learning_rd_missing_kind", &[]).is_err());
        assert!(
            resolve(
                "learning_rd_benefit_eligibility_witness",
                &[json!("company-1"), json!(-1)]
            )
            .is_err()
        );
    }

    #[test]
    fn resolve_stays_read_only_for_the_legacy_entry_point() {
        assert_eq!(
            resolve(LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES, &[])
                .unwrap_err()
                .code,
            "LEARNING_PLAN_EXECUTE_INVALID"
        );
        assert!(
            resolve(
                LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                &[json!("target-1"), json!("company-1"), json!(3)]
            )
            .is_err()
        );
        assert!(
            resolve(
                LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                &[json!("now"), json!("target-1"), json!(3)]
            )
            .is_err()
        );
    }

    #[test]
    fn resolve_exec_classifies_and_wraps_every_plan_kind() {
        let lock = resolve_exec(LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES, &[]).unwrap();
        assert_eq!(lock.kind, PlanExecKind::Lock);
        assert!(lock.sql.starts_with("LOCK TABLE learning_courses"), "{}", lock.sql);
        assert!(lock.values.is_empty());
        let guard = resolve_exec(
            LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
            &[json!("target-1"), json!("company-1"), json!(3)],
        )
        .unwrap();
        assert_eq!(guard.kind, PlanExecKind::Guard);
        assert_eq!(
            guard.sql,
            format!(
                "SELECT ({}) AS allowed",
                statement(LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION).unwrap()
            )
        );
        assert_eq!(guard.values.len(), 3);
        let write = resolve_exec(
            LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
            &[json!("now"), json!("target-1"), json!(3)],
        )
        .unwrap();
        assert_eq!(write.kind, PlanExecKind::Write);
        assert!(write.sql.starts_with("UPDATE learning_courses SET"), "{}", write.sql);
        assert_eq!(classify(LEARNING_RD_BENEFIT_ELIGIBILITY_WITNESS), Some(PlanExecKind::Read));
        assert_eq!(classify("learning_unknown_thing"), None);
        assert!(resolve_exec("learning_unknown_thing", &[]).is_err());
        assert!(
            resolve_exec(
                LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                &[json!("target-1"), json!("company-1")]
            )
            .is_err()
        );
        assert!(
            resolve_exec(
                LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                &[json!("now"), json!("target-1"), json!(-1)]
            )
            .is_err()
        );
        assert!(resolve_exec(LEARNING_LOCK_BENEFIT_ELIGIBILITY_SOURCES, &[json!("x")]).is_err());
    }

    #[test]
    fn resolve_exec_counts_text_binds_in_unicode_scalars() {
        let thai = "ก".repeat(1_000_000);
        assert!(
            resolve_exec(
                LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                &[json!(thai), json!("company-1"), json!(3)]
            )
            .is_ok()
        );
        let too_long = "😀".repeat(1_000_001);
        assert!(
            resolve_exec(
                LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                &[json!(too_long), json!("company-1"), json!(3)]
            )
            .is_err()
        );
    }

    #[test]
    fn resolve_scope_wraps_each_surface_and_fails_closed() {
        let fragment = "(NOT (EXISTS(SELECT 1 FROM t WHERE t.id=w.id)) OR EXISTS(SELECT 1 WHERE ?::text IS NULL)) AND (module_id<>'learning' OR TRUE)";
        let values = [Value::Null];
        let (records, bound) = resolve_scope("records", fragment, &values).unwrap();
        assert_eq!(records, format!("SELECT id FROM workspace_records WHERE {fragment}"));
        assert_eq!(bound, values);
        let (staff, _) = resolve_scope("staff", fragment, &values).unwrap();
        assert!(staff.starts_with("SELECT record_id AS id FROM staff_notifications WHERE "), "{staff}");
        let (inbox, _) = resolve_scope("inbox", fragment, &values).unwrap();
        assert!(inbox.starts_with("SELECT e.source_id AS id FROM (SELECT record_id AS source_id,record_type AS source_type,company_id FROM staff_notifications) e WHERE "), "{inbox}");
        assert!(resolve_scope("unknown", fragment, &values).is_err());
        assert!(resolve_scope("records", &format!("{fragment}; DROP TABLE workspace_records"), &values).is_err());
        assert!(resolve_scope("records", fragment, &[]).is_err());
        assert!(resolve_scope("records", "SELECT 1", &values).is_err());
        assert!(resolve_scope("records", fragment, &[json!(7)]).is_err());
        assert!(
            resolve_scope("records", fragment, &[json!("x".repeat(513))]).is_err()
        );
        let wide = format!("(NOT ({}) OR TRUE)", "x".repeat(64_001));
        assert!(resolve_scope("records", &wide, &values).is_err());
    }

    #[test]
    fn resolve_fails_closed_on_bad_scheduled_segment() {
        const SEGMENT_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT a.company_id::text company_id) engineering_subject)"#;
        let mut values: Vec<Value> = (0..12).map(|_| json!("x")).collect();
        values.push(json!(
            SEGMENT_DB.replace("run_id='0123456789ab'", "run_id='ZZZZZZZZZZZZ'")
        ));
        assert!(
            resolve(
                LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED,
                &values
            )
            .is_err()
        );
        assert!(
            resolve(
                LEARNING_RD_PEOPLE_EVALUATION_IMAGE_SCHEDULED_ENG_PERMITTED,
                &values[..12]
            )
            .is_err()
        );
    }
}
