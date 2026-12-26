use crate::domain::owner_read::{
    PROJECTION_PRINCIPAL_EVENTS_EVAL, PURCHASE_CAPABILITY_PREDICATE_EVAL, invalid, plan_dynamic,
    statement, unavailable,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 200;

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCIAL_OWNER_READ_TRANSACTION_REQUIRED",
        "The Commercial owner read lock requires the caller's transaction.",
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
}

pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if kind == PURCHASE_CAPABILITY_PREDICATE_EVAL {
        return Err(invalid());
    }
    if kind == PROJECTION_PRINCIPAL_EVENTS_EVAL {
        let (sql, binds) = plan_dynamic(kind, values).ok_or_else(invalid)?;
        return Ok(ResolvedPlan {
            kind: kind.to_owned(),
            sql,
            binds,
        });
    }
    let sql = statement(kind).ok_or_else(invalid)?;
    if sql.matches('?').count() != values.len() {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql: sql.to_owned(),
        binds: values.to_vec(),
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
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

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(values)?;
    let converted = pg_sql(sql);
    if returns_rows(sql) {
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
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(converted), arguments)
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
) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(kind, values)?;
    execute_plan_statement(connection, &resolved.sql, &resolved.binds).await
}

pub struct PgCommercialOwnerReadExecutor {
    pool: DatabasePool,
}

impl PgCommercialOwnerReadExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(&self, kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
        let resolved = resolve_plan(kind, values)?;
        self.execute_resolved(resolved.sql, resolved.binds).await
    }

    pub async fn execute_statement(
        &self,
        sql: &str,
        values: &[Value],
    ) -> Result<Value, BusinessError> {
        self.execute_resolved(sql.to_owned(), values.to_vec()).await
    }

    async fn execute_resolved(
        &self,
        sql: String,
        values: Vec<Value>,
    ) -> Result<Value, BusinessError> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let sql = sql.clone();
            let values = values.clone();
            Box::pin(async move {
                execute_plan_statement(connection, &sql, &values)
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
    use crate::domain::owner_read::{
        COMPANY_FENCE, COMPANY_GRANT_IDS, COMPANY_GRANTS_SHARE, GRANT_CURRENT, HOLDING_GRANT_PAIRS,
        HOLDING_SWEEP, PACKAGE_KEY, PURCHASE_FACTS, REVISION_ANCHOR, SETTLEMENT_SOURCES,
        SNAPSHOT_HEADER_LOCK, USAGE_METER, WRITER_FENCE,
    };
    use serde_json::json;

    #[test]
    fn bind_values_accept_scalars_and_reject_composite_or_overlong_text() {
        assert!(bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("ก".repeat(MAX_TEXT)),
            json!("😀".repeat(MAX_TEXT)),
        ])
        .is_ok());
        assert!(bind_values(&[json!("ก".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!("😀".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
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
    fn every_registered_kind_resolves_with_exact_arity_and_converts() {
        let mut registered: std::collections::BTreeSet<&str> = crate::public::native_read::kinds().collect();
        registered.extend([
            "usage.snapshot",
            "usage.meter",
            "usage.seat",
            "principal.events",
            PURCHASE_FACTS,
            PACKAGE_KEY,
            REVISION_ANCHOR,
            WRITER_FENCE,
            SETTLEMENT_SOURCES,
            COMPANY_FENCE,
            HOLDING_SWEEP,
            COMPANY_GRANT_IDS,
            HOLDING_GRANT_PAIRS,
        ]);
        for kind in registered {
            let sql = statement(kind).unwrap_or_else(|| panic!("{kind} must be registered"));
            let values = vec![Value::Null; sql.matches('?').count()];
            let resolved = resolve_plan(kind, &values).unwrap_or_else(|_| panic!("{kind}"));
            assert_eq!(resolved.kind, kind);
            assert_eq!(resolved.sql, sql, "{kind}");
            assert_eq!(resolved.binds.len(), values.len(), "{kind}");
            let converted = pg_sql(&resolved.sql);
            assert!(!converted.contains('?'), "{kind}: {converted}");
            assert_eq!(converted.matches('$').count(), values.len(), "{kind}");
        }
    }

    #[test]
    fn resolve_rejects_unknown_fragment_kind_wrong_arity_and_bad_dynamic_values() {
        assert!(resolve_plan("bogus.read", &[]).is_err());
        assert!(resolve_plan(
            PURCHASE_CAPABILITY_PREDICATE_EVAL,
            &[json!("a.b"), json!("cap"), json!("history"), json!("a.b")]
        )
        .is_err());
        assert!(resolve_plan(PURCHASE_FACTS, &[json!("company-1")]).is_err());
        assert!(resolve_plan(
            PURCHASE_FACTS,
            &[json!("company-1"), json!("company-1"), json!("extra")]
        )
        .is_err());
        assert!(resolve_plan(
            PROJECTION_PRINCIPAL_EVENTS_EVAL,
            &[json!(-1), json!("user-1")]
        )
        .is_err());
        assert!(resolve_plan(
            PROJECTION_PRINCIPAL_EVENTS_EVAL,
            &[json!(1000), json!("ก".repeat(201))]
        )
        .is_err());
        let events = resolve_plan(
            PROJECTION_PRINCIPAL_EVENTS_EVAL,
            &[json!(1000), json!("user-1"), json!("user-2")],
        )
        .unwrap();
        assert!(events.sql.contains("IN (?,?)"), "{}", events.sql);
        assert_eq!(events.binds, vec![json!(1000), json!("user-1"), json!("user-2")]);
    }

    #[test]
    fn lock_and_row_classification_separates_effects_from_reads() {
        for kind in [REVISION_ANCHOR, SNAPSHOT_HEADER_LOCK, COMPANY_GRANTS_SHARE] {
            let sql = statement(kind).unwrap();
            assert!(is_lock_sql(sql), "{kind}");
            assert!(returns_rows(sql), "{kind}");
        }
        for kind in [WRITER_FENCE, SETTLEMENT_SOURCES, PACKAGE_KEY, COMPANY_FENCE, HOLDING_SWEEP] {
            let sql = statement(kind).unwrap();
            assert!(is_lock_sql(sql), "{kind}");
            assert!(!returns_rows(sql), "{kind}");
        }
        for kind in [PURCHASE_FACTS, USAGE_METER, GRANT_CURRENT, COMPANY_GRANT_IDS] {
            let sql = statement(kind).unwrap();
            assert!(returns_rows(sql), "{kind}");
        }
        assert!(!is_lock_sql(statement(PURCHASE_FACTS).unwrap()));
        assert!(!is_lock_sql(statement(USAGE_METER).unwrap()));
    }
}
