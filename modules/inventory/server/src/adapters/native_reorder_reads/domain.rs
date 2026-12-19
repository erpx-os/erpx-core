//! Pure contract for the native inventory reorder-policy list read.
//!
//! Owns the public GET path, the bounded identity allow-lists and the
//! exact error codes/messages of the retained TypeScript chain
//! (`adapters/inventory-reorder-policies.ts`
//! `listInventoryReorderPolicies`: `inventory.read` permission, then
//! no department scope). No SQL, I/O or authority lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Public native GET route. Composition mounts it; the retained
/// TypeScript commerce catch-all route stays live until the gateway
/// owns this path.
pub const LIST_PATH: &str = "/api/v1/holdings/{holding_slug}/commerce/reorder-policies";

/// Identities are bounded wire scalars, never SQL text (same allow-list
/// as the native landed-cost detail slice).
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

/// Retained permission failure: `hasPermission(actor, "inventory.read")`
/// is false.
pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_FORBIDDEN",
        "The current role cannot read inventory reorder policies.",
    )
}

/// Retained department-scope failure.
pub fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_SCOPE_REQUIRED",
        "Use a Company or Branch inventory assignment.",
    )
}

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use one bounded native Inventory reorder read.")
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_REORDER_READ_UNAVAILABLE",
        "The native Inventory reorder reader is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_slug_allow_lists_are_bounded() {
        for id in ["company-1", "branch-1", "policy.a:1", "x_y"] {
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
        assert_eq!(forbidden().code, "INVENTORY_FORBIDDEN");
        assert_eq!(
            forbidden().message,
            "The current role cannot read inventory reorder policies."
        );
        assert_eq!(forbidden().kind, FailureKind::Forbidden);
        assert_eq!(scope_required().code, "INVENTORY_SCOPE_REQUIRED");
        assert_eq!(
            scope_required().message,
            "Use a Company or Branch inventory assignment."
        );
        assert_eq!(scope_required().kind, FailureKind::Forbidden);
        assert_eq!(
            LIST_PATH,
            "/api/v1/holdings/{holding_slug}/commerce/reorder-policies"
        );
    }
}
