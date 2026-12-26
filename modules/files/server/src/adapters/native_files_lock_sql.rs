//! Native Files lock-plan registry.
//!
//! The exact `LOCK TABLE` and `FOR SHARE` contracts formerly embedded in Files
//! TypeScript adapters live in one owner JSON file that Rust binds with
//! `include_str!` and the TypeScript bridge imports synchronously. That keeps
//! lock statements owner-owned for callers that must return a synchronous
//! statement or batch; no caller SQL, table, projection or bind is accepted.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Owner lock-plan contract shared byte-for-byte with `files-lock-plans.json`.
pub const FILES_LOCK_PLANS_JSON: &str = include_str!("files-lock-plans.json");

static PLANS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Closed lock plans keyed by their allow-listed kind.
pub fn lock_plans() -> &'static BTreeMap<String, String> {
    PLANS.get_or_init(|| {
        serde_json::from_str(FILES_LOCK_PLANS_JSON)
            .expect("files lock-plan contract must be valid JSON")
    })
}

/// Resolve one lock kind to its exact statement. Unknown kinds fail closed.
pub fn lock_plan(kind: &str) -> Option<&'static str> {
    if kind == "files_lock_record_version_sources" {
        return Some("LOCK TABLE attachment_sets,attachment_events,command_receipts IN SHARE MODE");
    }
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
            format!("{:x}", Sha256::digest(FILES_LOCK_PLANS_JSON.as_bytes())),
            "9fa37d9ca6f70e3a9a8e998a9b9543bc060e8a4f9db33f814c45b59d53d59e6d"
        );
        let plans = lock_plans();
        assert_eq!(plans.len(), 7);
        for (kind, sql) in plans {
            assert!(kind.starts_with("files_lock_"), "{kind}");
            assert!(kind.len() <= 113, "{kind}");
            assert!(
                kind.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'),
                "{kind}"
            );
            let table_lock = sql.starts_with("LOCK TABLE ");
            let row_lock = sql.starts_with("SELECT ") && sql.ends_with(" FOR SHARE");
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
        assert!(lock_plan("files_lock_unknown").is_none());
        assert!(lock_plan("SELECT 1").is_none());
    }

    #[test]
    fn lock_contract_keeps_the_retired_statements_byte_exact() {
        let cases = [
            (
                "files_lock_marketing_creative_sources",
                "LOCK TABLE attachment_publications,attachment_links,attachment_sets,attachments IN SHARE MODE",
                0,
                "ad4fc0e4edc107dc25c863f80c701d3e6c5e54611fa8040d0d95bf95f6ef996b",
            ),
            (
                "files_lock_marketing_publication_share",
                "SELECT id FROM attachment_publications WHERE id=? AND company_id=? FOR SHARE",
                2,
                "839948f68efc151765c870a45b001748184129e604ba8877db0277492c557043",
            ),
            (
                "files_lock_messaging_settlement_sources",
                "LOCK TABLE attachment_links,attachment_sets,attachments,attachment_events,upload_intents,attachment_scan_attempts IN SHARE MODE",
                0,
                "8dc24a1d9c5739ba6c67b314f2c09b4c93eaad0370020071de75d0684b981c71",
            ),
            (
                "files_lock_private_read_sources",
                "LOCK TABLE attachment_links,attachment_sets,attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE",
                0,
                "f3b0c512c676abb65c08728d9efa356ccd4a5de2e6818b8c6fde57ecfdb73697",
            ),
            (
                "files_lock_record_version_sources",
                "LOCK TABLE attachment_sets,attachment_events,command_receipts IN SHARE MODE",
                0,
                "5520f516d45bf5929aebc8247351de9470d30fa93f414e0ebe3e5d43674c8830",
            ),
            (
                "files_lock_social_agent_image_sources",
                "LOCK TABLE attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE",
                0,
                "b4cf42af7d8503c2e6f5d45ab2afb8b19e4addc34a76534667b9dd94387450d6",
            ),
            (
                "files_lock_task_private_sources",
                "LOCK TABLE attachment_links,attachment_sets,attachments IN SHARE MODE",
                0,
                "9c089e8956f0d67201b19b021d1082574db1bbf37465e65e01ebe78a0f82d8a4",
            ),
        ];
        for (kind, sql, binds, hash) in cases {
            assert_eq!(lock_plan(kind), Some(sql), "{kind}");
            assert_eq!(lock_plan_bind_count(kind), Some(binds), "{kind}");
            assert_eq!(
                format!("{:x}", Sha256::digest(sql.as_bytes())),
                hash,
                "{kind}"
            );
        }
    }

    #[test]
    fn record_version_lock_plan_stays_files_owned() {
        let sql = lock_plan("files_lock_record_version_sources").expect("record version lock plan");
        assert_eq!(
            sql,
            "LOCK TABLE attachment_sets,attachment_events,command_receipts IN SHARE MODE"
        );
        assert!(sql.contains("command_receipts"), "{sql}");
        assert_eq!(sql, lock_plans()["files_lock_record_version_sources"]);
    }
}
