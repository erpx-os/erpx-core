//! PostgreSQL execution for the committed Quality read family.
//!
//! This is the data-returning successor of the retired `/quality/read-plan`
//! SQL-text facade for committed reads: Rust resolves the allow-listed read
//! kind, executes the owner-owned statement on the registered Holding pool and
//! returns the typed rows. No SQL is ever handed back to TypeScript.
//!
//! Only committed reads may use this path. A read that must observe
//! caller-uncommitted rows or take part in a lock-holding in-process
//! transaction (the purchased-command replay probe, the attachment
//! authorization descriptor and scope reads, the attachment CAS guards) stays
//! on its own unit and is excluded from the data registry.
use super::application::{QualityRead, QualityReadFuture};
use super::domain;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{types::Json, AssertSqlSafe, Row as SqlRow};

/// `to_jsonb(row)` bypasses the retired TypeScript adapter's INT8/NUMERIC
/// parsers, which reject a value that JavaScript cannot represent exactly.
/// Match that boundary before a JSON number can be rounded by the consumer.
/// Only top-level columns are inspected: the retired adapter returns JSON/JSONB
/// columns as serialized strings and never parses them recursively.
fn safe_row(value: Value) -> Result<Value, BusinessError> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    let object = value.as_object().ok_or_else(domain::unavailable)?;
    let mut row = serde_json::Map::with_capacity(object.len());
    for (column, value) in object {
        let value = match value {
            // A JSON/JSONB column reaches this lane as a nested value. The
            // retired TypeScript adapter returned such a column as its
            // serialized text, so the owner serializes it back to that string
            // form instead of handing a nested object to the caller.
            Value::Object(_) | Value::Array(_) => Value::String(value.to_string()),
            Value::Number(number) => {
                let n = number.as_f64().ok_or_else(domain::numeric_overflow)?;
                if !n.is_finite() || (n.fract() == 0.0 && n.abs() > MAX_SAFE) {
                    return Err(domain::numeric_overflow());
                }
                value.clone()
            }
            value => value.clone(),
        };
        row.insert(column.clone(), value);
    }
    Ok(Value::Object(row))
}

/// Replace each `?` placeholder with the Postgres positional `$N`. Owner read
/// statements never place a `?` inside a string literal (asserted by the read
/// registry tests), so a single positional scan keeps every bind aligned.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

type BoundQuery<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// Bind one positional value. Text ids are the only committed read bind, but
/// the owner accepts the same scalar set the retired adapter accepted so a
/// malformed value fails closed instead of silently changing type.
fn bind<'q>(query: BoundQuery<'q>, value: Value) -> BoundQuery<'q> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(f64::NAN)),
        },
        Value::String(text) => query.bind(text),
        other => query.bind(other.to_string()),
    }
}

/// Pool-backed owner reader for one registered Holding.
pub struct PgQualityRead {
    pool: DatabasePool,
}

impl PgQualityRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl QualityRead for PgQualityRead {
    fn rows<'a>(&'a self, kind: &'a str, values: Vec<Value>) -> QualityReadFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let statement = crate::adapters::native_quality_read_sql::data_statement(kind)
                .ok_or_else(domain::invalid)?;
            if values.len() != statement.bind_count {
                return Err(domain::invalid());
            }
            // Wrap the owner statement so Postgres serializes each selected row
            // to JSON. `to_jsonb` yields the same column-keyed rows the retired
            // TypeScript caller prepared and read, so a downstream consumer
            // cannot drift column by column.
            let wrapped = format!(
                "SELECT to_jsonb(t) AS row FROM ({}) t",
                positional(statement.sql)
            );
            let mut query = sqlx::query(AssertSqlSafe(wrapped.as_str()));
            for value in values {
                query = bind(query, value);
            }
            let rows = query
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| domain::unavailable())?;
            rows.into_iter()
                .map(|row| {
                    row.try_get::<Json<Value>, _>("row")
                        .map(|Json(value)| value)
                        .map_err(|_| domain::unavailable())
                        .and_then(safe_row)
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_quality_read_sql::{RD_ALERT_HOLD_ID, RD_HOLD_EXISTS};
    use serde_json::json;

    #[test]
    fn positional_converts_every_placeholder_in_order() {
        assert_eq!(
            positional("SELECT * FROM t WHERE id=?"),
            "SELECT * FROM t WHERE id=$1"
        );
        assert_eq!(
            positional("SELECT 1 FROM t WHERE id=? AND company_id=?"),
            "SELECT 1 FROM t WHERE id=$1 AND company_id=$2"
        );
    }

    #[test]
    fn every_committed_kind_converts_without_reordering_binds() {
        for kind in [RD_ALERT_HOLD_ID, RD_HOLD_EXISTS] {
            let statement =
                crate::adapters::native_quality_read_sql::data_statement(kind).expect("read kind");
            let converted = positional(statement.sql);
            assert_eq!(converted.matches('$').count(), statement.bind_count);
            assert!(!converted.contains('?'));
        }
    }

    #[test]
    fn rejects_only_unsafe_top_level_database_numbers() {
        assert!(safe_row(json!({"amount": 9_007_199_254_740_991_i64})).is_ok());
        assert_eq!(
            safe_row(json!({"amount": 9_007_199_254_740_992_i64}))
                .unwrap_err()
                .code,
            "DATABASE_NUMBER_OUT_OF_RANGE"
        );
        assert_eq!(
            safe_row(json!({"amount": -9_007_199_254_740_992_i64}))
                .unwrap_err()
                .code,
            "DATABASE_NUMBER_OUT_OF_RANGE"
        );
        assert!(safe_row(json!({"amount": 1.25, "text": "9007199254740992"})).is_ok());
    }

    #[test]
    fn json_columns_are_returned_as_serialized_strings() {
        let row = safe_row(json!({"meta": {"a": 1}, "tags": ["x"], "id": "h1"})).expect("row");
        assert_eq!(row["meta"], json!("{\"a\":1}"));
        assert_eq!(row["tags"], json!("[\"x\"]"));
        assert_eq!(row["id"], json!("h1"));
    }
}
