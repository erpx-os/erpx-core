use crate::adapters::native_read_postgres::PgNativeReadExecutor;
use crate::adapters::native_read_sql::{
    RD_PROGRESS_BILLS, RD_PROGRESS_ORDERS, RD_PROGRESS_PAYMENTS, RD_PROGRESS_QUANTITIES,
    RD_PROGRESS_RECEIPTS, RD_PROGRESS_REQUEST, RD_PROGRESS_REQUEST_RFQS,
    RD_REQUEST_ALLOCATIONS_SCOPED,
};
use crate::application::purchase_request_progress::{ProgressFuture, PurchaseProgressRepository};
use crate::domain::purchase_request_progress::{
    ProgressActor, ProgressAllocation, ProgressBills, ProgressFacts, ProgressOrder,
    ProgressPayments, ProgressQuantities, ProgressRequest, ProgressRfq,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use erpx_records_server::public::employee_request_source::EmployeeRequestScope;
use erpx_records_server::public::request_access::{
    EmployeeRequestAccessActor, read_employee_request_access,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};

fn purchase_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PURCHASE_REQUEST_NOT_FOUND",
        "The purchase request was not found.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PURCHASE_REQUEST_PROGRESS_UNAVAILABLE",
        "The purchase request progress service is unavailable.",
    )
}

fn published_revision(rows: &[(String, i64)], company_id: &str) -> Option<i64> {
    let exact: Vec<&(String, i64)> = rows.iter().filter(|(c, _)| c == company_id).collect();
    match exact.len() {
        1 => Some(exact[0].1),
        0 if rows.len() == 1 && rows[0].0 == "*" => Some(rows[0].1),
        _ => None,
    }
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
    connection: &'a mut PgConnection,
}

impl<'a> PgPurchaseProgress<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn all(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        PgNativeReadExecutor::new(&mut *self.connection)
            .execute(kind, values)
            .await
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
    fn access<'a>(
        &'a mut self,
        actor: &'a ProgressActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> ProgressFuture<'a, ()> {
        Box::pin(async move {
            let roles = sqlx::query(
                "SELECT company_id,published_revision::bigint revision FROM iam_roles WHERE company_id IN ('*',$1) AND id=$2 AND status='active'",
            )
            .bind(actor.company_id.as_str())
            .bind(&actor.role)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            let rows: Vec<(String, i64)> = roles
                .iter()
                .map(|row| {
                    Ok((
                        row.try_get("company_id")?,
                        row.try_get("revision")?,
                    ))
                })
                .collect::<Result<Vec<_>, sqlx::Error>>()
                .map_err(|_| unavailable())?;
            let published =
                published_revision(&rows, actor.company_id.as_str()).ok_or_else(unavailable)?;
            actor.require_role_revision(published)?;
            let scope = EmployeeRequestScope {
                company_id: actor.company_id.as_str().to_owned(),
                branch_id: None,
                department_id: None,
            };
            let access = EmployeeRequestAccessActor {
                user_id: actor.user_id.clone(),
                company_id: actor.company_id.as_str().to_owned(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                person_user_ids: actor.person_user_ids.clone(),
                role: actor.role.clone(),
                assignment_id: actor.assignment_id.clone(),
                permissions: actor.permissions.clone(),
            };
            match read_employee_request_access(
                self.connection,
                &scope,
                &access,
                id,
                false,
                now.get(),
            )
            .await
            {
                Ok(_) => Ok(()),
                Err(PgTransactionError::Business(error))
                    if error.kind == FailureKind::NotFound =>
                {
                    Err(purchase_not_found())
                }
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }

    fn request<'a>(
        &'a mut self,
        company_id: &'a CompanyId,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        id: &'a str,
    ) -> ProgressFuture<'a, Option<ProgressRequest>> {
        Box::pin(async move {
            let branch = match branch_id {
                Some(value) => Value::from(value),
                None => Value::Null,
            };
            let department = match department_id {
                Some(value) => Value::from(value),
                None => Value::Null,
            };
            let row = self
                .first(
                    RD_PROGRESS_REQUEST,
                    vec![
                        Value::from(id),
                        Value::from(company_id.as_str()),
                        branch.clone(),
                        branch,
                        department.clone(),
                        department,
                    ],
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

#[cfg(test)]
mod tests {
    use super::published_revision;

    #[test]
    fn published_revision_prefers_exact_and_rejects_ambiguity() {
        let company = "c1";
        let exact = ("c1".to_owned(), 2);
        let global = ("*".to_owned(), 1);
        let foreign = ("other".to_owned(), 3);
        assert_eq!(published_revision(&[exact.clone()], company), Some(2));
        assert_eq!(published_revision(&[global.clone()], company), Some(1));
        assert_eq!(
            published_revision(&[exact.clone(), global.clone()], company),
            Some(2)
        );
        assert_eq!(
            published_revision(&[global, exact.clone()], company),
            Some(2)
        );
        assert_eq!(
            published_revision(&[exact.clone(), exact.clone()], company),
            None
        );
        assert_eq!(
            published_revision(
                &[exact.clone(), exact.clone(), ("*".to_owned(), 1)],
                company
            ),
            None
        );
        assert_eq!(
            published_revision(&[("*".to_owned(), 1), ("*".to_owned(), 1)], company),
            None
        );
        assert_eq!(published_revision(&[], company), None);
        assert_eq!(published_revision(&[foreign.clone()], company), None);
        assert_eq!(
            published_revision(&[("*".to_owned(), 1), foreign], company),
            None
        );
    }
}
