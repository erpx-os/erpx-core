//! PostgreSQL reads bound to a caller-owned SERIALIZABLE transaction.
use crate::adapters::native_r3_followup_workspace::application::{
    FollowupWorkspaceStore, WorkspaceFuture, WorkspaceInput, WorkspaceRows,
};
use crate::adapters::native_r3_followup_workspace::domain::{
    items_sql, order_sql, recipients_sql, request_invalid,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, types::Json};

pub struct PgFollowupWorkspaceStore {
    pool: DatabasePool,
}
impl PgFollowupWorkspaceStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_FOLLOWUP_WORKSPACE_UNAVAILABLE",
        "The native customer follow-up workspace read is unavailable.",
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
impl FollowupWorkspaceStore for PgFollowupWorkspaceStore {
    fn read<'a>(&'a self, input: WorkspaceInput<'a>) -> WorkspaceFuture<'a, WorkspaceRows> {
        if !input.can_read || input.company_id.is_empty() || input.user_id.is_empty() {
            return Box::pin(async { Err(request_invalid()) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = input.company_id.to_owned();
        let branch = input.branch_id.map(str::to_owned);
        let department = input.department_id.map(str::to_owned);
        let order = input.order_id.map(str::to_owned);
        let user = input.user_id.to_owned();
        let (can_sell, can_manage, quote_history, sales_history) = (
            input.can_sell,
            input.can_manage,
            input.quote_history,
            input.sales_history,
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                let department = department.clone();
                let order = order.clone();
                let user = user.clone();
                Box::pin(async move {
                    let input = WorkspaceInput {
                        company_id: &company,
                        branch_id: branch.as_deref(),
                        department_id: department.as_deref(),
                        order_id: order.as_deref(),
                        user_id: &user,
                        can_read: true,
                        can_sell,
                        can_manage,
                        quote_history,
                        sales_history,
                    };
                    read_workspace_on_connection(connection, input).await
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

/// Caller must establish and retain selected IAM and per-kind Commercial
/// history admission on this same connection before invoking this function.
pub async fn read_workspace_on_connection(
    c: &mut PgConnection,
    input: WorkspaceInput<'_>,
) -> Result<WorkspaceRows, PgTransactionError<BusinessError>> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(unavailable().into());
    }
    if !input.can_read || input.company_id.is_empty() || input.user_id.is_empty() {
        return Err(request_invalid().into());
    }
    let selected = if let Some(id) = input.order_id.filter(|id| !id.is_empty()) {
        let row = sqlx::query(order_sql())
            .bind(id)
            .bind(input.company_id)
            .bind(input.branch_id)
            .bind(input.department_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND",
                    "The customer order is unavailable in this workspace.",
                )
            })?;
        let value: Json<Value> = row.try_get("value")?;
        let value = safe_row(value.0)?;
        match value.get("kind").and_then(Value::as_str) {
            Some("purchase") => {
                return Err(BusinessError::invalid(
                    "CUSTOMER_SOURCE_REQUIRED",
                    "Use a customer order or quotation.",
                )
                .into());
            }
            Some("quote") if !input.quote_history => {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "Quotation history is required.",
                )
                .into());
            }
            Some("sales") if !input.sales_history => {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "Sales order history is required.",
                )
                .into());
            }
            Some(_) => {}
            None => return Err(unavailable().into()),
        }
        Some(value)
    } else {
        None
    };
    let rows = sqlx::query(items_sql())
        .bind(input.company_id)
        .bind(input.branch_id)
        .bind(input.department_id)
        .bind(input.order_id)
        .bind(input.quote_history)
        .bind(input.sales_history)
        .fetch_all(&mut *c)
        .await?;
    let items = rows
        .into_iter()
        .map(|row| {
            safe_row(
                row.try_get::<Json<Value>, _>("value")
                    .map_err(|_| unavailable())?
                    .0,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let recipients = if let Some(id) = input.order_id.filter(|id| !id.is_empty()) {
        let rows = sqlx::query(recipients_sql())
            .bind(input.company_id)
            .bind(input.branch_id)
            .bind(input.department_id)
            .bind(id)
            .fetch_all(&mut *c)
            .await?;
        rows.into_iter()
            .map(|row| {
                safe_row(
                    row.try_get::<Json<Value>, _>("value")
                        .map_err(|_| unavailable())?
                        .0,
                )
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    Ok(WorkspaceRows {
        order: selected,
        items,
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

    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use std::time::Duration;

    fn store() -> PgFollowupWorkspaceStore {
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap();
        PgFollowupWorkspaceStore::new(pool)
    }

    fn input() -> WorkspaceInput<'static> {
        WorkspaceInput {
            company_id: "company",
            branch_id: Some("branch"),
            department_id: None,
            order_id: Some("order-1"),
            user_id: "owner",
            can_read: true,
            can_sell: true,
            can_manage: true,
            quote_history: true,
            sales_history: true,
        }
    }

    #[tokio::test]
    async fn store_rejects_denied_and_unscoped_input_without_a_database() {
        let mut denied = input();
        denied.can_read = false;
        let error = store().read(denied).await.unwrap_err();
        assert_eq!(error.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
        let mut unscoped = input();
        unscoped.company_id = "";
        let error = store().read(unscoped).await.unwrap_err();
        assert_eq!(error.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
        let mut anonymous = input();
        anonymous.user_id = "";
        let error = store().read(anonymous).await.unwrap_err();
        assert_eq!(error.code, "CUSTOMER_FOLLOWUP_REQUEST_INVALID");
    }

    #[test]
    fn statements_are_company_scoped_and_read_only() {
        for sql in [items_sql(), order_sql(), recipients_sql()] {
            let upper = sql.to_ascii_uppercase();
            let words: Vec<&str> = upper
                .split(|c: char| !c.is_ascii_alphanumeric())
                .collect();
            for word in ["INSERT", "UPDATE", "DELETE"] {
                assert!(!words.contains(&word));
            }
        }
        assert!(items_sql().contains("o.company_id=$1"));
        assert!(order_sql().contains("o.company_id=$2"));
        assert!(recipients_sql().contains("o.company_id=$1"));
    }
}
