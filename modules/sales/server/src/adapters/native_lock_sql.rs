//! Owner-owned caller-unit lock statements for Sales.
//!
//! The exact `LOCK TABLE` contracts live in one owner JSON file that Rust binds
//! with `include_str!` and the TypeScript bridge imports synchronously. That
//! keeps the lock statements owner-owned for callers that must return a sync
//! batch while the mounted `sales/command-plan` route exposes the same closed
//! kinds to async callers. No caller SQL, projection or bind is accepted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Owner lock-plan contract shared byte-for-byte with `sales-lock-plans.json`.
pub const SALES_LOCK_PLANS_JSON: &str = include_str!("sales-lock-plans.json");

#[cfg(test)]
pub const SALES_LOCK_PACKAGE_OBLIGATIONS: &str = "sales_lock_package_obligations";
#[cfg(test)]
pub const SALES_LOCK_PRICE_LIST_SOURCES: &str = "sales_lock_price_list_sources";

static PLANS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn plans() -> &'static BTreeMap<String, String> {
    PLANS.get_or_init(|| {
        serde_json::from_str(SALES_LOCK_PLANS_JSON)
            .expect("sales lock-plan contract must be valid JSON")
    })
}

/// Resolve one lock kind to its exact statement. Unknown kinds fail closed.
pub fn lock_plan(kind: &str) -> Option<&'static str> {
    plans().get(kind).map(String::as_str)
}

/// Whether a discriminator is an owner lock kind (never a read or guard kind).
#[cfg(test)]
pub fn is_lock(kind: &str) -> bool {
    lock_plan(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_contract_is_closed_byte_exact_and_bind_free() {
        assert_eq!(plans().len(), 2);
        for kind in [
            SALES_LOCK_PACKAGE_OBLIGATIONS,
            SALES_LOCK_PRICE_LIST_SOURCES,
        ] {
            let sql = lock_plan(kind).expect("lock kind");
            assert!(sql.starts_with("LOCK TABLE "), "{kind}");
            assert!(sql.ends_with(" IN SHARE MODE"), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("SELECT "), "{kind}");
        }
        assert!(is_lock(SALES_LOCK_PACKAGE_OBLIGATIONS));
        assert!(is_lock(SALES_LOCK_PRICE_LIST_SOURCES));
        assert!(!is_lock("sales_rd_notification_settings"));
        assert!(lock_plan("sales_lock_unknown").is_none());
    }

    #[test]
    fn package_lock_keeps_the_retired_table_order() {
        let sql = lock_plan(SALES_LOCK_PACKAGE_OBLIGATIONS).expect("package lock");
        assert_eq!(sql.len(), 381);
        assert!(sql.contains("sales_price_lists,sales_price_list_items,customer_followups"));
        assert!(sql.ends_with("command_receipts,audit_events IN SHARE MODE"));
    }

    #[test]
    fn pricing_source_lock_keeps_the_retired_contract() {
        let sql = lock_plan(SALES_LOCK_PRICE_LIST_SOURCES).expect("pricing lock");
        assert_eq!(
            sql,
            "LOCK TABLE sales_price_lists,sales_price_list_items IN SHARE MODE"
        );
        assert_eq!(sql.len(), 65);
    }
}
