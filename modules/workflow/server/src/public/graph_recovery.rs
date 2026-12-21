pub use crate::domain::graph_recovery::MAX_ACTIONS as GRAPH_RECOVERY_MAX_ACTIONS;
pub use crate::domain::graph_recovery::MAX_BYTES as GRAPH_RECOVERY_MAX_BYTES;
pub use crate::domain::graph_recovery::MAX_DELAY_MS as GRAPH_RECOVERY_MAX_DELAY_MS;
pub use crate::domain::graph_recovery::MAX_ID_CHARS as GRAPH_RECOVERY_MAX_ID_CHARS;
pub use crate::domain::graph_recovery::MAX_KEY_CHARS as GRAPH_RECOVERY_MAX_KEY_CHARS;
pub use crate::domain::graph_recovery::MAX_RETRY_ATTEMPTS as GRAPH_RECOVERY_MAX_RETRY_ATTEMPTS;
pub use crate::domain::graph_recovery::SCHEMA_VERSION as GRAPH_RECOVERY_SCHEMA_VERSION;
pub use crate::domain::graph_recovery::{
    ActionRecord, BlockedAction, CompensationPlan, CompensationStep, ManualItem, ManualItemReason,
    Outcome, ProbeResult, RecoveryDecision, RecoveryState, RetryPolicy,
};

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::BusinessError;

    fn code<T>(result: Result<T, BusinessError>) -> &'static str {
        result.err().unwrap().code
    }

    fn state(max_attempts: u32) -> RecoveryState {
        RecoveryState::new(
            "tenant-1",
            "flow-1",
            RetryPolicy::new(max_attempts, 100, 250).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn reexports_unknown_blocks_retry_until_probe_confirms_failure() {
        assert_eq!(GRAPH_RECOVERY_SCHEMA_VERSION, 1);
        assert_eq!(GRAPH_RECOVERY_MAX_RETRY_ATTEMPTS, 10);
        let mut flow = state(3);
        assert_eq!(
            flow.record_attempt("u", "nu", true, 1, Outcome::Unknown)
                .unwrap(),
            RecoveryDecision::ProbeReceipt {
                action_key: "u".to_string()
            }
        );
        assert_eq!(
            code(flow.record_attempt("u", "nu", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        assert_eq!(
            flow.record_probe("u", ProbeResult::ConfirmedFailure)
                .unwrap(),
            RecoveryDecision::Retry {
                action_key: "u".to_string(),
                next_attempt: 2,
                delay_ms: 100
            }
        );
    }

    #[test]
    fn reexports_idempotency_conflict_on_replay_mismatch() {
        let mut flow = state(3);
        let first = flow
            .record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedFailure)
                .unwrap(),
            first
        );
        assert_eq!(flow.revision(), revision);
        assert_eq!(
            code(flow.record_attempt("k1", "n1", true, 1, Outcome::ConfirmedSuccess)),
            "GRAPH_RECOVERY_KEY_CONFLICT"
        );
    }

    #[test]
    fn reexports_bounded_compensation_reverses_prior_successes_only() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let plan = flow.build_compensation_plan().unwrap();
        assert_eq!(plan.failed_key(), "c");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].compensation_key(), "comp:a");
        assert_eq!(plan.blocked().len(), 1);
        assert_eq!(plan.blocked()[0].action_key(), "b");
        assert!(!plan.complete());
        let record: &ActionRecord = flow.record("a").unwrap();
        assert_eq!(record.outcome(), Outcome::ConfirmedSuccess);
        assert!(record.reversible());
    }
}
