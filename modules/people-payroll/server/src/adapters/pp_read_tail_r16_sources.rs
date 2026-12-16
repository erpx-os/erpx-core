//! Native-owned hr_people JOIN projection for the read tail (r16).
//!
//! The 16-column `hr_people` JOIN fragment aliased `p` was the one
//! literal inline in `pp-read-tail-r16-sources.ts`. Its exact bytes now
//! live in this owner's JSON contract, bound into Rust with
//! `include_str!` and read by the TypeScript adapter through the same
//! contract port. No statement token remains in that TypeScript
//! adapter; the sole runtime consumer (`identity-snapshot-sources.ts`,
//! pp-internal) still embeds the text in its own composite snapshot
//! reads until composition mounts a native owner port for it (outside
//! this owner scope).

/// Native-owned SQL contract for the r16 hr_people JOIN source.
pub const PP_READ_TAIL_R16_SOURCES_JSON: &str = include_str!("pp-read-tail-r16-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR16Sources {
    #[serde(rename = "ppRd16HrPeoplePJoin")]
    pp_rd16_hr_people_p_join: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR16Sources> = std::sync::OnceLock::new();

fn sources() -> &'static PpReadTailR16Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R16_SOURCES_JSON)
            .expect("pp read-tail r16 sources SQL contract must be valid JSON")
    })
}

/// Frozen 16-column hr_people JOIN projection aliased `p`.
pub fn pp_rd16_hr_people_p_join() -> &'static str {
    &sources().pp_rd16_hr_people_p_join
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_source_is_the_contract_value() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R16_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd16_hr_people_p_join(),
            parsed["ppRd16HrPeoplePJoin"].as_str().expect("join string")
        );
        assert_eq!(pp_rd16_hr_people_p_join().len(), 235);
        assert_eq!(
            pp_rd16_hr_people_p_join(),
            "JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \
             \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \
             \"version\", \"created_by\", \"created_at\", \"updated_at\", \
             \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p"
        );
    }

    #[test]
    fn join_source_is_read_only_and_lock_free() {
        let join = pp_rd16_hr_people_p_join();
        assert_eq!(join.matches("SELECT ").count(), 1);
        let upper = join.to_uppercase();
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
        assert!(!join.contains('?'));
        assert!(!join.contains('$'));
    }

    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r16-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
        assert!(ts.contains("PP_RD16_HR_PEOPLE_P_JOIN_SQL"));
        assert!(ts.contains("pp-read-tail-r16-sources.json"));
    }

    #[test]
    fn native_port_reexports_the_frozen_source() {
        let port = include_str!("../public/pp_read_tail_r16_sources.rs");
        assert!(port.contains("pp_rd16_hr_people_p_join"), "port");
        assert!(port.contains("PP_READ_TAIL_R16_SOURCES_JSON"), "port");
    }
}
