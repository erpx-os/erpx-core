//! Native Commerce lock-plan registry.
//!
//! The exact `LOCK TABLE`, `FOR UPDATE` and `FOR SHARE` contracts formerly
//! embedded in Commerce TypeScript adapters live in one owner JSON file that
//! Rust binds with `include_str!` and the TypeScript bridge imports
//! synchronously. That keeps lock statements owner-owned for callers that must
//! return a synchronous batch while the mounted `/commerce/lock-plan` route
//! exposes the same closed kinds to async callers. No caller SQL, table,
//! projection or bind is accepted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Owner lock-plan contract shared byte-for-byte with
/// `commerce-lock-plans.json`.
pub const COMMERCE_LOCK_PLANS_JSON: &str = include_str!("commerce-lock-plans.json");

static PLANS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Closed lock plans keyed by their allow-listed kind.
pub fn lock_plans() -> &'static BTreeMap<String, String> {
    PLANS.get_or_init(|| {
        serde_json::from_str(COMMERCE_LOCK_PLANS_JSON)
            .expect("commerce lock-plan contract must be valid JSON")
    })
}

/// Resolve one lock kind to its exact statement. Unknown kinds fail closed.
pub fn lock_plan(kind: &str) -> Option<&'static str> {
    lock_plans().get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed lock kind.
pub fn lock_plan_bind_count(kind: &str) -> Option<usize> {
    lock_plan(kind).map(|sql| sql.matches('?').count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn lock_contract_is_closed_bounded_and_lock_only() {
        assert_eq!(
            format!("{:x}", Sha256::digest(COMMERCE_LOCK_PLANS_JSON.as_bytes())),
            "2fec45fac606f306ec762c9433d443effaafcdcaf0d1e937ade0c5e0f7038393"
        );
        let plans = lock_plans();
        assert_eq!(plans.len(), 48);
        for (kind, sql) in plans {
            assert!(kind.starts_with("commerce_lock_"), "{kind}");
            assert!(kind.chars().count() <= 113, "{kind}");
            assert!(
                kind.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'),
                "{kind}"
            );
            let table_lock = sql.starts_with("LOCK TABLE ");
            let row_lock = sql.starts_with("SELECT ")
                && (sql.ends_with(" FOR UPDATE")
                    || sql.ends_with(" FOR SHARE")
                    || sql.contains(" FOR SHARE OF "));
            assert!(table_lock || row_lock, "{kind}:{sql}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("INSERT "), "{kind}");
            assert!(!sql.contains("DELETE "), "{kind}");
            assert!(!sql.contains("UPDATE "), "{kind}");
            assert_eq!(
                lock_plan_bind_count(kind),
                Some(sql.matches('?').count()),
                "{kind}"
            );
        }
        assert!(lock_plan("commerce_lock_unknown").is_none());
        assert!(lock_plan("SELECT 1").is_none());
    }

    #[test]
    fn lock_contract_keeps_the_retired_statements_byte_exact() {
        assert_eq!(
            lock_plan("commerce_lock_orders_writer"),
            Some("LOCK TABLE commerce_orders IN SHARE ROW EXCLUSIVE MODE")
        );
        assert_eq!(
            lock_plan("commerce_lock_return_update"),
            Some("SELECT id FROM commerce_returns WHERE id=? FOR UPDATE")
        );
        assert_eq!(
            lock_plan("commerce_lock_order_state_share"),
            Some("SELECT state,version FROM commerce_orders WHERE company_id=? AND id=? FOR SHARE")
        );
        assert_eq!(
            lock_plan("commerce_lock_sales_settlement_sources"),
            Some(
                "LOCK TABLE commerce_orders,commerce_order_lines,commerce_fulfillments,commerce_fulfillment_lines,commerce_fulfillment_evidence,commerce_returns,commerce_return_lines,commerce_return_lot_allocations,commerce_return_stock_moves,commerce_goods_valuations,commerce_invoice_goods_carrying,commerce_stock,commerce_stock_moves,commerce_warehouses,commerce_products,commerce_settings IN SHARE MODE"
            )
        );
        assert_eq!(
            lock_plan_bind_count("commerce_lock_stock_product_update"),
            Some(2)
        );
        assert_eq!(lock_plan_bind_count("commerce_lock_owner_sources"), Some(0));
    }
}
