use crate::adapters::learning_http::{
    LearningPlanExecuteFuture, LearningPlanExecutePort, LearningPlanExecuteRequest,
};
use crate::adapters::native_plan_sql::plan_kind_compiled;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Row, TypeInfo};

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

pub fn resolve(kind: &str, values: &[Value]) -> Result<(String, Vec<Value>), BusinessError> {
    if kind.starts_with("learning_lock_")
        || kind.starts_with("learning_guard_")
        || kind.starts_with("learning_wr_")
    {
        return Err(invalid());
    }
    let (sql, bound) = plan_kind_compiled(kind, values).ok_or_else(invalid)?;
    if !returns_rows(&sql) {
        return Err(invalid());
    }
    Ok((sql, bound))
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
    fn resolve_rejects_locks_writes_and_guards() {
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
