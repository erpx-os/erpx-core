//! PostgreSQL execution for the native Procurement allow-listed read family.
//!
//! This is the data-returning successor of the `command-plan` plan route: Rust
//! resolves the allow-listed read kind, executes the owner-owned statement on
//! the caller-supplied Holding connection and returns the typed rows. Unlike the
//! plan route, no SQL is ever handed back to TypeScript; the client sends only
//! `{kind, values}` and consumes the rows it receives here.
//!
//! Only callers whose family is NOT transaction-bound may use this path. A read
//! that must observe caller-uncommitted rows or take part in a lock-holding
//! in-process transaction (the attachment source-image before/after change
//! detection, the Files attachment-policy authorization) must stay on its own
//! unit and is excluded.
use crate::adapters::native_command_postgres::bind_batch;
use crate::adapters::native_read_sql::{self, NativeReadStatement};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{types::Json, AssertSqlSafe, PgConnection, Row as SqlRow};

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PROCUREMENT_NATIVE_COMMAND_INVALID",
        "Use one bounded native Procurement command.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_NATIVE_READ_UNAVAILABLE",
        "The native Procurement read service is unavailable.",
    )
}

fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}

/// `to_jsonb(row)` bypasses the retired TypeScript adapter's INT8/NUMERIC
/// parsers, which reject a value that JavaScript cannot represent exactly.
/// Match that boundary before a JSON number can be rounded by the consumer.
/// Only top-level columns are inspected: the retired adapter returns JSON/JSONB
/// columns as serialized strings and never parses them recursively.
fn safe_row(value: Value) -> Result<Value, BusinessError> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    let object = value.as_object().ok_or_else(unavailable)?;
    for value in object.values() {
        if let Value::Number(number) = value {
            let n = number.as_f64().ok_or_else(numeric_overflow)?;
            if !n.is_finite() || (n.fract() == 0.0 && n.abs() > MAX_SAFE) {
                return Err(numeric_overflow());
            }
        }
    }
    Ok(value)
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

pub struct PgNativeReadExecutor<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgNativeReadExecutor<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    /// Resolve an allow-listed read and execute it on this connection, returning
    /// the exact owner rows as JSON. An unknown kind or a wrong bind count fails
    /// closed and never falls back to a different statement.
    pub async fn execute(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        let statement: &NativeReadStatement =
            native_read_sql::read_statement(kind).ok_or_else(invalid)?;
        if values.len() != statement.bind_count {
            return Err(invalid());
        }
        self.run(statement, values).await
    }

    async fn run(
        &mut self,
        statement: &NativeReadStatement,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        // Wrap the owner statement so Postgres serializes each selected row to
        // JSON. `to_jsonb` yields the same column-keyed rows the retired
        // TypeScript caller prepared and read, so a downstream consumer cannot
        // drift column by column while the ordering/limit stays inside the
        // statement itself.
        let wrapped = format!(
            "SELECT to_jsonb(t) AS row FROM ({}) t",
            positional(statement.sql)
        );
        let rows = bind_batch(sqlx::query(AssertSqlSafe(wrapped.as_str())), values)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.into_iter()
            .map(|row| {
                row.try_get::<Json<Value>, _>("row")
                    .map(|Json(value)| value)
                    .map_err(|_| unavailable())
            })
            .collect()
    }
}

/// Acquire a committed Holding connection and run an allow-listed read on it.
/// This is the helper composition calls from its data-returning read backend; it
/// opens no transaction because the converted families are plain committed reads.
pub async fn native_procurement_read(
    pool: &DatabasePool,
    kind: &str,
    values: Vec<Value>,
) -> Result<Vec<Value>, BusinessError> {
    let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
    PgNativeReadExecutor::new(&mut connection)
        .execute(kind, values)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positional_converts_every_placeholder_in_order() {
        assert_eq!(
            positional("SELECT * FROM t WHERE id=?"),
            "SELECT * FROM t WHERE id=$1"
        );
        assert_eq!(
            positional("SELECT r.* FROM procurement_rfqs r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?)"),
            "SELECT r.* FROM procurement_rfqs r WHERE r.id=$1 AND r.company_id=$2 AND ($3::text IS NULL OR r.branch_id=$4)"
        );
    }

    #[test]
    fn every_read_placeholder_converts_without_reordering_binds() {
        // No owner read statement contains a `?` inside a string literal, so a
        // positional scan maps one `$N` per declared bind.
        for kind in [
            native_read_sql::RD_RFQ_DETAIL_LINES,
            native_read_sql::RD_RFQ_DETAIL_EVENTS,
        ] {
            let statement = native_read_sql::read_statement(kind).expect("read kind");
            let converted = positional(statement.sql);
            assert_eq!(converted.matches('$').count(), statement.bind_count);
            assert!(!converted.contains('?'));
        }
    }
}
