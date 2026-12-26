//! Native POS caller-unit lock-plan registry.
//!
//! The exact `LOCK TABLE` contracts formerly embedded in POS TypeScript
//! adapters live in one owner JSON file that Rust binds with `include_str!`
//! and the TypeScript bridge imports synchronously. Callers that must return a
//! synchronous statement or batch keep their existing shape while the lease
//! text is owner-owned. No caller SQL, table, projection or bind is accepted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Owner lock-plan contract shared byte-for-byte with `pos-lock-plans.json`.
pub const POS_LOCK_PLANS_JSON: &str = include_str!("pos-lock-plans.json");

pub const ATTACHMENT_READ_SOURCES: &str = "pos_lock_attachment_read_sources";
pub const COMMERCE_ATTACHMENT_SOURCES: &str = "pos_lock_commerce_attachment_sources";
pub const FINANCE_RECORD_SOURCES: &str = "pos_lock_finance_record_sources";
pub const INITIAL_PHYSICAL_STOCK_ACCOUNTING: &str = "pos_lock_initial_physical_stock_accounting";
pub const STARTUP_SOURCES: &str = "pos_lock_startup_sources";

static PLANS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Closed lock plans keyed by their allow-listed kind.
pub fn lock_plans() -> &'static BTreeMap<String, String> {
    PLANS.get_or_init(|| {
        serde_json::from_str(POS_LOCK_PLANS_JSON)
            .expect("pos lock-plan contract must be valid JSON")
    })
}

/// Resolve one lock kind to its exact statement. Unknown kinds fail closed.
pub fn lock_plan(kind: &str) -> Option<&'static str> {
    lock_plans().get(kind).map(String::as_str)
}

pub fn supported(kind: &str) -> bool {
    lock_plans().contains_key(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_contract_is_closed_bounded_and_lock_only() {
        let plans = lock_plans();
        assert_eq!(plans.len(), 5);
        for kind in plans.keys() {
            assert!(supported(kind), "kind must be mounted: {kind}");
        }
        for (kind, sql) in plans {
            assert!(kind.starts_with("pos_lock_"), "{kind}");
            assert!(kind.chars().count() <= 113, "{kind}");
            assert!(
                kind.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'),
                "{kind}"
            );
            assert!(sql.starts_with("LOCK TABLE "), "{kind}:{sql}");
            assert!(sql.ends_with(" MODE"), "{kind}:{sql}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("SELECT "), "{kind}");
            assert!(!sql.contains("INSERT "), "{kind}");
            assert!(!sql.contains("DELETE "), "{kind}");
            assert!(!sql.contains("UPDATE "), "{kind}");
            assert_eq!(sql.matches('?').count(), 0, "{kind}");
        }
        assert!(!supported("pos_lock_unknown"));
        assert!(lock_plan("pos_lock_unknown").is_none());
        assert!(lock_plan("LOCK TABLE pos_sales IN SHARE MODE").is_none());
    }

    #[test]
    fn lock_contract_keeps_the_retired_statements_byte_exact() {
        assert_eq!(
            lock_plan(ATTACHMENT_READ_SOURCES),
            Some("LOCK TABLE pos_sales,pos_refunds,pos_shifts IN SHARE ROW EXCLUSIVE MODE")
        );
        assert_eq!(
            lock_plan(COMMERCE_ATTACHMENT_SOURCES),
            Some(
                "LOCK TABLE pos_catalog,pos_register_catalog,pos_registers IN SHARE ROW EXCLUSIVE MODE"
            )
        );
        assert_eq!(
            lock_plan(FINANCE_RECORD_SOURCES),
            Some(
                "LOCK TABLE pos_sales,pos_postings,pos_settlements,pos_payments IN SHARE ROW EXCLUSIVE MODE"
            )
        );
        assert_eq!(
            lock_plan(INITIAL_PHYSICAL_STOCK_ACCOUNTING),
            Some("LOCK TABLE pos_settings,pos_registers,pos_receipts,pos_audit IN SHARE MODE")
        );
        assert_eq!(
            lock_plan(STARTUP_SOURCES),
            Some(
                "LOCK TABLE pos_settings,pos_registers,pos_catalog,pos_register_catalog,pos_sales,pos_shifts,pos_payments,pos_refunds,pos_postings IN SHARE MODE"
            )
        );
        assert_eq!(
            lock_plan(ATTACHMENT_READ_SOURCES)
                .unwrap()
                .matches('?')
                .count(),
            0
        );
        assert_eq!(lock_plan(STARTUP_SOURCES).unwrap().matches('?').count(), 0);
    }
}
