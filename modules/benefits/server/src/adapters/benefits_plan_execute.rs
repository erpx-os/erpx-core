use crate::adapters::command_http::{
    BenefitsPlanExecuteFuture, BenefitsPlanExecutePort, BenefitsPlanExecuteRequest,
};
use crate::adapters::native_benefit_lock_sql::lock_statement;
use crate::adapters::native_owner_read_sql::{
    is_eng, plan_eng_statement, read_statement, write_statement,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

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
    if lock_statement(kind).is_some() || write_statement(kind).is_some() {
        return Err(invalid());
    }
    if is_eng(kind) {
        let (sql, binds) = plan_eng_statement(kind, values.to_vec()).ok_or_else(invalid)?;
        if !returns_rows(&sql) {
            return Err(invalid());
        }
        return Ok((sql, binds));
    }
    let statement = read_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count || !returns_rows(statement.sql) {
        return Err(invalid());
    }
    Ok((statement.sql.to_owned(), values.to_vec()))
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
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            execute_plan_statement(&mut connection, request.kind, request.values).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_benefit_lock_sql::LK_PACKAGE_OBLIGATIONS_SHARE;
    use crate::adapters::native_owner_read_sql::{
        GUARD_ATTACHMENT_PLAN_VERSION, RD_ATTACHMENT_BENEFIT_DEPENDENTS,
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
    fn resolve_rejects_locks_writes_guards_and_fragments() {
        assert!(resolve(LK_PACKAGE_OBLIGATIONS_SHARE, &[]).is_err());
        assert!(
            resolve(
                WRITE_ATTACHMENT_VERSION_STEP_PLAN,
                &[json!(1), json!("target-1"), json!(7)],
            )
            .is_err()
        );
        assert!(
            resolve(
                GUARD_ATTACHMENT_PLAN_VERSION,
                &[json!("target-1"), json!("company-1"), json!(7)],
            )
            .is_err()
        );
        let fragment: Vec<Value> = (0..24).map(|_| json!("x")).collect();
        assert!(resolve(RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR, &fragment).is_err());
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
}
