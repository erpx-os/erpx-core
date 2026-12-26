//! Pure contract for the native warehouse-transfer options read.
//!
//! Owns the public GET path, the bounded identity allow-lists, the
//! purchase capability list and the exact error codes/messages of the
//! retained TypeScript `transferOptions` chain
//! (`adapters/inventory-transfers.ts` + `adapters/transfer-purchases.ts`
//! + `domain/counts.ts` `canReadCounts`). No SQL, I/O or authority here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Public native GET route. Composition mounts it; the retained
/// TypeScript presenter chain stays live until the gateway owns this path.
pub const OPTIONS_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-transfers/options";

/// Purchase capabilities of the retained `transferSourceAccess`, in
/// retained order.
pub const TRANSFER_CAPABILITIES: [&str; 2] = ["supply.transfers", "finance.inventory-valuation"];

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

/// Retained `requirePermission(actor, "inventory.prepare")` failure.
pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained `readable(actor)` failure: `canReadCounts` is
/// `!departmentId && hasPermission(actor, "inventory.read")`.
pub fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_SCOPE_REQUIRED",
        "An inventory or finance assignment is required.",
    )
}

/// Retained `current(...)` department failure.
pub fn access_changed_department() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TRANSFER_ACCESS_CHANGED",
        "Choose a current inventory assignment.",
    )
}

/// Retained `current(...)` missing-permission failure.
pub fn access_changed_permission() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TRANSFER_ACCESS_CHANGED",
        "Choose a current authorized warehouse assignment.",
    )
}

/// Retained `current(...)` stale-assignment failure.
pub fn access_changed_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TRANSFER_ACCESS_CHANGED",
        "The original warehouse assignment is no longer current.",
    )
}

/// Retained `requireTransferPurchasedRead` history failure.
pub fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Warehouse transfers require the Supply purchase or retained history.",
    )
}

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(
        code,
        "Use one bounded native Inventory transfer-options read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE",
        "The native Inventory transfer-options reader is unavailable.",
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
        assert_eq!(permission_required().code, "PERMISSION_REQUIRED");
        assert_eq!(
            permission_required().message,
            "Your selected role does not grant this permission."
        );
        assert_eq!(scope_required().code, "INVENTORY_SCOPE_REQUIRED");
        assert_eq!(
            scope_required().message,
            "An inventory or finance assignment is required."
        );
        assert_eq!(access_changed_department().code, "TRANSFER_ACCESS_CHANGED");
        assert_eq!(
            access_changed_department().message,
            "Choose a current inventory assignment."
        );
        assert_eq!(
            access_changed_permission().message,
            "Choose a current authorized warehouse assignment."
        );
        assert_eq!(
            access_changed_stale().message,
            "The original warehouse assignment is no longer current."
        );
        assert_eq!(package_required().code, "PACKAGE_REQUIRED");
        assert_eq!(
            package_required().message,
            "Warehouse transfers require the Supply purchase or retained history."
        );
        assert_eq!(
            TRANSFER_CAPABILITIES,
            ["supply.transfers", "finance.inventory-valuation"]
        );
        assert_eq!(
            OPTIONS_PATH,
            "/api/v1/holdings/{holding_slug}/stock-transfers/options"
        );
        assert_eq!(unavailable().code, "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
        assert_eq!(
            unavailable().message,
            "The native Inventory transfer-options reader is unavailable."
        );
        let invalid = invalid_request("INVENTORY_TRANSFER_OPTIONS_REQUEST_INVALID");
        assert_eq!(invalid.code, "INVENTORY_TRANSFER_OPTIONS_REQUEST_INVALID");
        assert_eq!(invalid.kind, FailureKind::InvalidInput);
        assert_eq!(
            invalid.message,
            "Use one bounded native Inventory transfer-options read."
        );
    }
}
