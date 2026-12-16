//! Native Commerce stock reservation (owner-local successor of TS
//! `changeOrderReservation` in `application/commerce.ts`):
//! `POST orders/{id}/reservations`, `commerce.stock.reserve`.
//!
//! The caller owns the retained serializable Holding unit and must hold the
//! `inventory.prepare` actor permission plus purchased-capability admission
//! in that same unit (TS `allowed(actor, 'stock')` precedes every step
//! here). Steps mirror TS exactly: receipt replay, scoped order lock,
//! sales-kind and line/service guards, version+state guard
//! (`confirmed|partially_fulfilled`), reserve expiry window and
//! remaining/active-stock guards, the Inventory reservation insert or
//! oldest-first release allocation, the order version bump and the
//! command receipt, all in one unit. Inventory-table SQL is the exact
//! retired `inventory_stmt_1` / `inventory_stmt_2` and guard literals.
use crate::domain::order::{
    RESERVATION_EXPIRY_WINDOW_MILLIS, RESERVE_OPERATION, ReservationAction, ReservationInput,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_RESERVATION_UNAVAILABLE",
        "The Commerce stock reservation service is unavailable.",
    )
    .into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "The order changed. Refresh the order.",
    )
    .into()
}
fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_RESERVATION_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_RESERVATION_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn hash(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn input_hash(order_id: &str, input: &ReservationInput) -> String {
    hash(
        &json!({
            "orderId": order_id,
            "expectedVersion": input.expected_version,
            "action": input.action.as_str(),
            "lineId": input.line_id,
            "quantity": input.quantity,
            "expiresAt": input.expires_at,
            "reason": input.reason,
        })
        .to_string(),
    )
}

async fn receipt(
    c: &mut PgConnection,
    key: &str,
    record_id: &str,
    actor_id: &str,
    company_id: &str,
    request_hash: &str,
) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key)
    .bind(RESERVE_OPERATION)
    .bind(record_id)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    match text {
        Some(t) => {
            let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
            if v.get("request_hash").and_then(Value::as_str) != Some(request_hash) {
                return Err(changed());
            }
            Ok(Some(
                v.get("result_json")
                    .and_then(Value::as_str)
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(Value::Null),
            ))
        }
        None => Ok(None),
    }
}

struct ReceiptWrite<'a> {
    key: &'a str,
    actor_id: &'a str,
    company_id: &'a str,
    branch_id: Option<&'a str>,
    department_id: Option<&'a str>,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a Value,
    now: i64,
}

async fn write_receipt(c: &mut PgConnection, w: ReceiptWrite<'_>) -> Result<(), Error> {
    let ReceiptWrite {
        key,
        actor_id,
        company_id,
        branch_id,
        department_id,
        record_id,
        request_hash,
        result,
        now,
    } = w;
    let authority = json!({"companyId": company_id, "branchId": branch_id, "departmentId": department_id});
    let rows = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(RESERVE_OPERATION)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(result)
    .bind(&authority)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if rows != 1 {
        return Err(changed());
    }
    Ok(())
}

/// Reserve or release stock against one sales-order line
/// (`POST orders/{id}/reservations`). Returns the TS receipt
/// `{id, version: expectedVersion + 1}`.
#[allow(clippy::too_many_arguments)]
pub async fn change_order_reservation(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    actor_id: &str,
    order_id: &str,
    input: &ReservationInput,
    key: &str,
    now: i64,
) -> Result<Value, Error> {
    serializable(c).await?;
    let request_hash = input_hash(order_id, input);
    if let Some(prev) = receipt(c, key, order_id, actor_id, company_id, &request_hash).await? {
        return Ok(prev);
    }
    let order = sqlx::query(
        "SELECT o.id,o.kind,o.state,o.version,o.warehouse_id,o.branch_id,o.department_id \
         FROM commerce_orders o \
         WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) \
           AND ($4::text IS NULL OR o.department_id=$4) FOR UPDATE OF o",
    )
    .bind(order_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(department_id)
    .fetch_optional(&mut *c)
    .await?;
    let order = match order {
        Some(row) => row,
        None => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ORDER_NOT_FOUND",
                "Order not found in this workspace.",
            )
            .into())
        }
    };
    let kind: String = order.try_get("kind").unwrap_or_default();
    if kind != "sales" {
        return Err(invalid(
            "SALES_ORDER_REQUIRED",
            "Reserve stock against an approved sales order.",
        ));
    }
    let line = sqlx::query(
        "SELECT l.id,l.product_id,l.quantity_milli,l.fulfilled_milli,l.item_type \
         FROM commerce_order_lines l WHERE l.id=$1 AND l.order_id=$2 FOR UPDATE OF l",
    )
    .bind(&input.line_id)
    .bind(order_id)
    .fetch_optional(&mut *c)
    .await?;
    let line = match line {
        Some(row) => row,
        None => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "LINE_NOT_FOUND",
                "Order line not found.",
            )
            .into())
        }
    };
    let item_type: String = line.try_get("item_type").unwrap_or_default();
    if item_type == "service" {
        return Err(invalid(
            "SERVICE_RESERVATION_FORBIDDEN",
            "Services do not reserve inventory.",
        ));
    }
    let version: i64 = order.try_get("version").unwrap_or(0);
    let state: String = order.try_get("state").unwrap_or_default();
    if version != input.expected_version
        || !matches!(state.as_str(), "confirmed" | "partially_fulfilled")
    {
        return Err(changed());
    }
    let line_id: String = line.try_get("id").unwrap_or_default();
    let product_id: String = line.try_get("product_id").unwrap_or_default();
    let warehouse_id: Option<String> = order.try_get("warehouse_id").ok().flatten();
    let qty = input.quantity_milli;
    match input.action {
        ReservationAction::Reserve => {
            let expires_at = input.expires_at;
            let within = expires_at.is_some_and(|e| {
                e > now
                    && now
                        .checked_add(RESERVATION_EXPIRY_WINDOW_MILLIS)
                        .is_some_and(|limit| e <= limit)
            });
            if !within {
                return Err(invalid(
                    "RESERVATION_EXPIRY_REQUIRED",
                    "Choose an expiry within the next 30 days.",
                ));
            }
            let remaining_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM commerce_order_lines l WHERE l.id=$1 \
                 AND l.quantity_milli-l.fulfilled_milli-COALESCE((SELECT SUM(r.quantity_milli) \
                 FROM inventory_active_reservations r WHERE r.order_line_id=l.id),0)>=$2)",
            )
            .bind(&line_id)
            .bind(qty)
            .fetch_one(&mut *c)
            .await?;
            if !remaining_ok {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RESERVATION_QUANTITY_UNAVAILABLE",
                    "The reserved quantity exceeds the unreserved order-line quantity.",
                )
                .into());
            }
            let Some(warehouse_id) = warehouse_id.as_deref() else {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ACTIVE_STOCK_REQUIRED",
                    "Choose an active warehouse and product for this reservation.",
                )
                .into());
            };
            let active_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM commerce_warehouses w \
                 JOIN commerce_products p ON p.company_id=w.company_id \
                 WHERE w.id=$1 AND p.id=$2 AND w.company_id=$3 \
                 AND w.status='active' AND p.status='active')",
            )
            .bind(warehouse_id)
            .bind(&product_id)
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
            if !active_ok {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ACTIVE_STOCK_REQUIRED",
                    "Choose an active warehouse and product for this reservation.",
                )
                .into());
            }
            let rows = sqlx::query(
                "INSERT INTO inventory_order_reservations(id,order_line_id,warehouse_id,product_id,quantity_milli,expires_at,created_by,reason,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(format!("reservation-{key}"))
            .bind(&line_id)
            .bind(warehouse_id)
            .bind(&product_id)
            .bind(qty)
            .bind(expires_at)
            .bind(actor_id)
            .bind(&input.reason)
            .bind(now)
            .execute(&mut *c)
            .await
            .map_err(|_| unavailable())?
            .rows_affected();
            if rows != 1 {
                return Err(unavailable());
            }
        }
        ReservationAction::Release => {
            let held = sqlx::query(
                "SELECT r.id,r.quantity_milli,r.consumed_milli,r.released_milli \
                 FROM inventory_order_reservations r \
                 WHERE r.order_line_id=$1 AND r.quantity_milli>r.consumed_milli+r.released_milli \
                   AND r.expires_at>$2 ORDER BY r.created_at,r.id FOR UPDATE OF r",
            )
            .bind(&line_id)
            .bind(now)
            .fetch_all(&mut *c)
            .await?;
            let mut left = qty;
            let mut plan: Vec<(String, i64)> = Vec::new();
            for row in &held {
                if left == 0 {
                    break;
                }
                let available = row.try_get::<i64, _>("quantity_milli").unwrap_or(0)
                    - row.try_get::<i64, _>("consumed_milli").unwrap_or(0)
                    - row.try_get::<i64, _>("released_milli").unwrap_or(0);
                let n = left.min(available);
                if n == 0 {
                    break;
                }
                plan.push((row.try_get::<String, _>("id").unwrap_or_default(), n));
                left -= n;
            }
            if left != 0 {
                return Err(invalid(
                    "OVER_RELEASE",
                    "Release quantity exceeds the remaining reservation.",
                ));
            }
            for (id, n) in &plan {
                let rows = sqlx::query(
                    "UPDATE inventory_order_reservations \
                     SET released_milli=released_milli+$1,release_reason=$2 WHERE id=$3",
                )
                .bind(n)
                .bind(&input.reason)
                .bind(id)
                .execute(&mut *c)
                .await
                .map_err(|_| unavailable())?
                .rows_affected();
                if rows != 1 {
                    return Err(unavailable());
                }
            }
        }
    }
    let bumped = sqlx::query(
        "UPDATE commerce_orders SET version=version+1,updated_at=$1 WHERE id=$2 AND version=$3",
    )
    .bind(now)
    .bind(order_id)
    .bind(input.expected_version)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if bumped != 1 {
        return Err(changed());
    }
    let order_branch: Option<String> = order.try_get("branch_id").ok().flatten();
    let order_department: Option<String> = order.try_get("department_id").ok().flatten();
    let result = json!({"id": order_id, "version": input.expected_version + 1});
    write_receipt(
        c,
        ReceiptWrite {
            key,
            actor_id,
            company_id,
            branch_id: order_branch.as_deref(),
            department_id: order_department.as_deref(),
            record_id: order_id,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}
