//! Customer Authority caller-unit lock kinds.
//!
//! Lease text has one source: `customer-authority-lock-plan-sources.json`,
//! prepared by the TypeScript bridge in `native-lock-plan.ts` on the
//! caller's already-open unit. This module holds no lease text and binds
//! no contract copy; it only names the four closed kinds so the tests
//! below can pin them against the TypeScript bridge and the JSON keys.
//! Unknown kinds fail closed in the bridge; no caller-supplied SQL is
//! accepted anywhere.
#![allow(dead_code)]

/// Company package-grant source lease.
pub const CA_LOCK_COMPANY_PACKAGE_GRANTS: &str =
    "customer_authority_lock_company_package_grants";
/// Customer access binding/event/identity/read source lease.
pub const CA_LOCK_PORTAL_SOURCES: &str = "customer_authority_lock_portal_sources";
/// Customer portal support response/acknowledgement/closure source lease.
pub const CA_LOCK_PORTAL_SUPPORT_SOURCES: &str =
    "customer_authority_lock_portal_support_sources";
/// Command receipt/audit/outbox source lease for package obligations.
pub const CA_LOCK_COMMAND_LEDGER: &str = "customer_authority_lock_command_ledger";

/// Every registry kind in contract order.
pub const CA_LOCK_KINDS: [&str; 4] = [
    CA_LOCK_COMPANY_PACKAGE_GRANTS,
    CA_LOCK_PORTAL_SOURCES,
    CA_LOCK_PORTAL_SUPPORT_SOURCES,
    CA_LOCK_COMMAND_LEDGER,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn kinds_match_ts_bridge_without_lease_text() {
        let bridge = include_str!("native-lock-plan.ts");
        for kind in CA_LOCK_KINDS {
            assert!(bridge.contains(kind), "{kind}");
        }
        assert!(!bridge.contains(concat!("LOCK", " TABLE ")));
        assert!(!bridge.contains("database.prepare"));
        assert!(!bridge.contains("also bound into Rust"));
    }

    #[test]
    fn kinds_match_json_contract_keys() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/adapters/customer-authority-lock-plan-sources.json"
        );
        let raw = std::fs::read_to_string(path).expect("lock-plan JSON contract");
        let contract: BTreeSet<String> = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&raw)
            .expect("lock-plan JSON contract")
            .into_iter()
            .map(|(kind, value)| {
                let sql = value.as_str().expect("lease text");
                assert!(sql.contains("TABLE") && sql.ends_with("MODE"), "{kind}");
                assert_eq!(sql.matches('?').count(), 0, "{kind}");
                kind
            })
            .collect();
        let kinds: BTreeSet<String> = CA_LOCK_KINDS.iter().map(|kind| kind.to_string()).collect();
        assert_eq!(contract, kinds);
    }
}
