//! Owner-owned caller-unit guard conditions for Sales.
//!
//! The exact assertion conditions live in one owner JSON file that Rust binds
//! with `include_str!` and the TypeScript bridge imports synchronously. A guard
//! produces no statement of its own: the caller hands the condition to the
//! Workflow assertion writer, which records the audit row and executes it on the
//! caller's already-open unit. No caller SQL or condition fragment is accepted.

#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::sync::OnceLock;

/// Owner guard-plan contract shared byte-for-byte with `sales-guard-plans.json`.
#[cfg(test)]
pub const SALES_GUARD_PLANS_JSON: &str = include_str!("sales-guard-plans.json");

#[cfg(test)]
pub const SALES_GUARD_PRICE_LIST_ACTIVE: &str = "sales_guard_price_list_active";

#[cfg(test)]
static PLANS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

#[cfg(test)]
fn guards() -> &'static BTreeMap<String, String> {
    PLANS.get_or_init(|| {
        serde_json::from_str(SALES_GUARD_PLANS_JSON)
            .expect("sales guard-plan contract must be valid JSON")
    })
}

/// Resolve one guard kind to its exact condition. Unknown kinds fail closed.
#[cfg(test)]
pub fn guard_plan(kind: &str) -> Option<&'static str> {
    guards().get(kind).map(String::as_str)
}

/// Whether a discriminator is an owner guard kind (never a read or lock kind).
#[cfg(test)]
pub fn is_guard(kind: &str) -> bool {
    guard_plan(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_list_guard_is_closed_byte_exact_with_five_binds() {
        assert_eq!(guards().len(), 1);
        let sql = guard_plan(SALES_GUARD_PRICE_LIST_ACTIVE).expect("guard kind");
        assert_eq!(
            sql,
            "EXISTS(SELECT 1 FROM sales_price_lists WHERE id=? AND company_id=? AND version=? AND status='active' AND valid_from<=? AND valid_until>=?)"
        );
        assert_eq!(sql.len(), 138);
        assert_eq!(sql.matches('?').count(), 5);
        assert!(!sql.contains(';'));
        assert!(is_guard(SALES_GUARD_PRICE_LIST_ACTIVE));
        assert!(!is_guard("sales_rd_price_list_active"));
        assert!(!is_guard("sales_lock_price_list_sources"));
        assert!(guard_plan("sales_guard_unknown").is_none());
    }
}
