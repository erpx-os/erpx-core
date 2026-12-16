//! Native-owned lock-plan registry for Legal's caller-unit source leases.
//!
//! The exact `LOCK TABLE`, `FOR UPDATE` and advisory statements formerly
//! embedded in TypeScript adapters live in this owner's JSON contract. Rust
//! binds the contract with `include_str!`; the TypeScript bridge imports the
//! same file and executes the selected statement on the caller's already-open
//! unit, so the lock still covers the caller's transaction. Unknown kinds fail
//! closed and no caller-supplied SQL is accepted.
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Native-owned lock-plan SQL contract.
pub const LEGAL_LOCK_PLAN_SOURCES_JSON: &str = include_str!("legal-lock-plan-sources.json");

/// Company advisory transaction lock; one bind (`legal:<companyId>`).
pub const LEGAL_LOCK_COMPANY_ADVISORY: &str = "legal_lock_company_advisory";
/// Files advisory transaction lock.
pub const LEGAL_LOCK_FILES_ADVISORY: &str = "legal_lock_files_advisory";
/// Owner item/member/document/share source lease.
pub const LEGAL_LOCK_OWNER_SOURCES: &str = "legal_lock_owner_sources";
/// Attachment owner item/member/document source lease.
pub const LEGAL_LOCK_ATTACHMENT_OWNER: &str = "legal_lock_attachment_owner";
/// Portal source lease.
pub const LEGAL_LOCK_PORTAL_SOURCES: &str = "legal_lock_portal_sources";
/// Portal purchase source lease.
pub const LEGAL_LOCK_PORTAL_PURCHASE: &str = "legal_lock_portal_purchase";
/// Canonical attachment source lease.
pub const LEGAL_LOCK_CANONICAL_ATTACHMENT: &str = "legal_lock_canonical_attachment";
/// Queued AI proposal source lease.
pub const LEGAL_LOCK_QUEUED_AI: &str = "legal_lock_queued_ai";
/// Queued processing-job source lease.
pub const LEGAL_LOCK_QUEUED_PROCESSING: &str = "legal_lock_queued_processing";
/// Retained destruction execution source lease.
pub const LEGAL_LOCK_RETENTION_EXECUTION: &str = "legal_lock_retention_execution";
/// Package-obligation source lease.
pub const LEGAL_LOCK_PACKAGE_OBLIGATIONS: &str = "legal_lock_package_obligations";
/// Approved destruction row lock.
pub const LEGAL_LOCK_DESTRUCTION_APPROVED: &str = "legal_lock_destruction_approved";
/// Executing destruction row lock.
pub const LEGAL_LOCK_DESTRUCTION_EXECUTING: &str = "legal_lock_destruction_executing";

/// Every registry kind in contract order.
pub const LEGAL_LOCK_KINDS: [&str; 13] = [
    LEGAL_LOCK_COMPANY_ADVISORY,
    LEGAL_LOCK_FILES_ADVISORY,
    LEGAL_LOCK_OWNER_SOURCES,
    LEGAL_LOCK_ATTACHMENT_OWNER,
    LEGAL_LOCK_PORTAL_SOURCES,
    LEGAL_LOCK_PORTAL_PURCHASE,
    LEGAL_LOCK_CANONICAL_ATTACHMENT,
    LEGAL_LOCK_QUEUED_AI,
    LEGAL_LOCK_QUEUED_PROCESSING,
    LEGAL_LOCK_RETENTION_EXECUTION,
    LEGAL_LOCK_PACKAGE_OBLIGATIONS,
    LEGAL_LOCK_DESTRUCTION_APPROVED,
    LEGAL_LOCK_DESTRUCTION_EXECUTING,
];

static LOCKS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn locks() -> &'static BTreeMap<String, String> {
    LOCKS.get_or_init(|| {
        serde_json::from_str(LEGAL_LOCK_PLAN_SOURCES_JSON)
            .expect("legal lock-plan SQL contract must be valid JSON")
    })
}

/// Resolve one allow-listed lock kind to its exact owner statement.
pub fn legal_lock_plan_sql(kind: &str) -> Option<&'static str> {
    locks().get(kind).map(String::as_str)
}

/// Positional bind count of one allow-listed lock kind.
pub fn legal_lock_plan_bind_count(kind: &str) -> Option<usize> {
    legal_lock_plan_sql(kind).map(|sql| sql.matches('?').count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn lock_contract_is_exact_bounded_and_lock_only() {
        assert_eq!(
            digest(LEGAL_LOCK_PLAN_SOURCES_JSON),
            "607eeac757ea8e07eeea366619132fb597a8900b06a02197fa3f4748448be431"
        );
        let locks = locks();
        assert_eq!(locks.len(), LEGAL_LOCK_KINDS.len());
        for kind in LEGAL_LOCK_KINDS {
            let sql = legal_lock_plan_sql(kind).unwrap_or_else(|| panic!("{kind}"));
            assert!(
                sql.starts_with("LOCK TABLE ")
                    || sql.contains(" FOR UPDATE")
                    || sql.contains("pg_advisory_xact_lock"),
                "{kind}:{sql}"
            );
            assert!(!sql.contains("INSERT INTO"), "{kind}");
            assert!(!sql.contains("DELETE FROM"), "{kind}");
            assert!(!sql.replace("FOR UPDATE", "").contains("UPDATE "), "{kind}");
            assert_eq!(
                legal_lock_plan_bind_count(kind),
                Some(sql.matches('?').count()),
                "{kind}"
            );
        }
        assert_eq!(
            legal_lock_plan_sql(LEGAL_LOCK_COMPANY_ADVISORY),
            Some("SELECT pg_advisory_xact_lock(hashtextextended(?,0))")
        );
        assert_eq!(
            legal_lock_plan_sql(LEGAL_LOCK_DESTRUCTION_APPROVED),
            Some(
                "SELECT x.*,i.company_id FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id WHERE x.id=? AND x.state='approved' FOR UPDATE OF x,i"
            )
        );
        assert!(legal_lock_plan_sql("legal_lock_unknown").is_none());
        assert_eq!(
            LEGAL_LOCK_KINDS
                .iter()
                .filter(|kind| legal_lock_plan_bind_count(kind) == Some(1))
                .count(),
            3
        );
    }
}
