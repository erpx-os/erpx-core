//! Pure actor, kind and error helpers for the retained
//! `GET .../people/organization/readiness` read. No I/O here.

use crate::adapters::expense_route::SpendingKind;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ORG_READINESS_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ORG_READINESS_UNAVAILABLE",
        "The native People Payroll organization readiness service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ORG_READINESS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Retained handler kind mapping: only `purchase` and `payment`
/// select their spending kinds; anything else (or nothing) is the
/// expense kind.
pub fn readiness_kind(query_kind: Option<&str>) -> SpendingKind {
    match query_kind {
        Some("purchase") => SpendingKind::Purchase,
        Some("payment") => SpendingKind::Payment,
        _ => SpendingKind::Expense,
    }
}

pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_mapping_matches_retained_handler() {
        assert_eq!(readiness_kind(Some("purchase")), SpendingKind::Purchase);
        assert_eq!(readiness_kind(Some("payment")), SpendingKind::Payment);
        assert_eq!(readiness_kind(Some("expense")), SpendingKind::Expense);
        assert_eq!(readiness_kind(Some("other")), SpendingKind::Expense);
        assert_eq!(readiness_kind(None), SpendingKind::Expense);
    }
}
