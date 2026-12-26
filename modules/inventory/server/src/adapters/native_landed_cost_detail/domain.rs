//! Pure contract for the native landed-cost detail read.
//!
//! Owns the public GET path, the bounded identity allow-lists, the purchase
//! capability list and the exact error codes/messages of the retained
//! TypeScript `landedCostDetail` chain (`adapters/inventory-landed-costs.ts`
//! + `adapters/landed-cost-purchases.ts`). No SQL, I/O or authority lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Public native GET route. Composition mounts it; the retained TypeScript
/// catch-all route stays live until the gateway owns this path.
pub const READ_PATH: &str = "/api/v1/holdings/{holding_slug}/landed-costs/{id}";

/// Purchase capabilities conjunction of the retained
/// `landedCostSourceAccess`, in retained order.
pub const LANDED_COST_CAPABILITIES: [&str; 3] = [
    "supply.advanced-inventory",
    "supply.receiving",
    "supply.stock",
];

/// Identities are bounded wire scalars, never SQL text (same allow-list as
/// the native transfer-detail slice).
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

/// Retained `requirePermission(actor, "finance.read")` failure.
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

/// Retained `source` witness failure inside `requireLandedCostPurchasedRead`.
pub fn receipt_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LANDED_COST_NOT_FOUND",
        "The original landed-cost receipt is unavailable in this workspace.",
    )
}

/// Retained scoped-cost miss in `getLandedCost`.
pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LANDED_COST_NOT_FOUND",
        "Landed cost record not found in your scope.",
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

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use one bounded native Inventory landed-cost read.")
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_LANDED_COST_DETAIL_UNAVAILABLE",
        "The native Inventory landed-cost detail reader is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_slug_allow_lists_are_bounded() {
        for id in ["company-1", "cost-1", "warehouse.a:1", "x_y"] {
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
        assert_eq!(access_changed_closed().code, "LANDED_COST_ACCESS_CHANGED");
        assert_eq!(
            access_changed_closed().message,
            "Choose a current original Finance assignment for landed cost."
        );
        assert_eq!(
            access_changed_stale().message,
            "The original landed-cost assignment is no longer current."
        );
        assert_eq!(receipt_unavailable().code, "LANDED_COST_NOT_FOUND");
        assert_eq!(
            receipt_unavailable().message,
            "The original landed-cost receipt is unavailable in this workspace."
        );
        assert_eq!(not_found().code, "LANDED_COST_NOT_FOUND");
        assert_eq!(
            not_found().message,
            "Landed cost record not found in your scope."
        );
        assert_eq!(package_required().code, "PACKAGE_REQUIRED");
        assert_eq!(
            LANDED_COST_CAPABILITIES,
            [
                "supply.advanced-inventory",
                "supply.receiving",
                "supply.stock"
            ]
        );
    }
}
