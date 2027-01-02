use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const AVAILABILITY_PATH: &str =
    "/api/v1/holdings/{holding_slug}/inventory/availability/{warehouse_id}/{product_id}";
pub const MOVEMENT_PATH: &str = "/api/v1/holdings/{holding_slug}/inventory/movements/{id}";

pub use crate::domain::availability::not_found as availability_not_found;
pub use crate::domain::movement::not_found as movement_not_found;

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

pub fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_SCOPE_REQUIRED",
        "Use a branch or holding inventory or finance assignment.",
    )
}

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use one bounded native Inventory detail read.")
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_DETAIL_READ_UNAVAILABLE",
        "The native Inventory detail reader is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_slug_allow_lists_are_bounded() {
        for id in ["company-1", "warehouse-1", "product.a:1", "movement_1"] {
            assert!(valid_id(id));
        }
        let long = "x".repeat(201);
        for id in ["", long.as_str(), "a b", "a'b", "a;drop", "a/b"] {
            assert!(!valid_id(id));
        }
        assert!(valid_slug("acme"));
        assert!(valid_slug("erpx-internal"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("a/b"));
        assert!(!valid_slug(""));
    }

    #[test]
    fn paths_are_exact() {
        assert_eq!(
            AVAILABILITY_PATH,
            "/api/v1/holdings/{holding_slug}/inventory/availability/{warehouse_id}/{product_id}"
        );
        assert_eq!(
            MOVEMENT_PATH,
            "/api/v1/holdings/{holding_slug}/inventory/movements/{id}"
        );
    }

    #[test]
    fn not_found_codes_are_kind_specific() {
        let availability = availability_not_found();
        assert_eq!(availability.code, "INVENTORY_AVAILABILITY_NOT_FOUND");
        assert_eq!(availability.kind, FailureKind::NotFound);
        assert_eq!(
            availability.message,
            "Stock position not found in this workspace."
        );
        let movement = movement_not_found();
        assert_eq!(movement.code, "INVENTORY_MOVEMENT_NOT_FOUND");
        assert_eq!(movement.kind, FailureKind::NotFound);
        assert_eq!(
            movement.message,
            "Inventory movement not found in this workspace."
        );
        assert_ne!(availability.code, movement.code);
    }

    #[test]
    fn scope_code_is_exact() {
        let error = scope_required();
        assert_eq!(error.code, "INVENTORY_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
}
