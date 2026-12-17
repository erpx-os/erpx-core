//! Pure contract for the native service-spares GET read.
//!
//! Owns the public GET path, the bounded identity allow-lists and the
//! exact error codes/messages of the retained TypeScript chain
//! (`adapters/inventory-consumption.ts` `availableServiceSpares` →
//! `application/consumption.ts` `readAvailableServiceSpares`, which
//! carries no permission or scope gate of its own: the retained
//! caller in Maintenance gates parts reads before invoking it).
//! No SQL, I/O or authority lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Public native GET route. Composition mounts it; the retained
/// TypeScript selector stays live until the gateway owns this path.
/// No TypeScript HTTP route existed for this read (the retained
/// caller invokes it in-process), so the path follows the native
/// resource convention of the landed-cost options slice.
pub const LIST_PATH: &str = "/api/v1/holdings/{holding_slug}/inventory/service-spares/{branch_id}";

/// Identities are bounded wire scalars, never SQL text (same allow-list
/// as the native reorder reads slice).
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(
        code,
        "Use one bounded native Inventory service spares read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_SERVICE_SPARES_UNAVAILABLE",
        "The native Inventory service spares reader is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_slug_allow_lists_are_bounded() {
        for id in ["company-1", "branch-1", "warehouse.a:1", "x_y"] {
            assert!(valid_id(id));
        }
        let long = "x".repeat(201);
        for id in ["", long.as_str(), "a b", "a'b", "a;drop"] {
            assert!(!valid_id(id));
        }
        assert!(valid_slug("acme"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("a/b"));
    }

    #[test]
    fn retained_error_codes_and_messages_are_exact() {
        let error = invalid_request("INVENTORY_SERVICE_SPARES_REQUEST_INVALID");
        assert_eq!(error.code, "INVENTORY_SERVICE_SPARES_REQUEST_INVALID");
        assert_eq!(
            error.message,
            "Use one bounded native Inventory service spares read."
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(unavailable().code, "INVENTORY_SERVICE_SPARES_UNAVAILABLE");
        assert_eq!(
            unavailable().message,
            "The native Inventory service spares reader is unavailable."
        );
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
        assert_eq!(
            LIST_PATH,
            "/api/v1/holdings/{holding_slug}/inventory/service-spares/{branch_id}"
        );
    }
}
