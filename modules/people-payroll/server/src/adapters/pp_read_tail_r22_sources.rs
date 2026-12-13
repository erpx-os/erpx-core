//! Native-owned read-tail R22 sources (pp-read-tail-r22-sources).
//! Exact bytes live in `pp-read-tail-r22-sources.json`, bound with `include_str!`;
//! the TypeScript adapter carries no statement token and keeps its export shape.
pub const PP_READ_TAIL_R22_SOURCES_JSON: &str = include_str!("pp-read-tail-r22-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR22Sources {
    #[serde(rename = "ppRd22LeaveRequestsProjection")]
    pp_rd22_leave_requests_projection: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR22Sources> = std::sync::OnceLock::new();
fn sources() -> &'static PpReadTailR22Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R22_SOURCES_JSON)
            .expect("pp read-tail r22 sources SQL contract must be valid JSON")
    })
}
pub fn pp_rd22_leave_requests_projection() -> &'static str {
    &sources().pp_rd22_leave_requests_projection
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_are_the_contract_values() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R22_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd22_leave_requests_projection(),
            parsed["ppRd22LeaveRequestsProjection"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd22_leave_requests_projection().len(), 496);
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r22-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
    }
}
