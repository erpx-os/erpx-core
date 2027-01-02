//! Native Ecommerce checkout-detail domain: pure scope validation and row
//! projection for the owner-executed checkout detail read.
//!
//! The retired TypeScript `ecommerceDetail` read the checkout row through
//! the closed `ecommerceCheckoutDetailRead` plan (company scope plus
//! optional branch/department NULL predicates). The Commerce sales order
//! and the fulfillment/return links stay on their own owner reads; this
//! slice owns only the checkout row, so the reply is `{checkout}`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_ID_LEN: usize = 200;
pub const MAX_KEY_LEN: usize = 64;
pub const MAX_JSON_LEN: usize = 64 * 1024;

/// Already-authorized checkout scope. Branch/department are `None` for a
/// Company-wide assignment and become SQL NULL bind predicates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckoutDetailScope {
    pub checkout_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// One opaque owner row. The retired reader returned every selected
/// column, so projection validates shape without dropping a field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckoutRow(pub Value);

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// Validate the scope before it becomes ordered bind values.
pub fn validate_scope(scope: &CheckoutDetailScope) -> Result<(), BusinessError> {
    if !valid_id(&scope.checkout_id)
        || !valid_id(&scope.company_id)
        || !scope.branch_id.as_deref().map(valid_id).unwrap_or(true)
        || !scope.department_id.as_deref().map(valid_id).unwrap_or(true)
    {
        return Err(invalid(
            "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID",
            "Use one bounded Ecommerce checkout scope.",
        ));
    }
    Ok(())
}

/// Refuse drifted or oversized rows instead of emitting a partial payload.
pub fn project(row: &Value, checkout_id: &str) -> Result<CheckoutRow, BusinessError> {
    let bad = || {
        invalid(
            "ECOMMERCE_CHECKOUT_DETAIL_RESPONSE_INVALID",
            "The native Ecommerce checkout detail returned an invalid row.",
        )
    };
    let object = row.as_object().ok_or_else(bad)?;
    if object.len() > MAX_KEY_LEN
        || object.get("id").and_then(Value::as_str) != Some(checkout_id)
        || !object
            .get("cart_id")
            .is_some_and(|value| value.as_str().is_some_and(valid_id))
        || !object
            .get("sales_order_id")
            .is_some_and(|value| value.as_str().is_some_and(valid_id))
        || object.keys().any(|key| key.chars().count() > MAX_KEY_LEN)
        || object
            .values()
            .any(|item| !matches!(item, Value::String(_) | Value::Number(_) | Value::Null))
        || serde_json::to_string(object).is_ok_and(|text| text.chars().count() > MAX_JSON_LEN)
    {
        return Err(bad());
    }
    Ok(CheckoutRow(Value::Object(object.clone())))
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CHECKOUT_NOT_FOUND",
        "Checkout not found.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE",
        "The native Ecommerce checkout detail service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> CheckoutDetailScope {
        CheckoutDetailScope {
            checkout_id: "checkout-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
        }
    }

    fn row() -> Value {
        json!({
            "id": "checkout-1",
            "cart_id": "cart-1",
            "sales_order_id": "order-ecommerce-order-cart-1",
            "status": "submitted",
            "version": 1,
            "channel_id": "channel-1",
            "party_id": "party-1",
            "warehouse_id": "warehouse-1",
            "branch_id": "branch-1",
            "department_id": null,
            "number": "SO-1",
            "order_state": "submitted",
            "created_at": 42,
            "updated_at": 43,
        })
    }

    #[test]
    fn scope_validation_is_bounded() {
        assert!(validate_scope(&scope()).is_ok());
        for bad in [
            CheckoutDetailScope {
                checkout_id: String::new(),
                ..scope()
            },
            CheckoutDetailScope {
                checkout_id: "bad id".to_owned(),
                ..scope()
            },
            CheckoutDetailScope {
                company_id: String::new(),
                ..scope()
            },
            CheckoutDetailScope {
                branch_id: Some("bad id".to_owned()),
                ..scope()
            },
            CheckoutDetailScope {
                department_id: Some(String::new()),
                ..scope()
            },
            CheckoutDetailScope {
                checkout_id: "x".repeat(MAX_ID_LEN + 1),
                ..scope()
            },
        ] {
            assert_eq!(
                validate_scope(&bad).unwrap_err().code,
                "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID"
            );
        }
    }

    #[test]
    fn projection_keeps_every_column_and_refuses_drift() {
        let projected = project(&row(), "checkout-1").unwrap();
        let object = projected.0.as_object().unwrap();
        assert_eq!(object.len(), 14);
        assert_eq!(object["order_state"], json!("submitted"));

        let mut wrong_id = row();
        wrong_id["id"] = json!("checkout-2");
        assert_eq!(
            project(&wrong_id, "checkout-1").unwrap_err().code,
            "ECOMMERCE_CHECKOUT_DETAIL_RESPONSE_INVALID"
        );

        let mut nested = row();
        nested["unexpected"] = json!(true);
        assert_eq!(
            project(&nested, "checkout-1").unwrap_err().code,
            "ECOMMERCE_CHECKOUT_DETAIL_RESPONSE_INVALID"
        );

        let missing = json!({"id": "checkout-1"});
        assert_eq!(
            project(&missing, "checkout-1").unwrap_err().code,
            "ECOMMERCE_CHECKOUT_DETAIL_RESPONSE_INVALID"
        );

        // A checkout row with an empty/missing cart is refused whole,
        // never emitted as a partial detail payload.
        let mut empty_cart = row();
        empty_cart["cart_id"] = json!("");
        assert_eq!(
            project(&empty_cart, "checkout-1").unwrap_err().code,
            "ECOMMERCE_CHECKOUT_DETAIL_RESPONSE_INVALID"
        );
    }

    #[test]
    fn named_errors_keep_the_retired_codes() {
        assert_eq!(not_found().code, "CHECKOUT_NOT_FOUND");
        assert_eq!(not_found().kind, FailureKind::NotFound);
        assert_eq!(unavailable().code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
    }
}
