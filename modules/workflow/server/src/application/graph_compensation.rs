use crate::domain::graph_recovery::{
    MAX_ACTIONS, MAX_ID_CHARS, ManualItemReason, Outcome, RecoveryState,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::HashSet, future::Future, pin::Pin};

pub type CompFuture<'a> = Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_COMPENSATION_INVALID",
        "Provide a scoped compensation request within the supported limits.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_COMPENSATION_SCOPE_MISMATCH",
        "The compensation scope does not match the recovery state scope.",
    )
}

fn stale_revision() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_COMPENSATION_STALE_REVISION",
        "The recovery state is not at the expected revision.",
    )
}

fn plan_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_COMPENSATION_PLAN_INVALID",
        "The compensation plan does not match the recorded action outcomes.",
    )
}

fn durable_intent_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED",
        "Compensation dispatch requires a durable ledger intent; this layer plans only.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationScope {
    pub tenant_id: String,
    pub flow_id: String,
}

impl CompensationScope {
    pub fn new(tenant_id: &str, flow_id: &str) -> Result<Self, BusinessError> {
        let scope = Self {
            tenant_id: tenant_id.to_string(),
            flow_id: flow_id.to_string(),
        };
        scope.validate()?;
        Ok(scope)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.tenant_id) && ok_id(&self.flow_id) {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationCommand {
    pub tenant_id: String,
    pub flow_id: String,
    pub failed_key: String,
    pub action_key: String,
    pub node_id: String,
    pub compensation_key: String,
    pub revision: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualReview {
    pub tenant_id: String,
    pub flow_id: String,
    pub action_key: String,
    pub node_id: String,
    pub reason: ManualItemReason,
    pub revision: u64,
}

impl ManualReview {
    fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.tenant_id)
            && ok_id(&self.flow_id)
            && ok_id(&self.action_key)
            && ok_id(&self.node_id)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationOutcome {
    pub failed_key: String,
    pub commands: Vec<CompensationCommand>,
    pub reviews: Vec<ManualReview>,
    pub remaining: usize,
    pub complete: bool,
}

pub trait CompensationPorts: Send {
    fn execute_compensation<'a>(&'a mut self, command: &'a CompensationCommand) -> CompFuture<'a>;

    fn dispatch_manual_review<'a>(&'a mut self, review: &'a ManualReview) -> CompFuture<'a>;
}

fn bind(state: &RecoveryState, scope: &CompensationScope) -> Result<(), BusinessError> {
    scope.validate()?;
    if state.tenant_id() != scope.tenant_id || state.flow_id() != scope.flow_id {
        return Err(scope_mismatch());
    }
    Ok(())
}

fn review(
    scope: &CompensationScope,
    state: &RecoveryState,
    action_key: &str,
    node_id: &str,
    reason: ManualItemReason,
) -> ManualReview {
    ManualReview {
        tenant_id: scope.tenant_id.clone(),
        flow_id: scope.flow_id.clone(),
        action_key: action_key.to_string(),
        node_id: node_id.to_string(),
        reason,
        revision: state.revision(),
    }
}

pub fn plan(
    state: &mut RecoveryState,
    scope: &CompensationScope,
    expected_revision: u64,
    limit: usize,
) -> Result<CompensationOutcome, BusinessError> {
    let snapshot = state.clone();
    match plan_inner(state, scope, expected_revision, limit) {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            *state = snapshot;
            Err(error)
        }
    }
}

fn plan_inner(
    state: &mut RecoveryState,
    scope: &CompensationScope,
    expected_revision: u64,
    limit: usize,
) -> Result<CompensationOutcome, BusinessError> {
    bind(state, scope)?;
    if limit == 0 || limit > MAX_ACTIONS {
        return Err(invalid());
    }
    if state.revision() != expected_revision {
        return Err(stale_revision());
    }
    let plan = match state.build_compensation_plan() {
        Ok(plan) => plan,
        Err(error) if error.code == "GRAPH_RECOVERY_COMPENSATION_BLOCKED" => {
            let prior_unknown = state
                .first_terminal_failure_index()
                .is_some_and(|index| {
                    state.records()[..index]
                        .iter()
                        .any(|record| record.outcome() == Outcome::Unknown)
                });
            if prior_unknown {
                return Err(error);
            }
            return Err(plan_invalid());
        }
        Err(error) => return Err(error),
    };
    let failed = state.record(plan.failed_key()).ok_or_else(plan_invalid)?;
    if failed.outcome() != Outcome::ConfirmedFailure
        || failed.attempts() < state.policy().max_attempts()
    {
        return Err(plan_invalid());
    }
    if state
        .records()
        .iter()
        .any(|record| record.outcome() == Outcome::Unknown)
    {
        return Err(plan_invalid());
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut steps = Vec::new();
    for step in plan.steps() {
        if step.action_key() == plan.failed_key()
            || step.compensation_key() != format!("comp:{}", step.action_key())
            || !seen.insert(step.compensation_key().to_string())
        {
            return Err(plan_invalid());
        }
        let record = state.record(step.action_key()).ok_or_else(plan_invalid)?;
        if record.node_id() != step.node_id()
            || record.outcome() != Outcome::ConfirmedSuccess
            || !record.reversible()
        {
            return Err(plan_invalid());
        }
        if let Some(receipt) = state.record(step.compensation_key()) {
            if receipt.node_id() != step.node_id() {
                return Err(plan_invalid());
            }
            match receipt.outcome() {
                Outcome::ConfirmedSuccess => continue,
                Outcome::Unknown => return Err(plan_invalid()),
                Outcome::ConfirmedFailure => {
                    if receipt.attempts() >= state.policy().max_attempts() {
                        return Err(plan_invalid());
                    }
                }
            }
        }
        steps.push(step);
    }
    let mut reviews = vec![review(
        scope,
        state,
        plan.failed_key(),
        failed.node_id(),
        ManualItemReason::RetriesExhausted,
    )];
    let mut seen_reviews: Vec<(&str, ManualItemReason)> =
        vec![(plan.failed_key(), ManualItemReason::RetriesExhausted)];
    for blocked in plan.blocked() {
        let record = state
            .record(blocked.action_key())
            .ok_or_else(plan_invalid)?;
        if record.node_id() != blocked.node_id()
            || record.outcome() != Outcome::ConfirmedSuccess
            || record.reversible()
        {
            return Err(plan_invalid());
        }
        let item = (
            blocked.action_key(),
            ManualItemReason::UncompensableIrreversible,
        );
        if !seen_reviews.contains(&item) {
            seen_reviews.push(item);
            reviews.push(review(
                scope,
                state,
                blocked.action_key(),
                blocked.node_id(),
                ManualItemReason::UncompensableIrreversible,
            ));
        }
    }
    let remaining = steps.len().saturating_sub(limit);
    let commands = steps
        .into_iter()
        .take(limit)
        .map(|step| CompensationCommand {
            tenant_id: scope.tenant_id.clone(),
            flow_id: scope.flow_id.clone(),
            failed_key: plan.failed_key().to_string(),
            action_key: step.action_key().to_string(),
            node_id: step.node_id().to_string(),
            compensation_key: step.compensation_key().to_string(),
            revision: state.revision(),
        })
        .collect::<Vec<_>>();
    let complete = plan.complete() && remaining == 0;
    Ok(CompensationOutcome {
        failed_key: plan.failed_key().to_string(),
        commands,
        reviews,
        remaining,
        complete,
    })
}

pub fn manual_items(
    state: &RecoveryState,
    scope: &CompensationScope,
) -> Result<Vec<ManualReview>, BusinessError> {
    bind(state, scope)?;
    let mut seen: Vec<(&str, ManualItemReason)> = Vec::new();
    let mut items = Vec::new();
    for item in state.inbox() {
        let key = (item.action_key(), item.reason());
        if !seen.contains(&key) {
            seen.push(key);
            items.push(review(
                scope,
                state,
                item.action_key(),
                item.node_id(),
                item.reason(),
            ));
        }
    }
    Ok(items)
}

pub async fn dispatch_reviews<P: CompensationPorts>(
    _ports: &mut P,
    reviews: &[ManualReview],
) -> Result<(), BusinessError> {
    for review in reviews {
        review.validate()?;
    }
    Err(durable_intent_required())
}

pub async fn run<P: CompensationPorts>(
    _ports: &mut P,
    state: &mut RecoveryState,
    scope: &CompensationScope,
    expected_revision: u64,
    limit: usize,
) -> Result<CompensationOutcome, BusinessError> {
    plan(state, scope, expected_revision, limit)?;
    Err(durable_intent_required())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_recovery::{ProbeResult, RetryPolicy};
    use std::collections::HashSet;

    fn scope() -> CompensationScope {
        CompensationScope::new("tenant-1", "flow-1").unwrap()
    }

    fn state(max_attempts: u32) -> RecoveryState {
        RecoveryState::new(
            "tenant-1",
            "flow-1",
            RetryPolicy::new(max_attempts, 100, 250).unwrap(),
        )
        .unwrap()
    }

    fn partial() -> RecoveryState {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow
    }

    #[derive(Default)]
    struct Scripted {
        calls: Vec<String>,
        done: HashSet<String>,
        reviews: Vec<(String, ManualItemReason)>,
        fail_key: Option<String>,
    }

    impl CompensationPorts for Scripted {
        fn execute_compensation<'a>(
            &'a mut self,
            command: &'a CompensationCommand,
        ) -> CompFuture<'a> {
            Box::pin(async move {
                self.calls.push(command.compensation_key.clone());
                if self.fail_key.as_deref() == Some(command.compensation_key.as_str()) {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "OWNER_COMPENSATION_DOWN",
                        "The owner compensation port is unavailable.",
                    ));
                }
                self.done.insert(command.compensation_key.clone());
                Ok(())
            })
        }

        fn dispatch_manual_review<'a>(&'a mut self, review: &'a ManualReview) -> CompFuture<'a> {
            Box::pin(async move {
                let item = (review.action_key.clone(), review.reason);
                if !self.reviews.contains(&item) {
                    self.reviews.push(item);
                }
                Ok(())
            })
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[tokio::test]
    async fn plan_reverses_in_reverse_order_and_run_refuses_without_durable_intent() {
        let mut flow = partial();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        assert_eq!(outcome.failed_key, "d");
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|c| c.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:c", "comp:a"]);
        assert!(outcome.commands.iter().all(|c| c.tenant_id == "tenant-1"
            && c.flow_id == "flow-1"
            && c.failed_key == "d"
            && c.revision == flow.revision()));
        assert_eq!(outcome.remaining, 0);
        assert!(!outcome.complete);
        assert_eq!(
            outcome
                .reviews
                .iter()
                .map(|item| (item.action_key.as_str(), item.reason))
                .collect::<Vec<_>>(),
            [
                ("d", ManualItemReason::RetriesExhausted),
                ("b", ManualItemReason::UncompensableIrreversible),
            ]
        );
        let mut ports = Scripted::default();
        let revision = flow.revision();
        let error = run(&mut ports, &mut flow, &scope(), revision, 10).await;
        assert_eq!(code(error), "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED");
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn limit_bounds_batch_and_reports_remaining() {
        let mut flow = partial();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 1).unwrap();
        assert_eq!(outcome.commands.len(), 1);
        assert_eq!(outcome.commands[0].compensation_key, "comp:c");
        assert_eq!(outcome.remaining, 1);
        assert!(!outcome.complete);
    }

    #[tokio::test]
    async fn unknown_prior_blocks_every_reversal_and_dispatch() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let mut ports = Scripted::default();
        let revision = flow.revision();
        let error = run(&mut ports, &mut flow, &scope(), revision, 10).await;
        assert_eq!(code(error), "GRAPH_RECOVERY_COMPENSATION_BLOCKED");
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn no_partial_failure_produces_no_commands() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let mut ports = Scripted::default();
        let revision = flow.revision();
        let error = run(&mut ports, &mut flow, &scope(), revision, 10).await;
        assert_eq!(code(error), "GRAPH_RECOVERY_NO_PARTIAL_FAILURE");
        assert!(ports.calls.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn scope_revision_and_limit_guards_dispatch_nothing() {
        let mut flow = partial();
        let ports = Scripted::default();
        let revision = flow.revision();
        let wrong_scope = CompensationScope::new("tenant-2", "flow-1").unwrap();
        assert_eq!(
            code(plan(&mut flow, &wrong_scope, revision, 10)),
            "GRAPH_COMPENSATION_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(plan(&mut flow, &scope(), revision + 1, 10)),
            "GRAPH_COMPENSATION_STALE_REVISION"
        );
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 0)),
            "GRAPH_COMPENSATION_INVALID"
        );
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, MAX_ACTIONS + 1)),
            "GRAPH_COMPENSATION_INVALID"
        );
        assert!(ports.calls.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn replay_plans_identical_keys_and_run_never_dispatches() {
        let mut flow = partial();
        let mut ports = Scripted::default();
        let revision = flow.revision();
        let first = plan(&mut flow, &scope(), revision, 10).unwrap();
        let revision = flow.revision();
        let error = run(&mut ports, &mut flow, &scope(), revision, 10).await;
        assert_eq!(code(error), "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED");
        let revision = flow.revision();
        let second = plan(&mut flow, &scope(), revision, 10).unwrap();
        assert_eq!(first.commands, second.commands);
        assert_eq!(first.reviews, second.reviews);
        let revision = flow.revision();
        let error = run(&mut ports, &mut flow, &scope(), revision, 10).await;
        assert_eq!(code(error), "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED");
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(
            flow.inbox()
                .iter()
                .filter(|item| item.reason() == ManualItemReason::UncompensableIrreversible)
                .count()
                == 1
        );
    }

    #[tokio::test]
    async fn run_refuses_before_any_port_invocation() {
        let mut flow = partial();
        let mut ports = Scripted {
            fail_key: Some("comp:c".to_string()),
            ..Scripted::default()
        };
        let revision = flow.revision();
        let error = run(&mut ports, &mut flow, &scope(), revision, 10).await;
        assert_eq!(code(error), "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED");
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn manual_items_are_scoped_and_dispatch_refused() {
        let mut flow = partial();
        let revision = flow.revision();
        plan(&mut flow, &scope(), revision, 10).unwrap();
        let items = manual_items(&flow, &scope()).unwrap();
        let keys: Vec<(&str, ManualItemReason)> = items
            .iter()
            .map(|item| (item.action_key.as_str(), item.reason))
            .collect();
        assert_eq!(
            keys,
            [
                ("d", ManualItemReason::RetriesExhausted),
                ("b", ManualItemReason::UncompensableIrreversible),
            ]
        );
        assert!(
            items
                .iter()
                .all(|item| item.tenant_id == "tenant-1" && item.flow_id == "flow-1")
        );
        let wrong_scope = CompensationScope::new("tenant-1", "flow-2").unwrap();
        assert_eq!(
            code(manual_items(&flow, &wrong_scope)),
            "GRAPH_COMPENSATION_SCOPE_MISMATCH"
        );
        let mut duplicated = items.clone();
        duplicated.push(items[0].clone());
        let mut ports = Scripted::default();
        let error = dispatch_reviews(&mut ports, &duplicated).await;
        assert_eq!(code(error), "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED");
        assert!(ports.calls.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn dispatch_reviews_refuses_forged_reviews_without_state_binding() {
        let forged = [
            ManualReview {
                tenant_id: "tenant-2".to_string(),
                flow_id: "flow-1".to_string(),
                action_key: "a".to_string(),
                node_id: "na".to_string(),
                reason: ManualItemReason::RetriesExhausted,
                revision: 1,
            },
            ManualReview {
                tenant_id: "tenant-1".to_string(),
                flow_id: "flow-1".to_string(),
                action_key: "a".to_string(),
                node_id: "na".to_string(),
                reason: ManualItemReason::RetriesExhausted,
                revision: 1,
            },
        ];
        let mut ports = Scripted::default();
        let error = dispatch_reviews(&mut ports, &forged).await;
        assert_eq!(code(error), "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED");
        assert!(ports.calls.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn duplicate_receipt_after_restart_does_not_repeat_compensated_step() {
        let mut flow = partial();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        assert_eq!(outcome.commands[0].compensation_key, "comp:c");
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        assert_eq!(flow.revision(), revision);
        let mut restarted = RecoveryState::parse(&flow.encode().unwrap()).unwrap();
        let revision = restarted.revision();
        let outcome = plan(&mut restarted, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|c| c.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:a"]);
        assert_eq!(outcome.remaining, 0);
        assert!(!outcome.complete);
    }

    #[tokio::test]
    async fn unknown_compensation_receipt_blocks_remaining_reversals() {
        let mut flow = partial();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
    }

    #[tokio::test]
    async fn confirmed_failure_receipt_reemits_until_success_receipt() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|c| c.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:c", "comp:a"]);
        flow.record_attempt("comp:c", "nc", true, 2, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|c| c.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:a"]);
        assert!(outcome.complete);
    }

    #[tokio::test]
    async fn unknown_compensation_receipt_blocks_reemit_until_probe_confirms_failure() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        let mut ports = Scripted::default();
        let revision = flow.revision();
        assert_eq!(
            code(run(&mut ports, &mut flow, &scope(), revision, 10).await),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert!(ports.calls.is_empty());
        flow.record_probe("comp:c", ProbeResult::Inconclusive)
            .unwrap();
        let items = manual_items(&flow, &scope()).unwrap();
        let keys: Vec<(&str, ManualItemReason)> = items
            .iter()
            .map(|item| (item.action_key.as_str(), item.reason))
            .collect();
        assert_eq!(
            keys,
            [
                ("d", ManualItemReason::RetriesExhausted),
                ("comp:c", ManualItemReason::UnknownOutcome),
            ]
        );
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        flow.record_probe("comp:c", ProbeResult::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|c| c.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:c", "comp:a"]);
        flow.record_attempt("comp:c", "nc", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
    }

    #[tokio::test]
    async fn unknown_outcome_after_failure_blocks_plan_and_run() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("x", "nx", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        let mut ports = Scripted::default();
        let revision = flow.revision();
        assert_eq!(
            code(run(&mut ports, &mut flow, &scope(), revision, 10).await),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn later_step_success_is_skipped_without_resubmission() {
        let mut flow = partial();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|command| command.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:c"]);
        let mut ports = Scripted::default();
        let revision = flow.revision();
        assert_eq!(
            code(run(&mut ports, &mut flow, &scope(), revision, 10).await),
            "GRAPH_COMPENSATION_DURABLE_INTENT_REQUIRED"
        );
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|command| command.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:c"]);
    }

    #[tokio::test]
    async fn later_step_failure_reemits_and_unknown_blocks_replay() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|command| command.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:c", "comp:a"]);
        let mut flow = partial();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        let mut ports = Scripted::default();
        let revision = flow.revision();
        assert_eq!(
            code(run(&mut ports, &mut flow, &scope(), revision, 10).await),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn concurrent_branch_receipts_resume_in_reverse_order() {
        let mut flow = state(2);
        flow.record_attempt("a1", "na1", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b1", "nb1", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("a2", "na2", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b2", "nb2", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("j", "nj", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:j", "nj", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:a2", "na2", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("comp:b2", "nb2", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:b1", "nb1", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|command| command.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:b2", "comp:a1"]);
        assert_eq!(outcome.remaining, 0);
        flow.record_attempt("comp:b2", "nb2", true, 2, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        let keys: Vec<&str> = outcome
            .commands
            .iter()
            .map(|command| command.compensation_key.as_str())
            .collect();
        assert_eq!(keys, ["comp:a1"]);
        flow.record_attempt("comp:a1", "na1", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        let revision = flow.revision();
        let outcome = plan(&mut flow, &scope(), revision, 10).unwrap();
        assert!(outcome.commands.is_empty());
        assert_eq!(outcome.remaining, 0);
        assert!(outcome.complete);
    }

    #[tokio::test]
    async fn prior_unknown_keeps_blocked_code_despite_receipt_unknown() {
        let mut flow = state(1);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", true, 1, Outcome::Unknown)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:a", "na", true, 1, Outcome::Unknown)
            .unwrap();
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_RECOVERY_COMPENSATION_BLOCKED"
        );
    }

    #[tokio::test]
    async fn lease_handoff_retry_never_compensates_unconfirmed_effect() {
        let mut flow = partial();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::Unknown)
            .unwrap();
        let mut restarted = RecoveryState::parse(&flow.encode().unwrap()).unwrap();
        let revision = restarted.revision();
        assert_eq!(
            code(plan(&mut restarted, &scope(), revision - 1, 10)),
            "GRAPH_COMPENSATION_STALE_REVISION"
        );
        assert_eq!(
            code(plan(&mut restarted, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        let mut ports = Scripted::default();
        assert_eq!(
            code(run(&mut ports, &mut restarted, &scope(), revision, 10).await),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert_eq!(restarted.revision(), revision);
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }

    #[tokio::test]
    async fn exhausted_receipt_failure_leaves_state_unchanged() {
        let mut flow = state(2);
        flow.record_attempt("a", "na", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("b", "nb", false, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("c", "nc", true, 1, Outcome::ConfirmedSuccess)
            .unwrap();
        flow.record_attempt("d", "nd", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("d", "nd", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 1, Outcome::ConfirmedFailure)
            .unwrap();
        flow.record_attempt("comp:c", "nc", true, 2, Outcome::ConfirmedFailure)
            .unwrap();
        let snapshot = flow.clone();
        let revision = flow.revision();
        assert_eq!(
            code(plan(&mut flow, &scope(), revision, 10)),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert_eq!(flow, snapshot);
        let mut ports = Scripted::default();
        assert_eq!(
            code(run(&mut ports, &mut flow, &scope(), revision, 10).await),
            "GRAPH_COMPENSATION_PLAN_INVALID"
        );
        assert_eq!(flow, snapshot);
        assert!(ports.calls.is_empty());
        assert!(ports.done.is_empty());
        assert!(ports.reviews.is_empty());
    }
}
