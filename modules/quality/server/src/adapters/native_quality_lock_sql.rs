//! Native Quality lock-plan registry.
//!
//! The exact `LOCK TABLE` contracts live in one owner JSON file that Rust binds
//! with `include_str!` and the TypeScript bridge imports synchronously. That
//! keeps the lock statements owner-owned for callers that must return a sync
//! batch while the mounted `/quality/lock-plan` route exposes the same closed
//! kinds to async callers. No caller SQL, projection or bind is accepted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Owner lock-plan contract shared byte-for-byte with `quality-lock-plans.json`.
pub const QUALITY_LOCK_PLANS_JSON: &str = include_str!("quality-lock-plans.json");

static PLANS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Closed lock plans keyed by their allow-listed kind.
pub fn lock_plans() -> &'static BTreeMap<String, String> {
    PLANS.get_or_init(|| {
        serde_json::from_str(QUALITY_LOCK_PLANS_JSON)
            .expect("quality lock-plan contract must be valid JSON")
    })
}

/// Resolve one lock kind to its exact statement. Unknown kinds fail closed.
pub fn lock_plan(kind: &str) -> Option<&'static str> {
    lock_plans().get(kind).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    const KINDS: [(&str, &str); 8] = [
        (
            "quality_lock_attachment_specs",
            "8a16e413685caae3820dd09b4d466994d8b8e74d6ccb16d7e9b46dfa1fef0312",
        ),
        (
            "quality_lock_attachment_read_sources",
            "e94ee12de3e0881d99bb286d60a9e9cd5b80e3a155ba7de82661c09d7b6eaa02",
        ),
        (
            "quality_lock_commerce_holds",
            "fb2b4c92e0a0065fb30ef67b7920500285fc18f864227642ae905dd7ae26e3b0",
        ),
        (
            "quality_lock_commerce_specs",
            "67af26471bfa03f6af4cf978bba38be4225c046a0649125c6e638ab01e6fb5a4",
        ),
        (
            "quality_lock_manufacturing_obligations",
            "a33761e55fc3ccc1441fae8949077fef8fceb5b15c8c7a7d2b4c9c84395d1eac",
        ),
        (
            "quality_lock_purchase_sources",
            "241db74eaed984331a71f83c22245a8de8017623cbeb6945c1bb56551f6dc908",
        ),
        (
            "quality_lock_sales_settlement",
            "5ebf7391919d641caa3ea13a9278c7cf1d832e325bc586ff51be7dab7136c3c6",
        ),
        (
            "quality_lock_supply_obligations",
            "d231f91eb77548630a313adf5433009ccc00055f4915a10fbe3e72149661428f",
        ),
    ];

    #[test]
    fn lock_contract_is_closed_byte_exact_and_bind_free() {
        assert_eq!(lock_plans().len(), KINDS.len());
        for (kind, digest) in KINDS {
            let sql = lock_plan(kind).expect("registered lock kind");
            assert!(sql.starts_with("LOCK TABLE "), "{kind}");
            assert!(sql.ends_with(" MODE"), "{kind}");
            assert!(sql.contains("inventory_quality_"), "{kind}");
            assert!(!sql.contains('?'), "{kind}");
            assert!(!sql.contains(';'), "{kind}");
            assert!(!sql.contains("SELECT "), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(sql.as_bytes())), digest, "{kind}");
        }
        assert_eq!(lock_plans().keys().next().map(String::as_str), Some("quality_lock_attachment_read_sources"));
        assert!(lock_plan("quality_lock_unknown").is_none());
        assert!(lock_plan("inventory_lock_sales_package_obligations").is_none());
    }

    #[test]
    fn supply_lock_keeps_the_retired_line_break() {
        let sql = lock_plan("quality_lock_supply_obligations").expect("supply lock");
        assert_eq!(sql.matches('\n').count(), 1);
        assert!(sql.contains("disposition_events,\ninventory_quality_alerts"));
    }
}
