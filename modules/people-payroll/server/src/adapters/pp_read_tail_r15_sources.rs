//! Native-owned People snapshot source for the read tail (r15).
//!
//! The minimal people projection (`id,company_id,user_id,status,version,
//! merged_into_id` from `hr_people`) was the one literal left inline in
//! `pp-read-tail-r15-sources.ts`. Its exact bytes now live in this owner's
//! JSON contract, bound into Rust with `include_str!` and read by the
//! TypeScript adapter through the same contract port. No statement token
//! remains in that TypeScript adapter; the sole runtime consumer
//! (`benefitAttachmentPeopleSources.people` in `benefits-owner-facts.ts`)
//! still embeds the text in its own composite read until composition
//! mounts a native owner port for it (outside this owner scope).

/// Native-owned SQL contract for the r15 people snapshot source.
pub const PP_READ_TAIL_R15_SOURCES_JSON: &str = include_str!("pp-read-tail-r15-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR15Sources {
    #[serde(rename = "ppRd15PeopleSnapshot")]
    pp_rd15_people_snapshot: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR15Sources> = std::sync::OnceLock::new();

fn sources() -> &'static PpReadTailR15Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R15_SOURCES_JSON)
            .expect("pp read-tail r15 sources SQL contract must be valid JSON")
    })
}

/// Frozen minimal people snapshot projection.
pub fn pp_rd15_people_snapshot() -> &'static str {
    &sources().pp_rd15_people_snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_source_is_the_contract_value() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R15_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd15_people_snapshot(),
            parsed["ppRd15PeopleSnapshot"]
                .as_str()
                .expect("snapshot string")
        );
        assert_eq!(pp_rd15_people_snapshot().len(), 73);
        assert_eq!(
            pp_rd15_people_snapshot(),
            "SELECT id,company_id,user_id,status,version,merged_into_id FROM hr_people"
        );
    }

    #[test]
    fn snapshot_source_is_read_only_and_lock_free() {
        let snapshot = pp_rd15_people_snapshot();
        assert_eq!(snapshot.matches("SELECT ").count(), 1);
        let upper = snapshot.to_uppercase();
        for forbidden in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
            "PG_ADVISORY",
        ] {
            assert!(!upper.contains(forbidden), "found {forbidden}");
        }
        assert!(!snapshot.contains('?'));
        assert!(!snapshot.contains('$'));
    }

    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r15-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
        assert!(ts.contains("PP_RD15_PEOPLE_SNAPSHOT_SQL"));
        assert!(ts.contains("pp-read-tail-r15-sources.json"));
    }

    #[test]
    fn native_port_reexports_the_frozen_source() {
        let port = include_str!("../public/pp_read_tail_r15_sources.rs");
        assert!(port.contains("pp_rd15_people_snapshot"), "port");
        assert!(port.contains("PP_READ_TAIL_R15_SOURCES_JSON"), "port");
    }
}
