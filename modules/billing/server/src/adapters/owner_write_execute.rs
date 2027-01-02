use crate::adapters::billing_owner_write::{
    BillingOwnerStatement, BillingOwnerWriteInput, billing_owner_statement,
};
use crate::domain::billing_owner_write::{
    BILLING_RD_ACTIVE_ENROLLMENT_LOCK, BILLING_RD_ADVISORY_UNLOCK, BILLING_RD_ADVISORY_XACT_LOCK,
    BILLING_RD_LOCKED_ACCOUNT, BILLING_RD_TARGET_SNAPSHOT_LOCK, BILLING_RD_TX_BEGIN,
    BILLING_RD_TX_COMMIT, BILLING_RD_TX_ROLLBACK,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 500;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "BILLING_OWNER_WRITE_EXECUTE_INVALID",
        "Use one allow-listed Billing owner write.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_OWNER_WRITE_EXECUTE_UNAVAILABLE",
        "The Billing owner write execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_OWNER_WRITE_TRANSACTION_REQUIRED",
        "The Billing owner write requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn is_tx_boundary(kind: &str) -> bool {
    matches!(kind, BILLING_RD_TX_BEGIN | BILLING_RD_TX_COMMIT | BILLING_RD_TX_ROLLBACK)
}

pub fn requires_tx(kind: &str) -> bool {
    matches!(
        kind,
        BILLING_RD_TARGET_SNAPSHOT_LOCK
            | BILLING_RD_ACTIVE_ENROLLMENT_LOCK
            | BILLING_RD_LOCKED_ACCOUNT
            | BILLING_RD_ADVISORY_XACT_LOCK
            | BILLING_RD_ADVISORY_UNLOCK
    )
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

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("SELECT"))
        || head.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case("WITH"))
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

fn cell(row: &sqlx::postgres::PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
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

pub async fn execute_owner_statement(
    connection: &mut PgConnection,
    kind: &str,
    statement: &BillingOwnerStatement,
) -> Result<Value, BusinessError> {
    if is_tx_boundary(kind) {
        return Err(invalid());
    }
    if requires_tx(kind) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let arguments = bind_values(&statement.values)?;
    let sql = pg_sql(&statement.sql);
    if returns_rows(&statement.sql) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql.clone()), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows.iter().map(row_to_json).collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub struct PgBillingOwnerWriteExecutor {
    pool: DatabasePool,
}

impl PgBillingOwnerWriteExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(
        &self,
        holding: &HoldingId,
        input: &BillingOwnerWriteInput,
    ) -> Result<Value, BusinessError> {
        let statement = billing_owner_statement(holding, input)?;
        let kind = input.kind.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let kind = kind.clone();
            let statement = statement.clone();
            Box::pin(async move {
                execute_owner_statement(connection, &kind, &statement)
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
    use serde_json::json;

    #[test]
    fn bind_values_accept_scalars_and_reject_composite_values() {
        let arguments = bind_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!(1.5),
            json!("h001"),
        ]);
        assert!(arguments.is_ok());
        assert!(bind_values(&[json!([1, 2])]).is_err());
        assert!(bind_values(&[json!({"a": 1})]).is_err());
    }

    #[test]
    fn pg_sql_numbers_question_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("UPDATE beta_billing SET customer_id=?,updated_at=? WHERE holding_id=?"),
            "UPDATE beta_billing SET customer_id=$1,updated_at=$2 WHERE holding_id=$3"
        );
        assert_eq!(
            pg_sql("SELECT '?', ?, \"a?b\", (?,?)"),
            "SELECT '?', $1, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(
            pg_sql("UPDATE t SET a=$2 WHERE id=$1"),
            "UPDATE t SET a=$2 WHERE id=$1"
        );
        assert_eq!(
            pg_sql("SELECT 1 FROM t WHERE a=? AND b='x?y' AND c=?"),
            "SELECT 1 FROM t WHERE a=$1 AND b='x?y' AND c=$2"
        );
    }

    #[test]
    fn statement_classification_separates_rows_tx_and_locks() {
        assert!(returns_rows("SELECT * FROM billing_accounts"));
        assert!(returns_rows("  select id FROM billing_plans"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("UPDATE billing_accounts SET version=version+1"));
        assert!(!returns_rows("INSERT INTO billing_audit VALUES($1)"));
        assert!(is_tx_boundary(BILLING_RD_TX_BEGIN));
        assert!(is_tx_boundary(BILLING_RD_TX_COMMIT));
        assert!(is_tx_boundary(BILLING_RD_TX_ROLLBACK));
        assert!(!is_tx_boundary("increment_account_version"));
        assert!(requires_tx(BILLING_RD_TARGET_SNAPSHOT_LOCK));
        assert!(requires_tx(BILLING_RD_LOCKED_ACCOUNT));
        assert!(requires_tx(BILLING_RD_ADVISORY_XACT_LOCK));
        assert!(!requires_tx("increment_account_version"));
        assert!(!requires_tx("billing_rd_platform_accounts"));
    }
}
