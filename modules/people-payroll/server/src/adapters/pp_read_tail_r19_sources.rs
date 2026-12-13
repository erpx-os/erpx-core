//! Native-owned hr_people FROM projection for the read tail (r19).
//!
//! The 16-column `hr_people` FROM fragment aliased `p` was the one
//! literal inline in `pp-read-tail-r19-sources.ts`. Its exact bytes now
//! live in this owner's JSON contract, bound into Rust with
//! `include_str!` and read by the TypeScript adapter through the same
//! contract port. No statement token remains in that TypeScript
//! adapter for this literal; the sole runtime consumer file
//! (`identity-snapshot-sources.ts`, pp-internal) still embeds the text
//! in its own composite snapshot reads until composition mounts a
//! native owner port for it (outside this owner scope).

/// Native-owned SQL contract for the r19 hr_people FROM source.
pub const PP_READ_TAIL_R19_SOURCES_JSON: &str = include_str!("pp-read-tail-r19-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR19Sources {
    #[serde(rename = "ppRd19HrPeoplePFrom")]
    pp_rd19_hr_people_p_from: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR19Sources> = std::sync::OnceLock::new();

fn sources() -> &'static PpReadTailR19Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R19_SOURCES_JSON)
            .expect("pp read-tail r19 sources SQL contract must be valid JSON")
    })
}

/// Frozen 16-column hr_people FROM projection aliased `p`.
pub fn pp_rd19_hr_people_p_from() -> &'static str {
    &sources().pp_rd19_hr_people_p_from
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_source_is_the_contract_value() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R19_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd19_hr_people_p_from(),
            parsed["ppRd19HrPeoplePFrom"].as_str().expect("from string")
        );
        assert_eq!(pp_rd19_hr_people_p_from().len(), 235);
        assert_eq!(
            pp_rd19_hr_people_p_from(),
            "FROM (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \
             \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \
             \"version\", \"created_by\", \"created_at\", \"updated_at\", \
             \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p"
        );
    }

    #[test]
    fn from_source_is_read_only_and_lock_free() {
        let from = pp_rd19_hr_people_p_from();
        assert_eq!(from.matches("SELECT ").count(), 1);
        let upper = from.to_uppercase();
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
        assert!(!from.contains('?'));
        assert!(!from.contains('$'));
    }

    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r19-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
        assert!(ts.contains("PP_RD19_HR_PEOPLE_P_FROM_SQL"));
        assert!(ts.contains("pp-read-tail-r19-sources.json"));
    }

    #[test]
    fn native_port_reexports_the_frozen_source() {
        let port = include_str!("../public/pp_read_tail_r19_sources.rs");
        assert!(port.contains("pp_rd19_hr_people_p_from"), "port");
        assert!(port.contains("PP_READ_TAIL_R19_SOURCES_JSON"), "port");
    }
}
