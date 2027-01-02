//! Native Ecommerce listing-detail domain: pure scope validation and row
//! projection for the owner-executed listing detail read.
//!
//! The retired TypeScript repository `listing` read the listing row through
//! the closed r3 plan `ecommerceListingRead` (listing id plus Company, with
//! the channel status aliased `channel_status`), then the retained
//! `ECOMMERCE_SOURCE_NOT_FOUND` failure fired when the row was absent. This
//! slice owns only that read; the cart-line write keeps its own native guard.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_ID_LEN: usize = 200;
pub const MAX_KEY_LEN: usize = 64;
pub const MAX_JSON_LEN: usize = 64 * 1024;

/// Already-authorized listing scope: one listing under one Company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListingDetailScope {
    pub listing_id: String,
    pub company_id: String,
}

/// One opaque owner row. The retired reader returned every selected
/// column, so projection validates shape without dropping a field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListingRow(pub Value);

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
pub fn validate_scope(scope: &ListingDetailScope) -> Result<(), BusinessError> {
    if !valid_id(&scope.listing_id) || !valid_id(&scope.company_id) {
        return Err(invalid(
            "ECOMMERCE_LISTING_DETAIL_REQUEST_INVALID",
            "Use one bounded Ecommerce listing scope.",
        ));
    }
    Ok(())
}

/// Refuse drifted or oversized rows instead of emitting a partial payload.
pub fn project(row: &Value, scope: &ListingDetailScope) -> Result<ListingRow, BusinessError> {
    let bad = || {
        invalid(
            "ECOMMERCE_LISTING_DETAIL_RESPONSE_INVALID",
            "The native Ecommerce listing detail returned an invalid row.",
        )
    };
    let object = row.as_object().ok_or_else(bad)?;
    if object.len() > MAX_KEY_LEN
        || object.get("id").and_then(Value::as_str) != Some(scope.listing_id.as_str())
        || object.get("company_id").and_then(Value::as_str) != Some(scope.company_id.as_str())
        || !object
            .get("status")
            .is_some_and(|value| value.as_str().is_some_and(valid_id))
        || !object
            .get("channel_status")
            .is_some_and(|value| value.as_str().is_some_and(valid_id))
        || object.keys().any(|key| key.chars().count() > MAX_KEY_LEN)
        || object
            .values()
            .any(|item| !matches!(item, Value::String(_) | Value::Number(_) | Value::Null))
        || serde_json::to_string(object).is_ok_and(|text| text.chars().count() > MAX_JSON_LEN)
    {
        return Err(bad());
    }
    Ok(ListingRow(Value::Object(object.clone())))
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ECOMMERCE_SOURCE_NOT_FOUND",
        "Cart or listing not found.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_LISTING_DETAIL_UNAVAILABLE",
        "The native Ecommerce listing detail service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> ListingDetailScope {
        ListingDetailScope {
            listing_id: "listing-1".to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    fn row() -> Value {
        json!({
            "id": "listing-1",
            "channel_id": "channel-1",
            "product_id": "product-1",
            "title": "Widget",
            "currency": "USD",
            "price_minor": 1299,
            "status": "published",
            "created_by": "user-1",
            "reviewed_by": null,
            "version": 2,
            "created_at": 42,
            "updated_at": 43,
            "company_id": "company-1",
            "channel_status": "active",
        })
    }

    #[test]
    fn scope_validation_is_bounded() {
        assert!(validate_scope(&scope()).is_ok());
        for bad in [
            ListingDetailScope {
                listing_id: String::new(),
                ..scope()
            },
            ListingDetailScope {
                listing_id: "bad id".to_owned(),
                ..scope()
            },
            ListingDetailScope {
                company_id: String::new(),
                ..scope()
            },
            ListingDetailScope {
                company_id: "bad id".to_owned(),
                ..scope()
            },
            ListingDetailScope {
                listing_id: "x".repeat(MAX_ID_LEN + 1),
                ..scope()
            },
        ] {
            assert_eq!(
                validate_scope(&bad).unwrap_err().code,
                "ECOMMERCE_LISTING_DETAIL_REQUEST_INVALID"
            );
        }
    }

    #[test]
    fn projection_keeps_every_column_and_refuses_drift() {
        let projected = project(&row(), &scope()).unwrap();
        let object = projected.0.as_object().unwrap();
        assert_eq!(object.len(), 14);
        assert_eq!(object["channel_status"], json!("active"));
        assert_eq!(object["status"], json!("published"));

        let mut wrong_id = row();
        wrong_id["id"] = json!("listing-2");
        assert_eq!(
            project(&wrong_id, &scope()).unwrap_err().code,
            "ECOMMERCE_LISTING_DETAIL_RESPONSE_INVALID"
        );

        let mut wrong_company = row();
        wrong_company["company_id"] = json!("company-2");
        assert_eq!(
            project(&wrong_company, &scope()).unwrap_err().code,
            "ECOMMERCE_LISTING_DETAIL_RESPONSE_INVALID"
        );

        let mut nested = row();
        nested["unexpected"] = json!(true);
        assert_eq!(
            project(&nested, &scope()).unwrap_err().code,
            "ECOMMERCE_LISTING_DETAIL_RESPONSE_INVALID"
        );

        let missing = json!({"id": "listing-1", "company_id": "company-1"});
        assert_eq!(
            project(&missing, &scope()).unwrap_err().code,
            "ECOMMERCE_LISTING_DETAIL_RESPONSE_INVALID"
        );
    }

    #[test]
    fn named_errors_keep_the_retired_codes() {
        assert_eq!(not_found().code, "ECOMMERCE_SOURCE_NOT_FOUND");
        assert_eq!(not_found().kind, FailureKind::NotFound);
        assert_eq!(unavailable().code, "ECOMMERCE_LISTING_DETAIL_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
    }
}
