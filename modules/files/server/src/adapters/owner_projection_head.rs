//! Native-owned owner-projection heads for the Files read tail.
//!
//! The three TypeScript `*_OWNER_PROJECTION_SQL` literals were the canonical
//! column projections for attachments, links and sets. Their exact bytes now
//! live in this owner's JSON contract, bound into Rust with `include_str!` and
//! read by the TypeScript adapter through its native contract port. No
//! statement token remains in TypeScript; each consumer still prepares its own
//! statement with its own guards and binds on its caller's transaction.

/// Native-owned SQL contract for the three Files owner projections.
pub const OWNER_PROJECTION_HEAD_SOURCES_JSON: &str =
    include_str!("owner-projection-head-sources.json");

#[derive(serde::Deserialize)]
struct OwnerProjectionSources {
    attachments: String,
    #[serde(rename = "attachmentLinks")]
    attachment_links: String,
    #[serde(rename = "attachmentSets")]
    attachment_sets: String,
}

static SOURCES: std::sync::OnceLock<OwnerProjectionSources> = std::sync::OnceLock::new();

fn sources() -> &'static OwnerProjectionSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(OWNER_PROJECTION_HEAD_SOURCES_JSON)
            .expect("files owner projection head SQL contract must be valid JSON")
    })
}

/// Frozen attachments column projection.
pub fn attachments_projection() -> &'static str {
    &sources().attachments
}

/// Frozen attachment_links column projection.
pub fn attachment_links_projection() -> &'static str {
    &sources().attachment_links
}

/// Frozen attachment_sets column projection.
pub fn attachment_sets_projection() -> &'static str {
    &sources().attachment_sets
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_literals() {
        for (sql, hash, len, table) in [
            (
                attachments_projection(),
                "f6866e2eeec1ac46c5b12da98afcd528cda55808f7fbabfb51c4bbb0e6fbf7d6",
                415,
                "attachments",
            ),
            (
                attachment_links_projection(),
                "083488efc2f6fb5b7000edef251890fba67770fefd6e8819f3b2623b1a4171dd",
                244,
                "attachment_links",
            ),
            (
                attachment_sets_projection(),
                "3b9871ec69b9e9746557a4b7c7b2a595e8f1af83f9a1427d12774e43f79582b4",
                412,
                "attachment_sets",
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), 1);
            assert!(sql.starts_with("SELECT \"id\","));
            assert!(sql.ends_with(&format!(" FROM {table}")));
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("FOR UPDATE"));
            assert!(!sql.contains("LOCK TABLE"));
        }
    }

    #[test]
    fn replay_returns_the_same_owner_revision_projection() {
        for (first, second) in [
            (attachments_projection(), attachments_projection()),
            (
                attachment_links_projection(),
                attachment_links_projection(),
            ),
            (
                attachment_sets_projection(),
                attachment_sets_projection(),
            ),
        ] {
            assert!(std::ptr::eq(first, second));
            assert_eq!(first, second);
        }
        let attachments = attachments_projection();
        assert_eq!(attachments.matches("\"revision\"").count(), 1);
        let revision = attachments
            .find("\"revision\"")
            .expect("owner revision column");
        let original_name = attachments
            .find("\"original_name\"")
            .expect("original_name column");
        assert!(revision < original_name);
    }

    #[test]
    fn native_port_reexports_the_three_frozen_projections() {
        let port = include_str!("../public/owner_projection_head.rs");
        assert!(port.contains("pub use crate::adapters::owner_projection_head::"));
        assert!(port.contains("attachments_projection"));
        assert!(port.contains("attachment_links_projection"));
        assert!(port.contains("attachment_sets_projection"));
    }
}
