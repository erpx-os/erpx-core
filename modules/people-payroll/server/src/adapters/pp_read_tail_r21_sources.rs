//! Native-owned read-tail R21 sources (pp-read-tail-r21-sources).
//! Exact bytes live in `pp-read-tail-r21-sources.json`, bound with `include_str!`;
//! the TypeScript adapter carries no statement token and keeps its export shape.
//! The frozen value inlines the former commercial `packageClockSql` bytes.
pub const PP_READ_TAIL_R21_SOURCES_JSON: &str = include_str!("pp-read-tail-r21-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR21Sources {
    #[serde(rename = "ppRd21ClockNowMs")]
    pp_rd21_clock_now_ms: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR21Sources> = std::sync::OnceLock::new();
fn sources() -> &'static PpReadTailR21Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R21_SOURCES_JSON)
            .expect("pp read-tail r21 sources SQL contract must be valid JSON")
    })
}
pub fn pp_rd21_clock_now_ms() -> &'static str {
    &sources().pp_rd21_clock_now_ms
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_are_the_contract_values() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R21_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd21_clock_now_ms(),
            parsed["ppRd21ClockNowMs"].as_str().expect("string")
        );
        assert_eq!(pp_rd21_clock_now_ms().len(), 73);
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r21-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
    }
}
