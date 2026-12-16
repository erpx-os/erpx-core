//! Native-owned lock-plan registry for Platform Administration's remaining
//! TypeScript guard and source leases.
//!
//! The exact `LOCK TABLE` and row-lock statements formerly embedded in
//! TypeScript adapters live in this owner's JSON contract. Rust binds the
//! contract with `include_str!`; the TypeScript bridge imports the same file and
//! executes the selected statement on the caller's already-open unit, so the
//! lock still covers the caller's transaction. Unknown kinds fail closed and no
//! caller-supplied SQL is accepted.
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Native-owned lock-plan SQL contract.
pub const PLATFORM_LOCK_PLAN_SOURCES_JSON: &str = include_str!("lock-plan-sources.json");

/// Fixed scheduled release/engineering source lease.
pub const PL_LOCK_SCHEDULED_RELEASE_SOURCES: &str = "pl_lock_scheduled_release_sources";
/// Fixed Company release evidence source lease.
pub const PL_LOCK_RELEASE_ATTACHMENT_SOURCES: &str = "pl_lock_release_attachment_sources";
/// Company release row lock for review/revoke.
pub const PL_LOCK_RELEASE_ROW: &str = "pl_lock_release_row";
/// Production configuration revision share lock.
pub const PL_LOCK_RELEASE_REVISION_SHARE: &str = "pl_lock_release_revision_share";
/// Legal configuration revision share lock.
pub const PL_LOCK_LEGAL_RELEASE_REVISION_SHARE: &str = "pl_lock_legal_release_revision_share";
/// PMS rollout acceptance share lock.
pub const PL_LOCK_RELEASE_ACCEPTANCE_SHARE: &str = "pl_lock_release_acceptance_share";
/// Engineering verification context share lock for social replies.
pub const PL_LOCK_ENGINEERING_REPLY: &str = "pl_lock_engineering_reply";

static LOCKS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn locks() -> &'static BTreeMap<String, String> {
    LOCKS.get_or_init(|| {
        serde_json::from_str(PLATFORM_LOCK_PLAN_SOURCES_JSON)
            .expect("platform administration lock-plan SQL contract must be valid JSON")
    })
}

/// Resolve one allow-listed lock kind to its exact owner statement.
pub fn lock_plan_sql(kind: &str) -> Option<&'static str> {
    locks().get(kind).map(String::as_str)
}

/// Every registry kind in stable sorted order.
pub fn lock_plan_kinds() -> impl Iterator<Item = &'static str> {
    locks().keys().map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn every_kind_resolves_to_its_exact_lock_statement() {
        for (kind, sql) in [
            (
                PL_LOCK_SCHEDULED_RELEASE_SOURCES,
                "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts IN SHARE MODE",
            ),
            (
                PL_LOCK_RELEASE_ATTACHMENT_SOURCES,
                "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_events,company_release_revisions IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                PL_LOCK_RELEASE_ROW,
                "SELECT id FROM company_release_acceptances WHERE company_id=? AND id=? FOR UPDATE",
            ),
            (
                PL_LOCK_RELEASE_REVISION_SHARE,
                "SELECT revision FROM company_release_revisions WHERE company_id=? FOR SHARE",
            ),
            (
                PL_LOCK_LEGAL_RELEASE_REVISION_SHARE,
                "SELECT revision FROM company_legal_release_revisions WHERE company_id=? FOR SHARE",
            ),
            (
                PL_LOCK_RELEASE_ACCEPTANCE_SHARE,
                "SELECT id FROM company_release_acceptances WHERE id=? FOR SHARE",
            ),
            (
                PL_LOCK_ENGINEERING_REPLY,
                "SELECT company_id FROM engineering_verification_contexts WHERE company_id=? FOR SHARE",
            ),
        ] {
            assert_eq!(lock_plan_sql(kind), Some(sql), "{kind}");
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("UPDATE "));
        }
        assert_eq!(lock_plan_sql("pl_lock_unknown"), None);
        assert_eq!(lock_plan_kinds().count(), 7);
    }

    #[test]
    fn contract_is_pinned_and_contains_only_locks() {
        assert_eq!(
            sha(PLATFORM_LOCK_PLAN_SOURCES_JSON),
            "1a4b00a7d34bb9f3d4987b99565528b65aab3b665d684e77dbf13fb197e1189c"
        );
        for sql in locks().values() {
            assert!(
                sql.starts_with("LOCK TABLE ")
                    || sql.ends_with(" FOR SHARE")
                    || sql.ends_with(" FOR UPDATE"),
                "{sql}"
            );
        }
    }
}
