//! Finance-owned SQL for the guided-intake `assistant-quota` guard. The dated
//! `finance_ai_usage` projection is byte-identical to the retired TS
//! `agentFinanceDatedUsage` arm; this crate owns the token and the caller
//! owns binds and the command unit.

/// Retained Finance dated-usage arm of the assistant-quota turn union.
pub const AGENT_FINANCE_DATED_USAGE_SQL: &str =
    "SELECT company_id,created_at FROM finance_ai_usage";

#[cfg(test)]
mod tests {
    use super::*;

    const AGENT_STAGED: &str =
        include_str!("../../../../agent/server/src/adapters/guided_intake_ports.rs");

    #[test]
    fn dated_usage_matches_the_retained_owner_fragment() {
        assert_eq!(
            AGENT_FINANCE_DATED_USAGE_SQL,
            "SELECT company_id,created_at FROM finance_ai_usage"
        );
        // The Agent predicate stages this token verbatim in its dated union;
        // pin the staged arm so the two statements cannot drift apart.
        assert!(AGENT_STAGED.contains(&format!(
            "UNION ALL {AGENT_FINANCE_DATED_USAGE_SQL}) ai_calls"
        )));
        // The TS projection was retired in the dedupe lane; this Rust owner
        // is now the only statement of the dated arm.
        assert!(
            !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/adapters/agent-ai-usage-projection.ts")
                .exists()
        );
    }
}
