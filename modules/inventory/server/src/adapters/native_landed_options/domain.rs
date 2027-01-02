//! Pure contract for the native landed-cost options and for-order reads.
//!
//! Owns the public GET paths, the bounded identity allow-lists, the
//! purchase capability list, the retained moved-stock blocker message
//! and the exact error codes/messages of the retained TypeScript
//! chains (`adapters/inventory-landed-costs.ts` `landedCostOptions` /
//! `landedCostsForOrder` + `adapters/landed-cost-purchases.ts`).
//! No SQL, I/O or authority lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Public native GET route for the landed-cost options read.
/// Composition mounts it; the retained TypeScript presenter chain
/// stays live until the gateway owns this path.
pub const OPTIONS_PATH: &str =
    "/api/v1/holdings/{holding_slug}/landed-costs/options/{fulfillment_id}";

/// Public native GET route for the costs-on-one-order read.
pub const FOR_ORDER_PATH: &str =
    "/api/v1/holdings/{holding_slug}/landed-costs/for-order/{order_id}";

/// Purchase capabilities conjunction of the retained
/// `landedCostSourceAccess`, in retained order.
pub const LANDED_COST_CAPABILITIES: [&str; 3] = [
    "supply.advanced-inventory",
    "supply.receiving",
    "supply.stock",
];

/// Retained moved-stock blocker text of `landedCostOptions`.
pub const BLOCKER_MESSAGE: &str = "Stock has left the receiving warehouse after this receipt. \
    Use a reviewed accounting adjustment for any retrospective COGS effect.";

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

/// Retained `requirePermission` failure (`finance.read` / `finance.write`).
pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained `readable` department-scope failure.
pub fn finance_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_SCOPE_REQUIRED",
        "Use a Branch or Company Finance assignment.",
    )
}

/// Retained `current` actor-shape failure (department or missing permission).
pub fn access_changed_closed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LANDED_COST_ACCESS_CHANGED",
        "Choose a current original Finance assignment for landed cost.",
    )
}

/// Retained `current` stale-assignment failure (scope-allowed plan denied).
pub fn access_changed_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LANDED_COST_ACCESS_CHANGED",
        "The original landed-cost assignment is no longer current.",
    )
}

/// Retained `requireLandedCostPurchasedRead` history failure.
pub fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "The original advanced inventory addon or retained history is required.",
    )
}

/// Retained posted-receipt miss in `landedCostOptions`.
pub fn posted_receipt_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POSTED_PURCHASE_RECEIPT_REQUIRED",
        "Choose a posted purchase receipt in your Finance scope.",
    )
}

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(
        code,
        "Use one bounded native Inventory landed-cost options read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_LANDED_OPTIONS_UNAVAILABLE",
        "The native Inventory landed-cost options reader is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_slug_allow_lists_are_bounded() {
        for id in ["company-1", "order-1", "fulfillment.a:1", "x_y"] {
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
        assert_eq!(permission_required().code, "PERMISSION_REQUIRED");
        assert_eq!(finance_scope_required().code, "FINANCE_SCOPE_REQUIRED");
        assert_eq!(
            finance_scope_required().message,
            "Use a Branch or Company Finance assignment."
        );
        assert_eq!(access_changed_closed().code, "LANDED_COST_ACCESS_CHANGED");
        assert_eq!(
            access_changed_closed().message,
            "Choose a current original Finance assignment for landed cost."
        );
        assert_eq!(
            access_changed_stale().message,
            "The original landed-cost assignment is no longer current."
        );
        assert_eq!(package_required().code, "PACKAGE_REQUIRED");
        assert_eq!(
            package_required().message,
            "The original advanced inventory addon or retained history is required."
        );
        assert_eq!(
            posted_receipt_required().code,
            "POSTED_PURCHASE_RECEIPT_REQUIRED"
        );
        assert_eq!(
            posted_receipt_required().message,
            "Choose a posted purchase receipt in your Finance scope."
        );
        assert_eq!(posted_receipt_required().kind, FailureKind::Conflict);
        assert_eq!(
            BLOCKER_MESSAGE,
            "Stock has left the receiving warehouse after this receipt. \
             Use a reviewed accounting adjustment for any retrospective COGS effect."
        );
        assert_eq!(
            LANDED_COST_CAPABILITIES,
            [
                "supply.advanced-inventory",
                "supply.receiving",
                "supply.stock"
            ]
        );
        assert_eq!(
            OPTIONS_PATH,
            "/api/v1/holdings/{holding_slug}/landed-costs/options/{fulfillment_id}"
        );
        assert_eq!(
            FOR_ORDER_PATH,
            "/api/v1/holdings/{holding_slug}/landed-costs/for-order/{order_id}"
        );
        assert_eq!(unavailable().code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
        assert_eq!(
            unavailable().message,
            "The native Inventory landed-cost options reader is unavailable."
        );
        let invalid = invalid_request("INVENTORY_LANDED_OPTIONS_REQUEST_INVALID");
        assert_eq!(invalid.code, "INVENTORY_LANDED_OPTIONS_REQUEST_INVALID");
        assert_eq!(invalid.kind, FailureKind::InvalidInput);
        assert_eq!(
            invalid.message,
            "Use one bounded native Inventory landed-cost options read."
        );
    }
}
