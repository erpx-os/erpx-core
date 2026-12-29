use crate::adapters::native_read_postgres::PgNativeReadExecutor;
use crate::adapters::native_read_sql::{
    RD_PROGRESS_BILLS, RD_PROGRESS_ORDERS, RD_PROGRESS_PAYMENTS, RD_PROGRESS_QUANTITIES,
    RD_PROGRESS_RECEIPTS, RD_PROGRESS_REQUEST, RD_PROGRESS_REQUEST_RFQS,
    RD_REQUEST_ALLOCATIONS_SCOPED,
};
use crate::application::purchase_request_progress::{ProgressFuture, PurchaseProgressRepository};
use crate::domain::purchase_request_progress::{
    ProgressAllocation, ProgressBills, ProgressFacts, ProgressOrder, ProgressPayments,
    ProgressQuantities, ProgressRequest, ProgressRfq,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PURCHASE_REQUEST_PROGRESS_UNAVAILABLE",
        "The purchase request progress service is unavailable.",
    )
}

fn text(row: &Value, key: &str) -> Result<String, BusinessError> {
    row.get(key)
        .and_then(|value| value.as_str())
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn optional_text(row: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match row.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .map(Some)
            .ok_or_else(unavailable),
    }
}

fn number(row: &Value, key: &str) -> Result<i64, BusinessError> {
    match row.get(key) {
        Some(value) if value.as_i64().is_some() => Ok(value.as_i64().unwrap_or_default()),
        Some(value) if value.as_u64().is_some_and(|value| value <= i64::MAX as u64) => {
            Ok(value.as_u64().unwrap_or_default() as i64)
        }
        Some(value) if value.as_str().is_some() => value
            .as_str()
            .unwrap_or_default()
            .parse::<i64>()
            .map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

pub struct PgPurchaseProgress<'a> {
    executor: PgNativeReadExecutor<'a>,
}

impl<'a> PgPurchaseProgress<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            executor: PgNativeReadExecutor::new(connection),
        }
    }

    async fn all(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        self.executor.execute(kind, values).await
    }

    async fn first(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Option<Value>, BusinessError> {
        Ok(self.all(kind, values).await?.into_iter().next())
    }
}

impl PurchaseProgressRepository for PgPurchaseProgress<'_> {
    fn request<'a>(
        &'a mut self,
        company_id: &'a CompanyId,
        id: &'a str,
    ) -> ProgressFuture<'a, Option<ProgressRequest>> {
        Box::pin(async move {
            let row = self
                .first(
                    RD_PROGRESS_REQUEST,
                    vec![Value::from(id), Value::from(company_id.as_str())],
                )
                .await?;
            match row {
                None => Ok(None),
                Some(row) => Ok(Some(ProgressRequest {
                    id: text(&row, "id")?,
                    kind: text(&row, "kind")?,
                    state: text(&row, "state")?,
                    blocked_reason: optional_text(&row, "blocked_reason")?,
                    approval_json: text(&row, "approval_json")?,
                    items_json: text(&row, "items_json")?,
                    purchase_order_id: optional_text(&row, "purchase_order_id")?,
                })),
            }
        })
    }

    fn facts<'a>(
        &'a mut self,
        company_id: &'a CompanyId,
        request: &'a ProgressRequest,
    ) -> ProgressFuture<'a, ProgressFacts> {
        Box::pin(async move {
            let company = Value::from(company_id.as_str());
            let order = match &request.purchase_order_id {
                Some(value) => Value::from(value.as_str()),
                None => Value::Null,
            };
            let request_id = Value::from(request.id.as_str());
            let mut rfqs = Vec::new();
            for row in self
                .all(
                    RD_PROGRESS_REQUEST_RFQS,
                    vec![request_id.clone(), company.clone()],
                )
                .await?
            {
                rfqs.push(ProgressRfq {
                    id: text(&row, "id")?,
                    status: text(&row, "status")?,
                });
            }
            let mut orders = Vec::new();
            for row in self
                .all(
                    RD_PROGRESS_ORDERS,
                    vec![company.clone(), order.clone(), request_id.clone()],
                )
                .await?
            {
                orders.push(ProgressOrder {
                    id: text(&row, "id")?,
                    number: text(&row, "number")?,
                    state: text(&row, "state")?,
                });
            }
            let quantities = match self
                .first(
                    RD_PROGRESS_QUANTITIES,
                    vec![company.clone(), order.clone(), request_id.clone()],
                )
                .await?
            {
                Some(row) => Some(ProgressQuantities {
                    ordered_milli: number(&row, "ordered_milli")?,
                    received_milli: number(&row, "received_milli")?,
                }),
                None => None,
            };
            let receipt_count = match self
                .first(
                    RD_PROGRESS_RECEIPTS,
                    vec![company.clone(), order.clone(), request_id.clone()],
                )
                .await?
            {
                Some(row) => number(&row, "receipt_count")?,
                None => 0,
            };
            let bills = match self
                .first(
                    RD_PROGRESS_BILLS,
                    vec![
                        company.clone(),
                        order.clone(),
                        request_id.clone(),
                        company.clone(),
                        order.clone(),
                        request_id.clone(),
                    ],
                )
                .await?
            {
                Some(row) => Some(ProgressBills {
                    bill_count: number(&row, "bill_count")?,
                    posted_count: number(&row, "posted_count")?,
                    invoice_count: number(&row, "invoice_count")?,
                    paid_count: number(&row, "paid_count")?,
                    matched_receipt_count: number(&row, "matched_receipt_count")?,
                }),
                None => None,
            };
            let payments = match self
                .first(
                    RD_PROGRESS_PAYMENTS,
                    vec![company.clone(), order, request_id.clone()],
                )
                .await?
            {
                Some(row) => Some(ProgressPayments {
                    instruction_count: number(&row, "instruction_count")?,
                    confirmed_count: number(&row, "confirmed_count")?,
                    batch_id: optional_text(&row, "batch_id")?,
                }),
                None => None,
            };
            let mut allocations = Vec::new();
            for row in self
                .all(
                    RD_REQUEST_ALLOCATIONS_SCOPED,
                    vec![company, request_id],
                )
                .await?
            {
                allocations.push(ProgressAllocation {
                    ordinal: number(&row, "ordinal")?,
                    allocated_milli: number(&row, "allocated_milli")?,
                });
            }
            Ok(ProgressFacts {
                rfqs,
                orders,
                quantities,
                receipt_count,
                bills,
                payments,
                allocations,
            })
        })
    }
}
