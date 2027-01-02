//! Native-owned lock-plan registry for Customer Authority caller-unit leases.
//!
//! The exact `LOCK TABLE` statements live in this owner's JSON contract
//! (`customer-authority-lock-plan-sources.json`). Rust binds the contract
//! with `include_str!`; the TypeScript bridge imports the same file and
//! executes the selected statement on the caller's already-open unit, so
//! the lock still covers the caller's transaction and lock order. Unknown
//! kinds fail closed and no caller-supplied SQL is accepted.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Native-owned lock-plan SQL contract.
pub const CA_LOCK_PLAN_SOURCES_JSON: &str =
    include_str!("customer-authority-lock-plan-sources.json");

/// Company package-grant source lease.
pub const CA_LOCK_COMPANY_PACKAGE_GRANTS: &str = "customer_authority_lock_company_package_grants";
/// Customer access binding/event/identity/read source lease.
pub const CA_LOCK_PORTAL_SOURCES: &str = "customer_authority_lock_portal_sources";
/// Customer portal support response/acknowledgement/closure source lease.
pub const CA_LOCK_PORTAL_SUPPORT_SOURCES: &str = "customer_authority_lock_portal_support_sources";
/// Command receipt/audit/outbox source lease for package obligations.
pub const CA_LOCK_COMMAND_LEDGER: &str = "customer_authority_lock_command_ledger";

/// Every registry kind in contract order.
pub const CA_LOCK_KINDS: [&str; 4] = [
    CA_LOCK_COMPANY_PACKAGE_GRANTS,
    CA_LOCK_PORTAL_SOURCES,
    CA_LOCK_PORTAL_SUPPORT_SOURCES,
    CA_LOCK_COMMAND_LEDGER,
];

static LOCKS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn locks() -> &'static BTreeMap<String, String> {
    LOCKS.get_or_init(|| {
        serde_json::from_str(CA_LOCK_PLAN_SOURCES_JSON)
            .expect("customer-authority lock-plan SQL contract must be valid JSON")
    })
}

/// Resolve one allow-listed lock kind to its exact owner statement.
pub fn ca_lock_plan_sql(kind: &str) -> Option<&'static str> {
    locks().get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed lock kind.
pub fn ca_lock_plan_bind_count(kind: &str) -> Option<usize> {
    ca_lock_plan_sql(kind).map(|sql| sql.matches('?').count())
}

/// Compile-time slice of one lease out of the bound JSON contract, for
/// const registries that cannot call the runtime resolver. The contract
/// shape is fixed (`"kind": "SQL"`); tests pin this against the resolver.
const fn lease_at<'a>(json: &'a str, kind: &str) -> &'a str {
    let bytes = json.as_bytes();
    let needle = kind.as_bytes();
    let mut i = 0usize;
    let mut at = 0usize;
    while i + needle.len() <= bytes.len() {
        let mut j = 0usize;
        while j < needle.len() && bytes[i + j] == needle[j] {
            j += 1;
        }
        if j == needle.len() {
            at = i;
            break;
        }
        i += 1;
    }
    let mut k = at + needle.len();
    while bytes[k] != b'"' {
        k += 1;
    }
    k += 1;
    while bytes[k] != b':' {
        k += 1;
    }
    k += 1;
    while bytes[k] != b'"' {
        k += 1;
    }
    let start = k + 1;
    let mut end = start;
    while bytes[end] != b'"' {
        end += 1;
    }
    let rest = bytes.split_at(start).1;
    let slice = rest.split_at(end - start).0;
    match core::str::from_utf8(slice) {
        Ok(sql) => sql,
        Err(_) => "",
    }
}

/// Portal support source lease, derived from the bound JSON contract at
/// compile time for the portal-read const registry.
pub const CA_LOCK_PORTAL_SUPPORT_SOURCES_SQL: &str =
    lease_at(CA_LOCK_PLAN_SOURCES_JSON, CA_LOCK_PORTAL_SUPPORT_SOURCES);

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn every_kind_resolves_to_its_exact_lock_statement() {
        assert_eq!(locks().len(), CA_LOCK_KINDS.len());
        for (kind, sql) in [
            (
                CA_LOCK_COMPANY_PACKAGE_GRANTS,
                "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                CA_LOCK_PORTAL_SOURCES,
                "LOCK TABLE customer_access_bindings,customer_access_events,customer_access_identities,customer_access_reads IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                CA_LOCK_PORTAL_SUPPORT_SOURCES,
                "LOCK TABLE customer_portal_support_responses,customer_portal_support_acknowledgements,customer_portal_support_closures IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                CA_LOCK_COMMAND_LEDGER,
                "LOCK TABLE command_receipts,audit_events,outbox_events IN SHARE MODE",
            ),
        ] {
            assert_eq!(ca_lock_plan_sql(kind), Some(sql), "{kind}");
            assert_eq!(ca_lock_plan_bind_count(kind), Some(0), "{kind}");
            assert!(sql.starts_with("LOCK TABLE "), "{kind}");
            assert!(!sql.contains("INSERT"), "{kind}");
            assert!(!sql.contains("DELETE"), "{kind}");
            assert!(!sql.contains("UPDATE"), "{kind}");
        }
        assert_eq!(ca_lock_plan_sql("customer_authority_lock_unknown"), None);
        assert_eq!(
            ca_lock_plan_bind_count("customer_authority_lock_unknown"),
            None
        );
        assert_eq!(
            CA_LOCK_PORTAL_SUPPORT_SOURCES_SQL,
            ca_lock_plan_sql(CA_LOCK_PORTAL_SUPPORT_SOURCES).unwrap()
        );
    }

    #[test]
    fn contract_is_pinned_lock_only_and_shared_with_ts_bridge() {
        assert_eq!(
            digest(CA_LOCK_PLAN_SOURCES_JSON),
            "7418752d78015a4e330e13fc6fa2919d176545288fd7b095b2fb33675f5cd4d2"
        );
        assert_eq!(CA_LOCK_PLAN_SOURCES_JSON.len(), 621);
        for sql in locks().values() {
            assert!(
                sql.starts_with("LOCK TABLE ") && sql.ends_with("MODE"),
                "{sql}"
            );
            assert!(!sql.contains("INSERT"), "{sql}");
            assert!(!sql.contains("DELETE"), "{sql}");
            assert!(!sql.contains("UPDATE"), "{sql}");
        }
        let bridge = include_str!("../adapters/native-lock-plan.ts");
        for kind in CA_LOCK_KINDS {
            assert!(bridge.contains(kind), "{kind}");
        }
        assert!(bridge.contains("also bound into Rust"));
        assert!(!bridge.contains(concat!("LOCK", " TABLE ")));
        assert!(!bridge.contains("database.prepare"));
    }
}
