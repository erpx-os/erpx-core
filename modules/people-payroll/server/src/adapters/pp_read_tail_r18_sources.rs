//! Native-owned read-tail R18 sources (pp-read-tail-r18-sources).
//! Exact bytes live in `pp-read-tail-r18-sources.json`, bound with `include_str!`;
//! the TypeScript adapter carries no statement token for these two literals and
//! keeps its export shape. The hr_engagements JOIN/FROM pair stays renderer-built
//! via the round-9 fragment (mirrors the r19 builder retention).
pub const PP_READ_TAIL_R18_SOURCES_JSON: &str = include_str!("pp-read-tail-r18-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR18Sources {
    #[serde(rename = "ppRd18HrPeopleFrom")]
    pp_rd18_hr_people_from: String,
    #[serde(rename = "ppRd18HrPeopleProj")]
    pp_rd18_hr_people_proj: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR18Sources> = std::sync::OnceLock::new();
fn sources() -> &'static PpReadTailR18Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R18_SOURCES_JSON)
            .expect("pp read-tail r18 sources SQL contract must be valid JSON")
    })
}
pub fn pp_rd18_hr_people_from() -> &'static str {
    &sources().pp_rd18_hr_people_from
}
pub fn pp_rd18_hr_people_proj() -> &'static str {
    &sources().pp_rd18_hr_people_proj
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_are_the_contract_values() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R18_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd18_hr_people_from(),
            parsed["ppRd18HrPeopleFrom"].as_str().expect("string")
        );
        assert_eq!(pp_rd18_hr_people_from().len(), 243);
        assert_eq!(
            pp_rd18_hr_people_proj(),
            parsed["ppRd18HrPeopleProj"].as_str().expect("string")
        );
        assert_eq!(pp_rd18_hr_people_proj().len(), 211);
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r18-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
    }
}
