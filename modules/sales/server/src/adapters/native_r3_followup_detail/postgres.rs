//! PostgreSQL reads bound to a caller-owned SERIALIZABLE transaction.
use super::application::{DetailFuture, DetailInput, DetailRows, FollowupDetailStore};
use super::domain::{history_sql, row_sql};
use crate::adapters::native_r3_followup_workspace::recipients_sql;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, types::Json};

/// Kept for source compatibility; unbound pool reads must not become authority.
pub struct PgFollowupDetailStore;
impl PgFollowupDetailStore {
    pub fn new() -> Self {
        Self
    }
}
impl Default for PgFollowupDetailStore {
    fn default() -> Self {
        Self
    }
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_FOLLOWUP_DETAIL_UNAVAILABLE",
        "The native customer follow-up detail read is unavailable.",
    )
}
fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}
/// `to_jsonb(row)` bypasses the TypeScript adapter's INT8/NUMERIC parsers.
/// Match its safe-number boundary before a JSON number can be rounded by JS.
/// Inspect only top-level columns: JSON/JSONB columns are returned as serialized
/// strings by that adapter, rather than recursively parsed there.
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
impl FollowupDetailStore for PgFollowupDetailStore {
    fn read<'a>(&'a self, _input: DetailInput<'a>) -> DetailFuture<'a, DetailRows> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Caller must establish and retain selected IAM and per-kind Commercial
/// history admission on this same connection before invoking this function.
pub async fn read_detail_on_connection(
    c: &mut PgConnection,
    input: DetailInput<'_>,
) -> Result<DetailRows, PgTransactionError<BusinessError>> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(unavailable().into());
    }
    if input.company_id.is_empty() || input.user_id.is_empty() || input.followup_id.is_empty() {
        return Err(super::domain::request_invalid().into());
    }
    let row = sqlx::query(row_sql())
        .bind(input.company_id)
        .bind(input.branch_id)
        .bind(input.department_id)
        .bind(input.followup_id)
        .bind(input.quote_history)
        .bind(input.sales_history)
        .fetch_optional(&mut *c)
        .await?;
    let row = match row {
        Some(row) => Some(safe_row(
            row.try_get::<Json<Value>, _>("value")
                .map_err(|_| unavailable())?
                .0,
        )?),
        None => None,
    };
    if row.is_none() {
        return Ok(DetailRows {
            row: None,
            history: Vec::new(),
            recipients: Vec::new(),
        });
    }
    let history_rows = sqlx::query(history_sql())
        .bind(input.followup_id)
        .fetch_all(&mut *c)
        .await?;
    let mut history = Vec::with_capacity(history_rows.len());
    for row in history_rows {
        history.push(safe_row(
            row.try_get::<Json<Value>, _>("value")
                .map_err(|_| unavailable())?
                .0,
        )?);
    }
    let order_id = row
        .as_ref()
        .and_then(|value| value.get("order_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| PgTransactionError::<BusinessError>::from(unavailable()))?
        .to_owned();
    let recipient_rows = sqlx::query(recipients_sql())
        .bind(input.company_id)
        .bind(input.branch_id)
        .bind(input.department_id)
        .bind(&order_id)
        .fetch_all(&mut *c)
        .await?;
    let mut recipients = Vec::with_capacity(recipient_rows.len());
    for row in recipient_rows {
        recipients.push(safe_row(
            row.try_get::<Json<Value>, _>("value")
                .map_err(|_| unavailable())?
                .0,
        )?);
    }
    Ok(DetailRows {
        row,
        history,
        recipients,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_only_unsafe_top_level_database_numbers() {
        assert!(
            safe_row(
                json!({"amount": 9_007_199_254_740_991_i64, "negative": -9_007_199_254_740_991_i64})
            )
            .is_ok()
        );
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
}
