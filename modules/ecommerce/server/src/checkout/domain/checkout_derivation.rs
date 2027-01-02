//! Pure checkout derivation for the exact-path `POST /ecommerce` port.
//!
//! Mirrors the retained TS application (`application/commerce.ts`):
//! checkout creation derives the Commerce sales-order input (create +
//! submit keys) from the locked cart row and its lines; checkout actions
//! derive the approve/reserve sequence, the fulfillment link values and
//! the Commerce return request. Composition executes the Commerce calls
//! and the cart-owner writes in one serializable unit; this module owns
//! only the facts, so the derivation is testable without a database.
use crate::cart::domain::cart::{ValidatedFulfillmentLink, require_non_empty_cart};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Locked cart row facts the derivation scopes the sales order by.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CartCheckout {
    pub cart_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub status: String,
    pub version: i64,
}

/// One cart line as read for checkout creation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CartLine {
    pub product_id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
}

/// Derived checkout-create facts: the `ecommerce.checkout` record id, the
/// Commerce create/submit idempotency keys, the cart-row scope and the
/// sales-order input in the retained `saveOrder` shape.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckoutCreateDerivation {
    pub checkout_id: String,
    pub order_key: String,
    pub submit_key: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub order_input: Value,
}

/// TS `minorToDecimal(value, scale)`: grouped decimal string of a minor
/// integer amount ("123.450" for 123450 milli). Scale 0 keeps the TS
/// trailing ".0" fraction.
pub fn minor_to_decimal(value: i64, scale: u32) -> String {
    let negative = value < 0;
    let absolute = i128::from(value).unsigned_abs();
    let base = 10_u128.pow(scale);
    let whole = absolute / base;
    let fraction = absolute % base;
    let sign = if negative { "-" } else { "" };
    if scale == 0 {
        return format!("{sign}{whole}.0");
    }
    format!("{sign}{whole}.{fraction:0width$}", width = scale as usize)
}

fn cart_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "Cart changed or was checked out.",
    )
}

/// Derive checkout creation exactly as TS `checkoutCart`: the open-cart /
/// version guard runs before the empty-cart refusal, and the sales order
/// is scoped by the cart row's branch/department.
pub fn derive_checkout_create(
    cart: &CartCheckout,
    lines: &[CartLine],
    expected_version: i64,
    order_date: &str,
    due_date: &str,
) -> Result<CheckoutCreateDerivation, BusinessError> {
    if cart.status != "open" || cart.version != expected_version {
        return Err(cart_conflict());
    }
    require_non_empty_cart(lines.len())?;
    let order_lines = lines
        .iter()
        .map(|line| {
            json!({
                "productId": line.product_id,
                "quantity": minor_to_decimal(line.quantity_milli, 3),
                "price": minor_to_decimal(line.price_minor, 2),
                "taxBps": 0,
            })
        })
        .collect::<Vec<Value>>();
    Ok(CheckoutCreateDerivation {
        checkout_id: format!("ecommerce-checkout-{}", cart.cart_id),
        order_key: format!("ecommerce-order-{}", cart.cart_id),
        submit_key: format!("ecommerce-submit-{}", cart.cart_id),
        branch_id: cart.branch_id.clone(),
        department_id: cart.department_id.clone(),
        order_input: json!({
            "kind": "sales",
            "partyId": cart.party_id,
            "warehouseId": cart.warehouse_id,
            "orderDate": order_date,
            "dueDate": due_date,
            "note": format!("E-commerce cart {}", cart.cart_id),
            "lines": order_lines,
        }),
    })
}

/// Guard shared by every checkout action: the locked checkout version must
/// equal the caller's expected version (TS 409 `ECOMMERCE_SOURCE_CHANGED`).
pub fn require_checkout_version(
    checkout_version: i64,
    expected_version: i64,
) -> Result<(), BusinessError> {
    if checkout_version != expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ECOMMERCE_SOURCE_CHANGED",
            "Reload the checkout before performing this action.",
        ));
    }
    Ok(())
}

/// One Commerce order line as read back after the approve transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrderLine {
    pub line_id: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
}

/// One derived `changeOrderReservation` request in sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct ReserveRequest {
    pub line_id: String,
    pub key: String,
    pub input: Value,
}

/// Derived `approve-order` facts: the approve transition (against the
/// locked checkout's current order version), one reserve per order line
/// with incrementing expected versions, and the final order version the
/// `checkout.confirm` write binds.
#[derive(Clone, Debug, PartialEq)]
pub struct ApproveDerivation {
    pub approve_key: String,
    pub approve_expected_version: i64,
    pub reserves: Vec<ReserveRequest>,
    pub final_order_version: i64,
}

/// Mirror TS `approve-order`: submitted checkouts only; each line reserves
/// its remaining quantity, expiring at the caller's `expiresAt` or
/// `now + 86_400_000`.
#[allow(clippy::too_many_arguments)]
pub fn derive_approve(
    key: &str,
    reason: &str,
    expires_at: Option<i64>,
    now: i64,
    checkout_status: &str,
    current_order_version: i64,
    readback_version: i64,
    lines: &[OrderLine],
) -> Result<ApproveDerivation, BusinessError> {
    if checkout_status != "submitted" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ECOMMERCE_SOURCE_CHANGED",
            "Only a submitted checkout can be approved.",
        ));
    }
    let expires = expires_at.unwrap_or_else(|| now.saturating_add(86_400_000));
    let mut order_version = readback_version;
    let mut reserves = Vec::with_capacity(lines.len());
    for line in lines {
        reserves.push(ReserveRequest {
            line_id: line.line_id.clone(),
            key: format!("{key}:reserve:{}", line.line_id),
            input: json!({
                "action": "reserve",
                "expectedVersion": order_version,
                "lineId": line.line_id,
                "quantity": minor_to_decimal(line.quantity_milli - line.fulfilled_milli, 3),
                "expiresAt": expires,
                "reason": reason,
            }),
        });
        order_version += 1;
    }
    Ok(ApproveDerivation {
        approve_key: format!("{key}:approve"),
        approve_expected_version: current_order_version,
        reserves,
        final_order_version: order_version,
    })
}

/// Mirror TS `syncFulfillment` link values: one
/// `ecommerce-fulfillment-{fulfillmentId}` link per current fulfillment,
/// stamped with the read order version/state and `now`.
pub fn derive_fulfillment_links(
    fulfillment_ids: &[String],
    order_version: i64,
    order_state: &str,
    now: i64,
) -> Vec<ValidatedFulfillmentLink> {
    fulfillment_ids
        .iter()
        .map(|fulfillment_id| ValidatedFulfillmentLink {
            id: format!("ecommerce-fulfillment-{fulfillment_id}"),
            fulfillment_id: fulfillment_id.clone(),
            order_version,
            status: order_state.to_owned(),
            created_at: now,
        })
        .collect()
}

/// Derived Commerce return request for `request-return`, keyed
/// `{key}:return`. Presence mirrors the TS guard (any missing detail,
/// including a zero fulfillment version, is 422 `RETURN_DETAIL_REQUIRED`).
#[derive(Clone, Debug, PartialEq)]
pub struct ReturnRequestDerivation {
    pub key: String,
    pub input: Value,
}

pub fn derive_return_request(
    key: &str,
    reason: &str,
    fulfillment_id: Option<&str>,
    fulfillment_version: Option<i64>,
    date: Option<&str>,
    lines: Option<&Value>,
) -> Result<ReturnRequestDerivation, BusinessError> {
    let (_fulfillment_id, fulfillment_version, date, lines) = match (
        fulfillment_id.filter(|value| !value.is_empty()),
        fulfillment_version.filter(|value| *value > 0),
        date.filter(|value| !value.is_empty()),
        lines,
    ) {
        (Some(fulfillment_id), Some(fulfillment_version), Some(date), Some(lines)) => {
            (fulfillment_id, fulfillment_version, date, lines)
        }
        _ => {
            return Err(BusinessError::invalid(
                "RETURN_DETAIL_REQUIRED",
                "Fulfillment, version, date and lines are required.",
            ));
        }
    };
    Ok(ReturnRequestDerivation {
        key: format!("{key}:return"),
        input: json!({
            "expectedVersion": fulfillment_version,
            "date": date,
            "reason": reason,
            "lines": lines,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cart(status: &str, version: i64) -> CartCheckout {
        CartCheckout {
            cart_id: "cart-1".into(),
            party_id: "party-1".into(),
            warehouse_id: "warehouse-1".into(),
            branch_id: "branch".into(),
            department_id: Some("department".into()),
            status: status.into(),
            version,
        }
    }

    fn lines() -> Vec<CartLine> {
        vec![
            CartLine {
                product_id: "product-1".into(),
                quantity_milli: 12_500,
                price_minor: 1999,
            },
            CartLine {
                product_id: "product-2".into(),
                quantity_milli: 1000,
                price_minor: 500,
            },
        ]
    }

    #[test]
    fn minor_decimals_mirror_ts_including_padding_and_sign() {
        assert_eq!(minor_to_decimal(12_500, 3), "12.500");
        assert_eq!(minor_to_decimal(1999, 2), "19.99");
        assert_eq!(minor_to_decimal(1000, 3), "1.000");
        assert_eq!(minor_to_decimal(5, 2), "0.05");
        assert_eq!(minor_to_decimal(-250, 2), "-2.50");
        assert_eq!(minor_to_decimal(0, 3), "0.000");
        assert_eq!(minor_to_decimal(7, 0), "7.0");
    }

    #[test]
    fn create_derivation_carries_keys_scope_and_order_input() {
        let derived =
            derive_checkout_create(&cart("open", 3), &lines(), 3, "2026-11-20", "2026-11-27")
                .unwrap();
        assert_eq!(derived.checkout_id, "ecommerce-checkout-cart-1");
        assert_eq!(derived.order_key, "ecommerce-order-cart-1");
        assert_eq!(derived.submit_key, "ecommerce-submit-cart-1");
        assert_eq!(derived.branch_id, "branch");
        assert_eq!(derived.department_id.as_deref(), Some("department"));
        assert_eq!(
            derived.order_input,
            json!({
                "kind": "sales",
                "partyId": "party-1",
                "warehouseId": "warehouse-1",
                "orderDate": "2026-11-20",
                "dueDate": "2026-11-27",
                "note": "E-commerce cart cart-1",
                "lines": [
                    {"productId": "product-1", "quantity": "12.500", "price": "19.99", "taxBps": 0},
                    {"productId": "product-2", "quantity": "1.000", "price": "5.00", "taxBps": 0},
                ],
            })
        );
    }

    #[test]
    fn create_guards_run_conflict_before_empty_cart() {
        let changed =
            derive_checkout_create(&cart("open", 2), &lines(), 3, "2026-11-20", "2026-11-27")
                .unwrap_err();
        assert_eq!(changed.code, "CONFLICT");
        assert_eq!(changed.kind, FailureKind::Conflict);
        let closed =
            derive_checkout_create(&cart("checked_out", 3), &[], 3, "2026-11-20", "2026-11-27")
                .unwrap_err();
        assert_eq!(closed.code, "CONFLICT");
        let empty = derive_checkout_create(&cart("open", 3), &[], 3, "2026-11-20", "2026-11-27")
            .unwrap_err();
        assert_eq!(empty.code, "EMPTY_CART");
        assert_eq!(empty.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn checkout_version_guard_mirrors_ts_conflict() {
        assert!(require_checkout_version(4, 4).is_ok());
        let error = require_checkout_version(4, 3).unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_SOURCE_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn approve_derivation_reserves_remaining_quantities_in_sequence() {
        let order_lines = vec![
            OrderLine {
                line_id: "line-1".into(),
                quantity_milli: 5000,
                fulfilled_milli: 2000,
            },
            OrderLine {
                line_id: "line-2".into(),
                quantity_milli: 1000,
                fulfilled_milli: 1000,
            },
        ];
        let derived = derive_approve(
            "approve-key",
            "Confirmed",
            None,
            1000,
            "submitted",
            2,
            3,
            &order_lines,
        )
        .unwrap();
        assert_eq!(derived.approve_key, "approve-key:approve");
        assert_eq!(derived.approve_expected_version, 2);
        assert_eq!(derived.reserves.len(), 2);
        assert_eq!(derived.reserves[0].line_id, "line-1");
        assert_eq!(derived.reserves[0].key, "approve-key:reserve:line-1");
        assert_eq!(
            derived.reserves[0].input,
            json!({
                "action": "reserve",
                "expectedVersion": 3,
                "lineId": "line-1",
                "quantity": "3.000",
                "expiresAt": 1000 + 86_400_000,
                "reason": "Confirmed",
            })
        );
        assert_eq!(derived.reserves[1].input["expectedVersion"], json!(4));
        assert_eq!(derived.reserves[1].input["quantity"], json!("0.000"));
        assert_eq!(derived.final_order_version, 5);
    }

    #[test]
    fn approve_requires_submitted_status_and_uses_caller_expiry() {
        let refused = derive_approve("k", "r", Some(9), 1000, "confirmed", 2, 3, &[]).unwrap_err();
        assert_eq!(refused.code, "ECOMMERCE_SOURCE_CHANGED");
        let derived = derive_approve(
            "k",
            "r",
            Some(9),
            1000,
            "submitted",
            2,
            3,
            &[OrderLine {
                line_id: "line-1".into(),
                quantity_milli: 1000,
                fulfilled_milli: 0,
            }],
        )
        .unwrap();
        assert_eq!(derived.reserves[0].input["expiresAt"], json!(9));
        assert_eq!(derived.final_order_version, 4);
    }

    #[test]
    fn fulfillment_links_carry_order_version_state_and_now() {
        let links = derive_fulfillment_links(
            &["fulfillment-1".into(), "fulfillment-2".into()],
            6,
            "partially_fulfilled",
            555,
        );
        assert_eq!(
            links,
            vec![
                ValidatedFulfillmentLink {
                    id: "ecommerce-fulfillment-fulfillment-1".into(),
                    fulfillment_id: "fulfillment-1".into(),
                    order_version: 6,
                    status: "partially_fulfilled".into(),
                    created_at: 555,
                },
                ValidatedFulfillmentLink {
                    id: "ecommerce-fulfillment-fulfillment-2".into(),
                    fulfillment_id: "fulfillment-2".into(),
                    order_version: 6,
                    status: "partially_fulfilled".into(),
                    created_at: 555,
                },
            ]
        );
        assert!(derive_fulfillment_links(&[], 6, "fulfilled", 555).is_empty());
    }

    #[test]
    fn return_derivation_requires_every_detail() {
        let lines = json!([{"lineId": "line-1", "quantity": "1.000"}]);
        let derived = derive_return_request(
            "return-key",
            "Damaged",
            Some("fulfillment-1"),
            Some(2),
            Some("2026-11-21"),
            Some(&lines),
        )
        .unwrap();
        assert_eq!(derived.key, "return-key:return");
        assert_eq!(
            derived.input,
            json!({
                "expectedVersion": 2,
                "date": "2026-11-21",
                "reason": "Damaged",
                "lines": [{"lineId": "line-1", "quantity": "1.000"}],
            })
        );
        for missing in [
            derive_return_request("k", "r", None, Some(2), Some("2026-11-21"), Some(&lines)),
            derive_return_request(
                "k",
                "r",
                Some("f"),
                Some(0),
                Some("2026-11-21"),
                Some(&lines),
            ),
            derive_return_request("k", "r", Some("f"), Some(2), None, Some(&lines)),
            derive_return_request("k", "r", Some("f"), Some(2), Some("2026-11-21"), None),
        ] {
            let error = missing.unwrap_err();
            assert_eq!(error.code, "RETURN_DETAIL_REQUIRED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }
}
