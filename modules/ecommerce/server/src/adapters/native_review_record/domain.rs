//! Native Ecommerce review-record domain: pure scope validation and row
//! projection for the owner-executed channel/listing review reads.
//!
//! The retired TypeScript `changeEcommerce` review path read the record
//! through the closed r3 plans `ecommerceChannelReviewRead` /
//! `ecommerceListingReviewRead` (record id plus Company), then kept the
//! retained `ECOMMERCE_RECORD_NOT_FOUND` failure when the row was absent.
//! This slice owns only that pre-read; the review commit keeps its own
//! native write.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_ID_LEN: usize = 200;
pub const MAX_KEY_LEN: usize = 64;
pub const MAX_JSON_LEN: usize = 64 * 1024;

/// Closed record discriminator. No other kind ever reaches a statement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewKind {
    Channel,
    Listing,
}

impl ReviewKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "channel" => Some(Self::Channel),
            "listing" => Some(Self::Listing),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Listing => "listing",
        }
    }
}

/// Already-authorized review scope: one record under one Company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewRecordScope {
    pub kind: ReviewKind,
    pub record_id: String,
    pub company_id: String,
}

/// One opaque owner row. The retired reader returned every selected
/// column, so projection validates shape without dropping a field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewRow(pub Value);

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
pub fn validate_scope(scope: &ReviewRecordScope) -> Result<(), BusinessError> {
    if !valid_id(&scope.record_id) || !valid_id(&scope.company_id) {
        return Err(invalid(
            "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID",
            "Use one bounded Ecommerce review record scope.",
        ));
    }
    Ok(())
}

/// Refuse drifted or oversized rows instead of emitting a partial payload.
pub fn project(row: &Value, scope: &ReviewRecordScope) -> Result<ReviewRow, BusinessError> {
    let bad = || {
        invalid(
            "ECOMMERCE_REVIEW_RECORD_RESPONSE_INVALID",
            "The native Ecommerce review record returned an invalid row.",
        )
    };
    let object = row.as_object().ok_or_else(bad)?;
    if object.len() > MAX_KEY_LEN
        || object.get("id").and_then(Value::as_str) != Some(scope.record_id.as_str())
        || object.get("company_id").and_then(Value::as_str) != Some(scope.company_id.as_str())
        || !object
            .get("status")
            .is_some_and(|value| value.as_str().is_some_and(valid_id))
        || object.keys().any(|key| key.chars().count() > MAX_KEY_LEN)
        || object
            .values()
            .any(|item| !matches!(item, Value::String(_) | Value::Number(_) | Value::Null))
        || serde_json::to_string(object).is_ok_and(|text| text.chars().count() > MAX_JSON_LEN)
    {
        return Err(bad());
    }
    Ok(ReviewRow(Value::Object(object.clone())))
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ECOMMERCE_RECORD_NOT_FOUND",
        "Record not found.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_REVIEW_RECORD_UNAVAILABLE",
        "The native Ecommerce review record service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> ReviewRecordScope {
        ReviewRecordScope {
            kind: ReviewKind::Channel,
            record_id: "channel-1".to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    fn channel_row() -> Value {
        json!({
            "id": "channel-1",
            "company_id": "company-1",
            "name": "Web store",
            "channel_type": "online",
            "configuration_json": "{}",
            "status": "pending_review",
            "created_by": "user-1",
            "reviewed_by": null,
            "version": 1,
            "created_at": 42,
            "updated_at": 43,
        })
    }

    fn listing_row() -> Value {
        json!({
            "id": "listing-1",
            "channel_id": "channel-1",
            "product_id": "product-1",
            "title": "Widget",
            "currency": "USD",
            "price_minor": 1299,
            "status": "draft",
            "created_by": "user-1",
            "reviewed_by": null,
            "version": 2,
            "created_at": 42,
            "updated_at": 43,
            "company_id": "company-1",
        })
    }

    #[test]
    fn kind_discriminator_is_closed() {
        assert_eq!(ReviewKind::parse("channel"), Some(ReviewKind::Channel));
        assert_eq!(ReviewKind::parse("listing"), Some(ReviewKind::Listing));
        assert_eq!(ReviewKind::Channel.as_str(), "channel");
        assert_eq!(ReviewKind::Listing.as_str(), "listing");
        for bad in ["", "checkout", "cart", "Channel", "channels", "channel "] {
            assert_eq!(ReviewKind::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn scope_validation_is_bounded() {
        assert!(validate_scope(&scope()).is_ok());
        for bad in [
            ReviewRecordScope {
                record_id: String::new(),
                ..scope()
            },
            ReviewRecordScope {
                record_id: "bad id".to_owned(),
                ..scope()
            },
            ReviewRecordScope {
                company_id: String::new(),
                ..scope()
            },
            ReviewRecordScope {
                company_id: "bad id".to_owned(),
                ..scope()
            },
            ReviewRecordScope {
                record_id: "x".repeat(MAX_ID_LEN + 1),
                ..scope()
            },
        ] {
            assert_eq!(
                validate_scope(&bad).unwrap_err().code,
                "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID"
            );
        }
    }

    #[test]
    fn projection_keeps_every_column_and_refuses_drift() {
        let projected = project(&channel_row(), &scope()).unwrap();
        let object = projected.0.as_object().unwrap();
        assert_eq!(object.len(), 11);
        assert_eq!(object["status"], json!("pending_review"));

        let listing_scope = ReviewRecordScope {
            kind: ReviewKind::Listing,
            record_id: "listing-1".to_owned(),
            ..scope()
        };
        let projected = project(&listing_row(), &listing_scope).unwrap();
        assert_eq!(projected.0.as_object().unwrap().len(), 13);
        assert_eq!(projected.0["price_minor"], json!(1299));

        let mut wrong_id = channel_row();
        wrong_id["id"] = json!("channel-2");
        assert_eq!(
            project(&wrong_id, &scope()).unwrap_err().code,
            "ECOMMERCE_REVIEW_RECORD_RESPONSE_INVALID"
        );

        let mut wrong_company = channel_row();
        wrong_company["company_id"] = json!("company-2");
        assert_eq!(
            project(&wrong_company, &scope()).unwrap_err().code,
            "ECOMMERCE_REVIEW_RECORD_RESPONSE_INVALID"
        );

        let mut nested = channel_row();
        nested["unexpected"] = json!(true);
        assert_eq!(
            project(&nested, &scope()).unwrap_err().code,
            "ECOMMERCE_REVIEW_RECORD_RESPONSE_INVALID"
        );

        let missing = json!({"id": "channel-1", "company_id": "company-1"});
        assert_eq!(
            project(&missing, &scope()).unwrap_err().code,
            "ECOMMERCE_REVIEW_RECORD_RESPONSE_INVALID"
        );
    }

    #[test]
    fn named_errors_keep_the_retired_codes() {
        assert_eq!(not_found().code, "ECOMMERCE_RECORD_NOT_FOUND");
        assert_eq!(not_found().kind, FailureKind::NotFound);
        assert_eq!(unavailable().code, "ECOMMERCE_REVIEW_RECORD_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
    }
}
