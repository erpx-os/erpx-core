use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_recovery::{
    ManualItem, ManualItemReason, Outcome, ProbeResult, RecoveryDecision, RecoveryState,
};
use erpx_workflow_server::public::graph_run::GraphRunScope;

pub const MAX_RECEIPT_AGE_MS: i64 = 300_000;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_RECONCILE_INVALID",
        "A scoped reconcile request with stable owner, action, node, attempt, revision, and time is required.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_RECONCILE_SCOPE_MISMATCH",
        "The reconcile scope does not match the recovery state scope.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_RECONCILE_SOURCE_INVALID",
        "The owner receipt does not match the reconcile request.",
    )
}

fn key_unknown() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_RECONCILE_KEY_UNKNOWN",
        "No ambiguous graph action outcome exists for this action key.",
    )
}

fn key_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECONCILE_KEY_CONFLICT",
        "The reconcile request conflicts with the recorded action outcome.",
    )
}

fn stale_revision() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECONCILE_STALE_REVISION",
        "The recovery state is not at the expected revision.",
    )
}

fn receipt_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_RECONCILE_RECEIPT_STALE",
        "The owner receipt is too old to resolve this action outcome.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn ok_key(value: &str) -> bool {
    let limit = if value.starts_with("comp:") { 128 } else { 123 };
    !value.is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReconcileRequest {
    pub scope: GraphRunScope,
    pub owner_id: String,
    pub action_key: String,
    pub node_id: String,
    pub reversible: bool,
    pub attempt: u32,
    pub expected_revision: u64,
    pub now: i64,
}

impl ReconcileRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.scope.validate()?;
        if ok_id(&self.owner_id)
            && ok_key(&self.action_key)
            && ok_id(&self.node_id)
            && self.attempt >= 1
            && self.now > 0
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OwnerReceipt {
    pub scope: GraphRunScope,
    pub owner_id: String,
    pub receipt_id: String,
    pub action_key: String,
    pub node_id: String,
    pub attempt: u32,
    pub outcome: ProbeResult,
    pub observed_at: i64,
}

impl OwnerReceipt {
    pub fn validate(&self, request: &ReconcileRequest) -> Result<(), BusinessError> {
        if self.scope != request.scope
            || self.owner_id != request.owner_id
            || self.action_key != request.action_key
            || self.node_id != request.node_id
            || self.attempt != request.attempt
        {
            return Err(source_invalid());
        }
        self.scope.validate()?;
        if !ok_id(&self.receipt_id)
            || !ok_id(&self.owner_id)
            || !ok_key(&self.action_key)
            || !ok_id(&self.node_id)
            || self.attempt == 0
            || self.observed_at <= 0
        {
            return Err(invalid());
        }
        if self.observed_at > request.now {
            return Err(invalid());
        }
        if request.now - self.observed_at > MAX_RECEIPT_AGE_MS {
            return Err(receipt_stale());
        }
        Ok(())
    }
}

pub trait ReceiptProbe: Send + Sync {
    fn probe(&self, request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Resolution {
    PendingProbe {
        action_key: String,
    },
    Settled {
        action_key: String,
        receipt_id: String,
    },
    ConfirmedFailure {
        action_key: String,
        receipt_id: String,
        decision: RecoveryDecision,
    },
    Escalated {
        action_key: String,
        receipt_id: Option<String>,
        item: ManualItem,
    },
    Duplicate {
        decision: RecoveryDecision,
    },
}

fn bind(state: &RecoveryState, scope: &GraphRunScope) -> Result<(), BusinessError> {
    scope.validate()?;
    if state.tenant_id() != scope.company.as_str() || state.flow_id() != scope.workflow {
        return Err(scope_mismatch());
    }
    Ok(())
}

fn check_revision(state: &RecoveryState, expected_revision: u64) -> Result<(), BusinessError> {
    if state.revision() != expected_revision {
        return Err(stale_revision());
    }
    Ok(())
}

fn escalated_item(state: &RecoveryState, action_key: &str) -> Result<ManualItem, BusinessError> {
    state
        .inbox()
        .iter()
        .find(|item| {
            item.action_key() == action_key && item.reason() == ManualItemReason::UnknownOutcome
        })
        .cloned()
        .ok_or_else(source_invalid)
}

pub fn note_unknown(
    state: &mut RecoveryState,
    request: &ReconcileRequest,
) -> Result<Resolution, BusinessError> {
    request.validate()?;
    bind(state, &request.scope)?;
    if let Some(record) = state.record(&request.action_key) {
        let (attempts, outcome, node_id, reversible) = (
            record.attempts(),
            record.outcome(),
            record.node_id().to_owned(),
            record.reversible(),
        );
        if attempts == request.attempt
            && node_id == request.node_id
            && reversible == request.reversible
        {
            if outcome == Outcome::Unknown {
                if let Ok(item) = escalated_item(state, &request.action_key) {
                    return Ok(Resolution::Escalated {
                        action_key: request.action_key.clone(),
                        receipt_id: None,
                        item,
                    });
                }
                return Ok(Resolution::PendingProbe {
                    action_key: request.action_key.clone(),
                });
            }
            let decision = state.record_attempt(
                &request.action_key,
                &request.node_id,
                request.reversible,
                request.attempt,
                outcome,
            )?;
            return Ok(Resolution::Duplicate { decision });
        }
    }
    if let Some(record) = state.record(&request.action_key) {
        if record.node_id() != request.node_id || record.reversible() != request.reversible {
            return Err(key_conflict());
        }
    }
    check_revision(state, request.expected_revision)?;
    let decision = state
        .record_attempt(
            &request.action_key,
            &request.node_id,
            request.reversible,
            request.attempt,
            Outcome::Unknown,
        )
        .map_err(|error| {
            if error.code == "GRAPH_RECOVERY_KEY_CONFLICT" {
                key_conflict()
            } else {
                error
            }
        })?;
    match decision {
        RecoveryDecision::ProbeReceipt { action_key } => {
            Ok(Resolution::PendingProbe { action_key })
        }
        other => Ok(Resolution::Duplicate { decision: other }),
    }
}

pub fn escalate_unknown(
    state: &mut RecoveryState,
    request: &ReconcileRequest,
) -> Result<Resolution, BusinessError> {
    request.validate()?;
    bind(state, &request.scope)?;
    if let Some(record) = state.record(&request.action_key) {
        if record.node_id() == request.node_id
            && record.reversible() == request.reversible
            && record.attempts() == request.attempt
            && record.outcome() == Outcome::Unknown
        {
            if let Ok(item) = escalated_item(state, &request.action_key) {
                return Ok(Resolution::Escalated {
                    action_key: request.action_key.clone(),
                    receipt_id: None,
                    item,
                });
            }
        }
    }
    let Some(record) = state.record(&request.action_key) else {
        return Err(key_unknown());
    };
    if record.node_id() != request.node_id
        || record.reversible() != request.reversible
        || record.attempts() != request.attempt
    {
        return Err(key_conflict());
    }
    if record.outcome() != Outcome::Unknown {
        let outcome = record.outcome();
        let decision = state.record_attempt(
            &request.action_key,
            &request.node_id,
            request.reversible,
            request.attempt,
            outcome,
        )?;
        return Ok(Resolution::Duplicate { decision });
    }
    check_revision(state, request.expected_revision)?;
    state.record_probe(&request.action_key, ProbeResult::Inconclusive)?;
    let item = escalated_item(state, &request.action_key)?;
    Ok(Resolution::Escalated {
        action_key: request.action_key.clone(),
        receipt_id: None,
        item,
    })
}

pub fn manual_items(
    state: &RecoveryState,
    scope: &GraphRunScope,
) -> Result<Vec<ManualItem>, BusinessError> {
    bind(state, scope)?;
    Ok(state.inbox().to_vec())
}

fn duplicate_retry(
    state: &mut RecoveryState,
    request: &ReconcileRequest,
) -> Result<Resolution, BusinessError> {
    let decision = state.record_attempt(
        &request.action_key,
        &request.node_id,
        request.reversible,
        request.attempt,
        Outcome::ConfirmedFailure,
    )?;
    Ok(Resolution::Duplicate { decision })
}

fn settle_late(
    state: &mut RecoveryState,
    request: &ReconcileRequest,
) -> Result<(), BusinessError> {
    let mut value: serde_json::Value =
        serde_json::from_str(&state.encode()?).map_err(|_| source_invalid())?;
    let revision = value
        .get("revision")
        .and_then(|revision| revision.as_u64())
        .ok_or_else(source_invalid)?;
    let next = revision.checked_add(1).ok_or_else(source_invalid)?;
    value["revision"] = serde_json::Value::from(next);
    let Some(records) = value
        .get_mut("records")
        .and_then(|records| records.as_array_mut())
    else {
        return Err(source_invalid());
    };
    let Some(record) = records.iter_mut().find(|record| {
        record.get("key").and_then(|key| key.as_str()) == Some(request.action_key.as_str())
    }) else {
        return Err(source_invalid());
    };
    record["outcome"] = serde_json::Value::from("confirmedSuccess");
    let encoded = serde_json::to_string(&value).map_err(|_| source_invalid())?;
    let parsed = RecoveryState::parse(&encoded)?;
    let Some(record) = parsed.record(&request.action_key) else {
        return Err(source_invalid());
    };
    if parsed.revision() != next
        || record.outcome() != Outcome::ConfirmedSuccess
        || record.attempts() != request.attempt
        || record.node_id() != request.node_id
        || record.reversible() != request.reversible
    {
        return Err(source_invalid());
    }
    *state = parsed;
    Ok(())
}

fn late_retry(
    state: &mut RecoveryState,
    probe: &dyn ReceiptProbe,
    request: &ReconcileRequest,
) -> Result<Resolution, BusinessError> {
    if state.revision() != request.expected_revision {
        return duplicate_retry(state, request);
    }
    let receipt = match probe.probe(request) {
        Ok(receipt) => receipt,
        Err(error) => {
            if matches!(
                error.code,
                "GRAPH_RECONCILE_SOURCE_INVALID"
                    | "GRAPH_RECONCILE_SCOPE_MISMATCH"
                    | "GRAPH_RECONCILE_KEY_CONFLICT"
            ) || error.kind != FailureKind::Unavailable
            {
                return Err(error);
            }
            return Ok(Resolution::PendingProbe {
                action_key: request.action_key.clone(),
            });
        }
    };
    receipt.validate(request)?;
    if receipt.outcome != ProbeResult::ConfirmedSuccess {
        return duplicate_retry(state, request);
    }
    settle_late(state, request)?;
    Ok(Resolution::Settled {
        action_key: request.action_key.clone(),
        receipt_id: receipt.receipt_id,
    })
}

pub fn reconcile(
    state: &mut RecoveryState,
    probe: &dyn ReceiptProbe,
    request: &ReconcileRequest,
) -> Result<Resolution, BusinessError> {
    request.validate()?;
    bind(state, &request.scope)?;
    let Some(record) = state.record(&request.action_key) else {
        return Err(key_unknown());
    };
    let (attempts, outcome, node_id, reversible) = (
        record.attempts(),
        record.outcome(),
        record.node_id().to_owned(),
        record.reversible(),
    );
    if node_id != request.node_id || reversible != request.reversible {
        return Err(key_conflict());
    }
    if outcome != Outcome::Unknown {
        if attempts != request.attempt {
            return Err(key_conflict());
        }
        if outcome == Outcome::ConfirmedFailure && attempts < state.policy().max_attempts() {
            return late_retry(state, probe, request);
        }
        let decision = state.record_attempt(
            &request.action_key,
            &request.node_id,
            request.reversible,
            request.attempt,
            outcome,
        )?;
        return Ok(Resolution::Duplicate { decision });
    }
    if attempts != request.attempt {
        return Err(key_conflict());
    }
    if state.revision() != request.expected_revision {
        if let Ok(item) = escalated_item(state, &request.action_key) {
            return Ok(Resolution::Escalated {
                action_key: request.action_key.clone(),
                receipt_id: None,
                item,
            });
        }
    }
    check_revision(state, request.expected_revision)?;
    let prior = escalated_item(state, &request.action_key).ok();
    let receipt = match probe.probe(request) {
        Ok(receipt) => receipt,
        Err(error) => {
            if matches!(
                error.code,
                "GRAPH_RECONCILE_SOURCE_INVALID"
                    | "GRAPH_RECONCILE_SCOPE_MISMATCH"
                    | "GRAPH_RECONCILE_KEY_CONFLICT"
            ) || error.kind != FailureKind::Unavailable
            {
                return Err(error);
            }
            if let Some(item) = &prior {
                return Ok(Resolution::Escalated {
                    action_key: request.action_key.clone(),
                    receipt_id: None,
                    item: item.clone(),
                });
            }
            return Ok(Resolution::PendingProbe {
                action_key: request.action_key.clone(),
            });
        }
    };
    if let Err(error) = receipt.validate(request) {
        if receipt.scope.company != request.scope.company
            || receipt.action_key != request.action_key
        {
            return Err(error);
        }
        if let Some(item) = &prior {
            return Ok(Resolution::Escalated {
                action_key: request.action_key.clone(),
                receipt_id: None,
                item: item.clone(),
            });
        }
        return Err(error);
    }
    let decision = state.record_probe(&request.action_key, receipt.outcome)?;
    Ok(match receipt.outcome {
        ProbeResult::ConfirmedSuccess => Resolution::Settled {
            action_key: request.action_key.clone(),
            receipt_id: receipt.receipt_id,
        },
        ProbeResult::ConfirmedFailure => Resolution::ConfirmedFailure {
            action_key: request.action_key.clone(),
            receipt_id: receipt.receipt_id,
            decision,
        },
        ProbeResult::Inconclusive => Resolution::Escalated {
            action_key: request.action_key.clone(),
            receipt_id: None,
            item: escalated_item(state, &request.action_key)?,
        },
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct UncertainIntent {
    pub action_key: String,
    pub node_id: String,
    pub reversible: bool,
    pub attempt: u32,
}

pub fn uncertain_intents(
    state: &RecoveryState,
    scope: &GraphRunScope,
) -> Result<Vec<UncertainIntent>, BusinessError> {
    bind(state, scope)?;
    Ok(state
        .records()
        .iter()
        .filter(|record| {
            record.outcome() == Outcome::Unknown
                || (record.outcome() == Outcome::ConfirmedFailure
                    && record.attempts() < state.policy().max_attempts())
        })
        .map(|record| UncertainIntent {
            action_key: record.key().to_owned(),
            node_id: record.node_id().to_owned(),
            reversible: record.reversible(),
            attempt: record.attempts(),
        })
        .collect())
}

pub fn reconcile_uncertain(
    state: &mut RecoveryState,
    probe: &dyn ReceiptProbe,
    scope: &GraphRunScope,
    owner_id: &str,
    now: i64,
) -> Result<Vec<Result<Resolution, BusinessError>>, BusinessError> {
    if !ok_id(owner_id) || now <= 0 {
        return Err(invalid());
    }
    let intents = uncertain_intents(state, scope)?;
    let mut results = Vec::with_capacity(intents.len());
    for intent in intents {
        let request = ReconcileRequest {
            scope: scope.clone(),
            owner_id: owner_id.to_owned(),
            action_key: intent.action_key,
            node_id: intent.node_id,
            reversible: intent.reversible,
            attempt: intent.attempt,
            expected_revision: state.revision(),
            now,
        };
        results.push(reconcile(state, probe, &request));
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use erpx_workflow_server::public::graph_recovery::RetryPolicy;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
        }
    }

    fn state() -> RecoveryState {
        RecoveryState::new(
            "company-1",
            "approve",
            RetryPolicy::new(3, 100, 250).unwrap(),
        )
        .unwrap()
    }

    fn request(state: &RecoveryState) -> ReconcileRequest {
        ReconcileRequest {
            scope: scope(),
            owner_id: "owner-cmd-1".into(),
            action_key: "k1".into(),
            node_id: "n1".into(),
            reversible: true,
            attempt: 1,
            expected_revision: state.revision(),
            now: NOW,
        }
    }

    fn receipt(request: &ReconcileRequest, outcome: ProbeResult) -> OwnerReceipt {
        OwnerReceipt {
            scope: request.scope.clone(),
            owner_id: request.owner_id.clone(),
            receipt_id: "rcpt-1".into(),
            action_key: request.action_key.clone(),
            node_id: request.node_id.clone(),
            attempt: request.attempt,
            outcome,
            observed_at: request.now,
        }
    }

    struct CountingProbe {
        outcome: ProbeResult,
        calls: Mutex<usize>,
    }

    impl CountingProbe {
        fn new(outcome: ProbeResult) -> Self {
            Self {
                outcome,
                calls: Mutex::new(0),
            }
        }

        fn calls(&self) -> usize {
            *self.calls.lock().unwrap()
        }
    }

    impl ReceiptProbe for CountingProbe {
        fn probe(&self, request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            Ok(receipt(request, self.outcome))
        }
    }

    struct FailingProbe;

    impl ReceiptProbe for FailingProbe {
        fn probe(&self, _request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OWNER_RECEIPT_DOWN",
                "The owner receipt probe is unavailable.",
            ))
        }
    }

    struct FixedReceiptProbe {
        receipt: OwnerReceipt,
    }

    impl ReceiptProbe for FixedReceiptProbe {
        fn probe(&self, _request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            Ok(self.receipt.clone())
        }
    }

    struct StaleKeyProbe {
        key: String,
        calls: Mutex<usize>,
    }

    impl StaleKeyProbe {
        fn calls(&self) -> usize {
            *self.calls.lock().unwrap()
        }
    }

    impl ReceiptProbe for StaleKeyProbe {
        fn probe(&self, request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let mut receipt = receipt(request, ProbeResult::ConfirmedSuccess);
            if request.action_key == self.key {
                receipt.observed_at = request.now - MAX_RECEIPT_AGE_MS - 1;
            }
            Ok(receipt)
        }
    }

    struct SourceInvalidProbe;

    impl ReceiptProbe for SourceInvalidProbe {
        fn probe(&self, _request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            Err(source_invalid())
        }
    }

    struct TimeoutProbe;

    impl ReceiptProbe for TimeoutProbe {
        fn probe(&self, _request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "OWNER_RECEIPT_TIMEOUT",
                "The owner receipt probe timed out.",
            ))
        }
    }

    struct DefinitiveProbe;

    impl ReceiptProbe for DefinitiveProbe {
        fn probe(&self, _request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            Err(BusinessError::new(
                FailureKind::InvalidInput,
                "OWNER_RECEIPT_REJECTED",
                "The owner definitively rejected this receipt probe.",
            ))
        }
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn pending() -> (RecoveryState, ReconcileRequest) {
        let mut state = state();
        let request = request(&state);
        let noted = note_unknown(&mut state, &request).unwrap();
        assert_eq!(
            noted,
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        (state, request)
    }

    #[test]
    fn inconclusive_probe_escalates_to_manual_inbox_without_resend() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::Inconclusive);
        let resolution = reconcile(&mut state, &probe, &request).unwrap();
        let Resolution::Escalated {
            action_key,
            receipt_id,
            item,
        } = &resolution
        else {
            panic!("expected escalation")
        };
        assert_eq!(action_key, "k1");
        assert_eq!(*receipt_id, None);
        assert_eq!(item.action_key(), "k1");
        assert_eq!(item.node_id(), "n1");
        assert_eq!(item.reason(), ManualItemReason::UnknownOutcome);
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(manual_items(&state, &scope()).unwrap(), vec![item.clone()]);
        request.expected_revision = state.revision();
        let again = reconcile(&mut state, &probe, &request).unwrap();
        assert_eq!(again, resolution);
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(
            code(state.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
    }

    #[test]
    fn confirmed_success_probe_settles_without_inbox() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let resolution = reconcile(&mut state, &probe, &request).unwrap();
        assert_eq!(
            resolution,
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(state.inbox().is_empty());
        assert_eq!(probe.calls(), 1);
    }

    #[test]
    fn confirmed_failure_probe_returns_retry_decision_without_sending() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedFailure);
        let resolution = reconcile(&mut state, &probe, &request).unwrap();
        assert_eq!(
            resolution,
            Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn duplicate_reconcile_replays_without_reprobing_or_mutating() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        reconcile(&mut state, &probe, &request).unwrap();
        let revision = state.revision();
        let duplicate = reconcile(&mut state, &probe, &request).unwrap();
        assert_eq!(
            duplicate,
            Resolution::Duplicate {
                decision: RecoveryDecision::Settled {
                    action_key: "k1".into()
                },
            }
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.revision(), revision);
        let noted = note_unknown(&mut state, &request).unwrap();
        assert_eq!(noted, duplicate);
        assert_eq!(state.revision(), revision);
    }

    #[test]
    fn duplicate_unknown_note_is_idempotent() {
        let mut state = state();
        let request = request(&state);
        let first = note_unknown(&mut state, &request).unwrap();
        let revision = state.revision();
        let mut replay = request.clone();
        replay.expected_revision = revision;
        assert_eq!(note_unknown(&mut state, &replay).unwrap(), first);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
    }

    #[test]
    fn stale_revision_rejected_before_probe() {
        let (mut state, request) = pending();
        let revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let stale = ReconcileRequest {
            expected_revision: revision - 1,
            ..request.clone()
        };
        assert_eq!(
            code(reconcile(&mut state, &probe, &stale)),
            "GRAPH_RECONCILE_STALE_REVISION"
        );
        assert_eq!(
            reconcile(&mut state, &probe, &stale).unwrap_err().kind,
            FailureKind::Conflict
        );
        assert_eq!(probe.calls(), 0);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn stale_receipt_rejected_without_mutation() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let mut old = receipt(&request, ProbeResult::ConfirmedSuccess);
        old.observed_at = request.now - MAX_RECEIPT_AGE_MS - 1;
        let probe = FixedReceiptProbe { receipt: old };
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_RECEIPT_STALE"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
        let mut boundary = receipt(&request, ProbeResult::ConfirmedSuccess);
        boundary.observed_at = request.now - MAX_RECEIPT_AGE_MS;
        let probe = FixedReceiptProbe { receipt: boundary };
        assert!(reconcile(&mut state, &probe, &request).is_ok());
    }

    #[test]
    fn cross_scope_requests_and_receipts_rejected() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let mut foreign = request.clone();
        foreign.scope.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(reconcile(&mut state, &probe, &foreign)),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
        let mut foreign = request.clone();
        foreign.scope.workflow = "settle".into();
        assert_eq!(
            code(reconcile(&mut state, &probe, &foreign)),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
        assert_eq!(probe.calls(), 0);
        let mut foreign_receipt = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign_receipt.scope.product = "crm".into();
        let foreign_probe = FixedReceiptProbe {
            receipt: foreign_receipt,
        };
        assert_eq!(
            code(reconcile(&mut state, &foreign_probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut foreign_receipt = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign_receipt.scope.run_key = "run-2".into();
        let foreign_probe = FixedReceiptProbe {
            receipt: foreign_receipt,
        };
        assert_eq!(
            code(reconcile(&mut state, &foreign_probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut foreign_receipt = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign_receipt.owner_id = "owner-cmd-2".into();
        let foreign_probe = FixedReceiptProbe {
            receipt: foreign_receipt,
        };
        assert_eq!(
            code(reconcile(&mut state, &foreign_probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
        assert_eq!(
            code(manual_items(&state, &foreign.scope)),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn receipt_for_other_attempt_rejected_without_mutation() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let mut other_attempt = receipt(&request, ProbeResult::ConfirmedSuccess);
        other_attempt.attempt = request.attempt + 1;
        let probe = FixedReceiptProbe {
            receipt: other_attempt,
        };
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert!(reconcile(&mut state, &probe, &request).is_ok());
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
    }

    #[test]
    fn receipt_for_other_action_node_rejected_without_mutation() {
        let (mut state, mut request) = pending();
        let mut other_request = request.clone();
        other_request.action_key = "k2".into();
        other_request.node_id = "n2".into();
        other_request.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &other_request).unwrap(),
            Resolution::PendingProbe {
                action_key: "k2".into()
            }
        );
        request.expected_revision = state.revision();
        let revision = state.revision();
        let counting = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let mut cross = request.clone();
        cross.action_key = "k2".into();
        cross.node_id = "n1".into();
        assert_eq!(
            code(reconcile(&mut state, &counting, &cross)),
            "GRAPH_RECONCILE_KEY_CONFLICT"
        );
        assert_eq!(counting.calls(), 0);
        assert_eq!(state.revision(), revision);
        for (action_key, node_id) in [("k2", "n2"), ("k1", "n2"), ("k2", "n1")] {
            let mut foreign = receipt(&request, ProbeResult::ConfirmedSuccess);
            foreign.action_key = action_key.into();
            foreign.node_id = node_id.into();
            let probe = FixedReceiptProbe { receipt: foreign };
            assert_eq!(
                code(reconcile(&mut state, &probe, &request)),
                "GRAPH_RECONCILE_SOURCE_INVALID"
            );
            assert_eq!(state.revision(), revision);
            assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
            assert_eq!(state.record("k1").unwrap().attempts(), 1);
            assert_eq!(state.record("k2").unwrap().outcome(), Outcome::Unknown);
            assert_eq!(state.record("k2").unwrap().attempts(), 1);
            assert_eq!(state.record("k2").unwrap().node_id(), "n2");
            assert!(state.inbox().is_empty());
        }
        let mut foreign = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign.owner_id = "owner-cmd-2".into();
        let probe = FixedReceiptProbe { receipt: foreign };
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut foreign = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign.scope.company = CompanyId::new("company-2").unwrap();
        let probe = FixedReceiptProbe { receipt: foreign };
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k2").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &probe, &request).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record("k2").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k2").unwrap().attempts(), 1);
        assert_eq!(state.record("k2").unwrap().node_id(), "n2");
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn owner_receipt_scope_binds_request_product_and_run() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let owner = FixedReceiptProbe {
            receipt: receipt(&request, ProbeResult::ConfirmedSuccess),
        };
        let mut foreign = request.clone();
        foreign.scope.product = "crm".into();
        assert_eq!(
            code(reconcile(&mut state, &owner, &foreign)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut foreign = request.clone();
        foreign.scope.run_key = "run-2".into();
        assert_eq!(
            code(reconcile(&mut state, &owner, &foreign)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn unknown_key_rejected_and_inconclusive_probe_escalates_without_retry() {
        let mut state = state();
        let request = request(&state);
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_KEY_UNKNOWN"
        );
        assert_eq!(probe.calls(), 0);
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let resolution = reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::Inconclusive),
            &request,
        )
        .unwrap();
        let Resolution::Escalated {
            action_key,
            receipt_id,
            item,
        } = &resolution
        else {
            panic!("expected escalation")
        };
        assert_eq!(action_key, "k1");
        assert_eq!(*receipt_id, None);
        assert_eq!(item.action_key(), "k1");
        assert_eq!(item.node_id(), "n1");
        assert_eq!(item.reason(), ManualItemReason::UnknownOutcome);
        assert_eq!(state.revision(), revision + 1);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.inbox(), std::slice::from_ref(item));
        assert_eq!(
            code(state.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
    }

    #[test]
    fn manual_escalation_is_scoped_and_idempotent() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let resolution = escalate_unknown(&mut state, &request).unwrap();
        let Resolution::Escalated {
            action_key,
            receipt_id,
            item,
        } = &resolution
        else {
            panic!("expected escalation")
        };
        assert_eq!(action_key, "k1");
        assert_eq!(*receipt_id, None);
        assert_eq!(item.reason(), ManualItemReason::UnknownOutcome);
        let revision = state.revision();
        let mut again = request.clone();
        again.expected_revision = revision;
        assert_eq!(escalate_unknown(&mut state, &again).unwrap(), resolution);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.inbox().len(), 1);
        let mut foreign = again.clone();
        foreign.scope.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(escalate_unknown(&mut state, &foreign)),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
        let mut stale = again.clone();
        stale.expected_revision = revision - 1;
        assert_eq!(escalate_unknown(&mut state, &stale).unwrap(), resolution);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.inbox().len(), 1);
    }

    #[test]
    fn unknown_note_replay_with_original_revision_is_idempotent() {
        let mut state = state();
        let request = request(&state);
        let first = note_unknown(&mut state, &request).unwrap();
        let revision = state.revision();
        assert_eq!(note_unknown(&mut state, &request).unwrap(), first);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn escalate_with_stale_revision_before_escalation_rejected() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision() - 1;
        let revision = state.revision();
        assert_eq!(
            code(escalate_unknown(&mut state, &request)),
            "GRAPH_RECONCILE_STALE_REVISION"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn escalated_reconcile_replay_with_stale_revision_skips_probe_and_writes() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let stale_request = request.clone();
        let probe = CountingProbe::new(ProbeResult::Inconclusive);
        let resolution = reconcile(&mut state, &probe, &request).unwrap();
        let revision = state.revision();
        let replay = reconcile(&mut state, &probe, &stale_request).unwrap();
        let Resolution::Escalated {
            action_key,
            receipt_id,
            item,
        } = &replay
        else {
            panic!("expected escalation replay")
        };
        assert_eq!(action_key, "k1");
        assert_eq!(*receipt_id, None);
        assert_eq!(replay, resolution);
        let Resolution::Escalated { item: original, .. } = &resolution else {
            panic!("expected escalation")
        };
        assert_eq!(item, original);
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.inbox().len(), 1);
        request.expected_revision = revision;
        let late = FixedReceiptProbe {
            receipt: receipt(&request, ProbeResult::ConfirmedSuccess),
        };
        assert_eq!(
            reconcile(&mut state, &late, &request).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn invalid_requests_and_mismatched_attempts_rejected() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let mut bad = request.clone();
        bad.owner_id = String::new();
        assert_eq!(
            code(reconcile(&mut state, &probe, &bad)),
            "GRAPH_RECONCILE_INVALID"
        );
        let mut bad = request.clone();
        bad.attempt = 2;
        assert_eq!(
            code(reconcile(&mut state, &probe, &bad)),
            "GRAPH_RECONCILE_KEY_CONFLICT"
        );
        let mut bad = request.clone();
        bad.node_id = "n2".into();
        assert_eq!(
            code(reconcile(&mut state, &probe, &bad)),
            "GRAPH_RECONCILE_KEY_CONFLICT"
        );
        assert_eq!(probe.calls(), 0);
    }

    #[test]
    fn late_opposite_receipt_after_terminal_success_does_not_regress() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        reconcile(&mut state, &probe, &request).unwrap();
        let revision = state.revision();
        let mut late_receipt = receipt(&request, ProbeResult::ConfirmedFailure);
        late_receipt.observed_at = request.now - 60_000;
        let late = FixedReceiptProbe {
            receipt: late_receipt,
        };
        let settled = Resolution::Duplicate {
            decision: RecoveryDecision::Settled {
                action_key: "k1".into(),
            },
        };
        assert_eq!(reconcile(&mut state, &late, &request).unwrap(), settled);
        let counting = CountingProbe::new(ProbeResult::ConfirmedFailure);
        assert_eq!(
            reconcile(&mut state, &counting, &request).unwrap(),
            settled
        );
        assert_eq!(counting.calls(), 0);
        assert_eq!(state.revision(), revision);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(state.inbox().is_empty());
        let mut foreign = request.clone();
        foreign.scope.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(reconcile(&mut state, &counting, &foreign)),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
        assert_eq!(counting.calls(), 0);
        assert_eq!(state.revision(), revision);
    }

    #[test]
    fn late_attempt1_and_cross_tenant_receipts_rejected_on_retry() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let failure = CountingProbe::new(ProbeResult::ConfirmedFailure);
        reconcile(&mut state, &failure, &request).unwrap();
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        let mut retry = request.clone();
        retry.attempt = 2;
        retry.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &retry).unwrap(),
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        retry.expected_revision = state.revision();
        let revision = state.revision();
        let mut late = receipt(&request, ProbeResult::ConfirmedSuccess);
        late.observed_at = request.now - 60_000;
        let late_probe = FixedReceiptProbe { receipt: late };
        assert_eq!(
            code(reconcile(&mut state, &late_probe, &retry)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut foreign_receipt = receipt(&retry, ProbeResult::ConfirmedSuccess);
        foreign_receipt.scope.company = CompanyId::new("company-2").unwrap();
        let foreign_probe = FixedReceiptProbe {
            receipt: foreign_receipt,
        };
        assert_eq!(
            code(reconcile(&mut state, &foreign_probe, &retry)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 2);
        let success = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &success, &retry).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 2);
    }

    #[test]
    fn late_success_after_operator_resolution_and_retry_does_not_reapply_next_node() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        assert!(matches!(
            reconcile(
                &mut state,
                &CountingProbe::new(ProbeResult::Inconclusive),
                &request
            )
            .unwrap(),
            Resolution::Escalated { .. }
        ));
        request.expected_revision = state.revision();
        assert_eq!(
            reconcile(
                &mut state,
                &CountingProbe::new(ProbeResult::ConfirmedFailure),
                &request
            )
            .unwrap(),
            Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            }
        );
        let mut retry = request.clone();
        retry.attempt = 2;
        retry.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &retry).unwrap(),
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        retry.expected_revision = state.revision();
        assert_eq!(
            reconcile(
                &mut state,
                &CountingProbe::new(ProbeResult::ConfirmedSuccess),
                &retry
            )
            .unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        let mut next = request.clone();
        next.action_key = "k2".into();
        next.node_id = "n2".into();
        next.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &next).unwrap(),
            Resolution::PendingProbe {
                action_key: "k2".into()
            }
        );
        next.expected_revision = state.revision();
        assert_eq!(
            reconcile(
                &mut state,
                &CountingProbe::new(ProbeResult::ConfirmedSuccess),
                &next
            )
            .unwrap(),
            Resolution::Settled {
                action_key: "k2".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        let revision = state.revision();
        let late = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            code(reconcile(&mut state, &late, &request)),
            "GRAPH_RECONCILE_KEY_CONFLICT"
        );
        assert_eq!(late.calls(), 0);
        assert_eq!(state.revision(), revision);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 2);
        assert_eq!(
            state.record("k2").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record("k2").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn receipt_validate_rejects_matching_but_malformed_identity() {
        let (_state, request) = pending();
        let mut bad_request = request.clone();
        bad_request.owner_id = String::new();
        let bad = receipt(&bad_request, ProbeResult::ConfirmedSuccess);
        assert_eq!(code(bad.validate(&bad_request)), "GRAPH_RECONCILE_INVALID");
        let mut bad_request = request.clone();
        bad_request.scope.product = String::new();
        let bad = receipt(&bad_request, ProbeResult::ConfirmedSuccess);
        assert!(bad.validate(&bad_request).is_err());
    }

    #[test]
    fn probe_unavailable_stays_pending_then_settles_once() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let pending_probe = reconcile(&mut state, &FailingProbe, &request).unwrap();
        assert_eq!(
            pending_probe,
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
        assert_eq!(
            code(state.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &probe, &request).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn room_charge_lost_reply_settles_once_from_trusted_receipt() {
        let action_key = format!("pos-room-charge-{}", "a".repeat(64));
        let payload_hash = "c".repeat(64);
        let room_scope = GraphRunScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "pos".into(),
            workflow: "charge_to_room".into(),
            run_key: "run-room-1".into(),
        };
        let mut state = RecoveryState::new(
            "company-1",
            "charge_to_room",
            RetryPolicy::new(3, 100, 250).unwrap(),
        )
        .unwrap();
        let request = ReconcileRequest {
            scope: room_scope.clone(),
            owner_id: "pos-owner".into(),
            action_key: action_key.clone(),
            node_id: "charge_to_room".into(),
            reversible: true,
            attempt: 1,
            expected_revision: state.revision(),
            now: NOW,
        };
        assert_eq!(
            note_unknown(&mut state, &request).unwrap(),
            Resolution::PendingProbe {
                action_key: action_key.clone()
            }
        );
        let mut request = request;
        request.expected_revision = state.revision();
        let revision = state.revision();
        let mut foreign = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign.scope.run_key = "run-room-2".into();
        foreign.receipt_id = payload_hash.clone();
        assert_eq!(
            code(reconcile(
                &mut state,
                &FixedReceiptProbe { receipt: foreign },
                &request
            )),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record(&action_key).unwrap().outcome(), Outcome::Unknown);
        assert_eq!(
            reconcile(&mut state, &TimeoutProbe, &request).unwrap(),
            Resolution::PendingProbe {
                action_key: action_key.clone()
            }
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record(&action_key).unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record(&action_key).unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
        let mut trusted = receipt(&request, ProbeResult::ConfirmedSuccess);
        trusted.receipt_id = payload_hash.clone();
        trusted.observed_at = request.now - 60_000;
        assert_eq!(
            reconcile(
                &mut state,
                &FixedReceiptProbe { receipt: trusted },
                &request
            )
            .unwrap(),
            Resolution::Settled {
                action_key: action_key.clone(),
                receipt_id: payload_hash.clone(),
            }
        );
        assert_eq!(
            state.record(&action_key).unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record(&action_key).unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
        let settled_revision = state.revision();
        let counting = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &counting, &request).unwrap(),
            Resolution::Duplicate {
                decision: RecoveryDecision::Settled {
                    action_key: action_key.clone()
                },
            }
        );
        assert_eq!(counting.calls(), 0);
        assert_eq!(state.revision(), settled_revision);
    }

    #[test]
    fn timeout_and_unavailable_owner_never_record_failure() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let pending_probe = Resolution::PendingProbe {
            action_key: "k1".into(),
        };
        assert_eq!(
            reconcile(&mut state, &TimeoutProbe, &request).unwrap(),
            pending_probe
        );
        assert_eq!(
            reconcile(&mut state, &FailingProbe, &request).unwrap(),
            pending_probe
        );
        assert_eq!(
            code(reconcile(&mut state, &DefinitiveProbe, &request)),
            "OWNER_RECEIPT_REJECTED"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
        let mut delayed = receipt(&request, ProbeResult::ConfirmedFailure);
        delayed.observed_at = request.now - 60_000;
        assert_eq!(
            reconcile(
                &mut state,
                &FixedReceiptProbe { receipt: delayed },
                &request
            )
            .unwrap(),
            Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn timeout_and_malformed_keep_escalation_without_mutation() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::Inconclusive);
        let first = reconcile(&mut state, &probe, &request).unwrap();
        let Resolution::Escalated { item, .. } = &first else {
            panic!("expected escalation")
        };
        let item = item.clone();
        let revision = state.revision();
        request.expected_revision = revision;
        let replay = Resolution::Escalated {
            action_key: "k1".into(),
            receipt_id: None,
            item: item.clone(),
        };
        assert_eq!(
            reconcile(&mut state, &FailingProbe, &request).unwrap(),
            replay
        );
        let mut bad = receipt(&request, ProbeResult::ConfirmedSuccess);
        bad.owner_id = "owner-cmd-2".into();
        let bad_probe = FixedReceiptProbe { receipt: bad };
        assert_eq!(
            reconcile(&mut state, &bad_probe, &request).unwrap(),
            replay
        );
        let mut stale = receipt(&request, ProbeResult::ConfirmedSuccess);
        stale.observed_at = request.now - MAX_RECEIPT_AGE_MS - 1;
        let stale_probe = FixedReceiptProbe { receipt: stale };
        assert_eq!(
            reconcile(&mut state, &stale_probe, &request).unwrap(),
            replay
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.inbox().len(), 1);
        let again_probe = CountingProbe::new(ProbeResult::Inconclusive);
        assert_eq!(
            reconcile(&mut state, &again_probe, &request).unwrap(),
            first
        );
        assert_eq!(again_probe.calls(), 1);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        let late = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &late, &request).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert!(state.inbox().is_empty());
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
    }

    #[test]
    fn terminal_failure_manual_review_replays_once() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::ConfirmedFailure),
            &request,
        )
        .unwrap();
        assert!(state.inbox().is_empty());
        let mut request = request.clone();
        request.attempt = 2;
        request.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &request).unwrap(),
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        request.expected_revision = state.revision();
        reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::ConfirmedFailure),
            &request,
        )
        .unwrap();
        assert!(state.inbox().is_empty());
        request.attempt = 3;
        request.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &request).unwrap(),
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        request.expected_revision = state.revision();
        let probe = CountingProbe::new(ProbeResult::ConfirmedFailure);
        let manual = RecoveryDecision::ManualReview {
            action_key: "k1".into(),
            reason: ManualItemReason::RetriesExhausted,
        };
        assert_eq!(
            reconcile(&mut state, &probe, &request).unwrap(),
            Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: manual.clone(),
            }
        );
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(
            state.inbox()[0].reason(),
            ManualItemReason::RetriesExhausted
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 3);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        let revision = state.revision();
        assert_eq!(
            reconcile(&mut state, &probe, &request).unwrap(),
            Resolution::Duplicate { decision: manual }
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(state.record("k1").unwrap().attempts(), 3);
    }

    #[test]
    fn escalated_unknown_delayed_failure_confirmation_retries() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let escalated = reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::Inconclusive),
            &request,
        )
        .unwrap();
        let Resolution::Escalated { item, .. } = &escalated else {
            panic!("expected escalation")
        };
        let item = item.clone();
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.inbox(), std::slice::from_ref(&item));
        request.expected_revision = state.revision();
        let mut delayed = receipt(&request, ProbeResult::ConfirmedFailure);
        delayed.observed_at = request.now - 60_000;
        let delayed_probe = FixedReceiptProbe { receipt: delayed };
        assert_eq!(
            reconcile(&mut state, &delayed_probe, &request).unwrap(),
            Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
        let revision = state.revision();
        assert!(matches!(
            reconcile(&mut state, &delayed_probe, &request).unwrap(),
            Resolution::Duplicate { .. }
        ));
        let success_probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert!(matches!(
            reconcile(&mut state, &success_probe, &request).unwrap(),
            Resolution::Duplicate { .. }
        ));
        assert_eq!(success_probe.calls(), 0);
        assert_eq!(state.revision(), revision);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn escalated_reconcile_rejects_wrong_company_and_key_without_retry() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let escalated = reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::Inconclusive),
            &request,
        )
        .unwrap();
        let Resolution::Escalated { item, .. } = &escalated else {
            panic!("expected escalation")
        };
        let item = item.clone();
        let revision = state.revision();
        request.expected_revision = revision;
        let mut wrong_company = receipt(&request, ProbeResult::ConfirmedSuccess);
        wrong_company.scope.company = CompanyId::new("company-2").unwrap();
        let probe = FixedReceiptProbe {
            receipt: wrong_company,
        };
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut wrong_key = receipt(&request, ProbeResult::ConfirmedSuccess);
        wrong_key.action_key = "k2".into();
        let probe = FixedReceiptProbe { receipt: wrong_key };
        assert_eq!(
            code(reconcile(&mut state, &probe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(
            code(reconcile(&mut state, &SourceInvalidProbe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.inbox(), std::slice::from_ref(&item));
        assert_eq!(
            code(state.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &probe, &request).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn escalated_unknown_missing_or_mismatched_failure_receipt_never_retries() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let escalated = reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::Inconclusive),
            &request,
        )
        .unwrap();
        let Resolution::Escalated { item, .. } = &escalated else {
            panic!("expected escalation")
        };
        let item = item.clone();
        let revision = state.revision();
        request.expected_revision = revision;
        assert_eq!(
            reconcile(&mut state, &FailingProbe, &request).unwrap(),
            escalated
        );
        assert_eq!(
            code(reconcile(&mut state, &SourceInvalidProbe, &request)),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        let mut wrong_owner = receipt(&request, ProbeResult::ConfirmedFailure);
        wrong_owner.owner_id = "owner-cmd-2".into();
        let mut wrong_attempt = receipt(&request, ProbeResult::ConfirmedFailure);
        wrong_attempt.attempt = request.attempt + 1;
        let mut wrong_node = receipt(&request, ProbeResult::ConfirmedFailure);
        wrong_node.node_id = "n2".into();
        let mut stale = receipt(&request, ProbeResult::ConfirmedFailure);
        stale.observed_at = request.now - MAX_RECEIPT_AGE_MS - 1;
        for bad in [wrong_owner, wrong_attempt, wrong_node, stale] {
            let probe = FixedReceiptProbe { receipt: bad };
            assert_eq!(reconcile(&mut state, &probe, &request).unwrap(), escalated);
            assert_eq!(state.revision(), revision);
            assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
            assert_eq!(state.record("k1").unwrap().attempts(), 1);
            assert_eq!(state.inbox(), std::slice::from_ref(&item));
        }
        assert_eq!(
            code(state.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        let probe = FixedReceiptProbe {
            receipt: receipt(&request, ProbeResult::ConfirmedFailure),
        };
        assert_eq!(
            reconcile(&mut state, &probe, &request).unwrap(),
            Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn late_success_after_terminal_failure_does_not_settle() {
        let (mut state, mut request) = pending();
        let manual = RecoveryDecision::ManualReview {
            action_key: "k1".into(),
            reason: ManualItemReason::RetriesExhausted,
        };
        for attempt in 1..=3 {
            request.attempt = attempt;
            request.expected_revision = state.revision();
            if attempt > 1 {
                assert_eq!(
                    note_unknown(&mut state, &request).unwrap(),
                    Resolution::PendingProbe {
                        action_key: "k1".into()
                    }
                );
                request.expected_revision = state.revision();
            }
            let probe = CountingProbe::new(ProbeResult::ConfirmedFailure);
            let resolution = reconcile(&mut state, &probe, &request).unwrap();
            if attempt == 3 {
                assert_eq!(
                    resolution,
                    Resolution::ConfirmedFailure {
                        action_key: "k1".into(),
                        receipt_id: "rcpt-1".into(),
                        decision: manual.clone(),
                    }
                );
            }
        }
        assert_eq!(state.record("k1").unwrap().attempts(), 3);
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(
            state.inbox()[0].reason(),
            ManualItemReason::RetriesExhausted
        );
        let revision = state.revision();
        let success = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &success, &request).unwrap(),
            Resolution::Duplicate {
                decision: manual.clone()
            }
        );
        let mut next = request.clone();
        next.attempt = 4;
        next.expected_revision = revision;
        assert_eq!(
            note_unknown(&mut state, &next).unwrap(),
            Resolution::Duplicate {
                decision: manual.clone()
            }
        );
        assert_eq!(code(reconcile(&mut state, &success, &next)), "GRAPH_RECONCILE_KEY_CONFLICT");
        let mut escalate = request.clone();
        escalate.expected_revision = revision;
        assert_eq!(
            escalate_unknown(&mut state, &escalate).unwrap(),
            Resolution::Duplicate { decision: manual }
        );
        assert_eq!(success.calls(), 0);
        assert_eq!(state.revision(), revision);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 3);
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(
            state.inbox()[0].reason(),
            ManualItemReason::RetriesExhausted
        );
    }

    #[test]
    fn late_success_after_polling_retry_settles_once_and_blocks_retry() {
        let (mut state, request) = pending();
        let resolutions = reconcile_uncertain(
            &mut state,
            &CountingProbe::new(ProbeResult::ConfirmedFailure),
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(
            resolutions,
            vec![Ok(Resolution::ConfirmedFailure {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            })]
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert!(state.inbox().is_empty());
        let mut late = request.clone();
        late.expected_revision = state.revision();
        assert_eq!(
            uncertain_intents(&state, &scope()).unwrap(),
            vec![UncertainIntent {
                action_key: "k1".into(),
                node_id: "n1".into(),
                reversible: true,
                attempt: 1,
            }]
        );
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let resolutions = reconcile_uncertain(
            &mut state,
            &probe,
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(
            resolutions,
            vec![Ok(Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            })]
        );
        assert_eq!(probe.calls(), 1);
        assert!(uncertain_intents(&state, &scope()).unwrap().is_empty());
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
        assert!(manual_items(&state, &scope()).unwrap().is_empty());
        let mut retry = request.clone();
        retry.attempt = 2;
        retry.expected_revision = state.revision();
        assert_eq!(
            code(note_unknown(&mut state, &retry)),
            "GRAPH_RECONCILE_KEY_CONFLICT"
        );
        let counting = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            code(reconcile(&mut state, &counting, &retry)),
            "GRAPH_RECONCILE_KEY_CONFLICT"
        );
        assert_eq!(counting.calls(), 0);
        assert_eq!(
            reconcile(&mut state, &probe, &late).unwrap(),
            Resolution::Duplicate {
                decision: RecoveryDecision::Settled {
                    action_key: "k1".into()
                },
            }
        );
        assert_eq!(probe.calls(), 1);
    }

    #[test]
    fn late_unconfirmed_outcome_after_retry_keeps_duplicate_without_review() {
        let (mut state, request) = pending();
        reconcile_uncertain(
            &mut state,
            &CountingProbe::new(ProbeResult::ConfirmedFailure),
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        let revision = state.revision();
        let duplicate = Resolution::Duplicate {
            decision: RecoveryDecision::Retry {
                action_key: "k1".into(),
                next_attempt: 2,
                delay_ms: 100,
            },
        };
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(reconcile(&mut state, &probe, &request).unwrap(), duplicate);
        assert_eq!(probe.calls(), 0);
        let mut late = request.clone();
        late.expected_revision = revision;
        for outcome in [ProbeResult::ConfirmedFailure, ProbeResult::Inconclusive] {
            assert_eq!(
                reconcile(&mut state, &CountingProbe::new(outcome), &late).unwrap(),
                duplicate
            );
            assert_eq!(state.revision(), revision);
            assert_eq!(
                state.record("k1").unwrap().outcome(),
                Outcome::ConfirmedFailure
            );
            assert_eq!(state.record("k1").unwrap().attempts(), 1);
            assert!(state.inbox().is_empty());
        }
        assert_eq!(
            reconcile(&mut state, &FailingProbe, &late).unwrap(),
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
        let mut stale = receipt(&late, ProbeResult::ConfirmedSuccess);
        stale.observed_at = late.now - MAX_RECEIPT_AGE_MS - 1;
        assert_eq!(
            code(reconcile(
                &mut state,
                &FixedReceiptProbe { receipt: stale },
                &late
            )),
            "GRAPH_RECONCILE_RECEIPT_STALE"
        );
        let mut forged = receipt(&late, ProbeResult::ConfirmedSuccess);
        forged.owner_id = "owner-cmd-2".into();
        assert_eq!(
            code(reconcile(
                &mut state,
                &FixedReceiptProbe { receipt: forged },
                &late
            )),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert!(state.inbox().is_empty());
        let mut retry = request.clone();
        retry.attempt = 2;
        retry.expected_revision = revision;
        assert_eq!(
            note_unknown(&mut state, &retry).unwrap(),
            Resolution::PendingProbe {
                action_key: "k1".into()
            }
        );
    }

    #[test]
    fn late_temporary_unavailable_never_confirms_or_redispatches() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::ConfirmedFailure),
            &request,
        )
        .unwrap();
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        let revision = state.revision();
        request.expected_revision = revision;
        for probe in [
            &FailingProbe as &dyn ReceiptProbe,
            &TimeoutProbe as &dyn ReceiptProbe,
        ] {
            assert_eq!(
                reconcile(&mut state, probe, &request).unwrap(),
                Resolution::PendingProbe {
                    action_key: "k1".into()
                }
            );
            assert_eq!(state.revision(), revision);
            assert_eq!(
                state.record("k1").unwrap().outcome(),
                Outcome::ConfirmedFailure
            );
            assert_eq!(state.record("k1").unwrap().attempts(), 1);
            assert!(state.inbox().is_empty());
        }
        let mut foreign = receipt(&request, ProbeResult::ConfirmedSuccess);
        foreign.scope.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(reconcile(
                &mut state,
                &FixedReceiptProbe { receipt: foreign },
                &request
            )),
            "GRAPH_RECONCILE_SOURCE_INVALID"
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedFailure
        );
        assert_eq!(
            reconcile(
                &mut state,
                &CountingProbe::new(ProbeResult::ConfirmedFailure),
                &request
            )
            .unwrap(),
            Resolution::Duplicate {
                decision: RecoveryDecision::Retry {
                    action_key: "k1".into(),
                    next_attempt: 2,
                    delay_ms: 100,
                },
            }
        );
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
    }

    #[test]
    fn persisted_unknown_discovered_and_settled_by_status_probe_only() {
        let (state, request) = pending();
        assert!(state.inbox().is_empty());
        assert!(manual_items(&state, &scope()).unwrap().is_empty());
        let mut state = RecoveryState::parse(&state.encode().unwrap()).unwrap();
        assert_eq!(
            uncertain_intents(&state, &scope()).unwrap(),
            vec![UncertainIntent {
                action_key: "k1".into(),
                node_id: "n1".into(),
                reversible: true,
                attempt: 1,
            }]
        );
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let resolutions = reconcile_uncertain(
            &mut state,
            &probe,
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(
            resolutions,
            vec![Ok(Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            })]
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(uncertain_intents(&state, &scope()).unwrap().is_empty());
    }

    #[test]
    fn persisted_unknown_unavailable_stays_pending_then_inconclusive_escalates() {
        let (mut state, request) = pending();
        let resolutions = reconcile_uncertain(
            &mut state,
            &FailingProbe,
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(
            resolutions,
            vec![Ok(Resolution::PendingProbe {
                action_key: "k1".into()
            })]
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
        let probe = CountingProbe::new(ProbeResult::Inconclusive);
        let again = reconcile_uncertain(
            &mut state,
            &probe,
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(probe.calls(), 1);
        assert!(matches!(&again[0], Ok(Resolution::Escalated { .. })));
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.inbox().len(), 1);
    }

    #[test]
    fn uncertain_discovery_rejects_foreign_scope_without_probing() {
        let (mut state, request) = pending();
        let mut foreign = scope();
        foreign.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(uncertain_intents(&state, &foreign)),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            code(reconcile_uncertain(
                &mut state,
                &probe,
                &foreign,
                &request.owner_id,
                request.now,
            )),
            "GRAPH_RECONCILE_SCOPE_MISMATCH"
        );
        assert_eq!(probe.calls(), 0);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn sweep_continues_after_stale_receipt_and_settles_later_intent() {
        let (mut state, request) = pending();
        let mut second = request.clone();
        second.action_key = "k2".into();
        second.node_id = "n2".into();
        second.expected_revision = state.revision();
        assert_eq!(
            note_unknown(&mut state, &second).unwrap(),
            Resolution::PendingProbe {
                action_key: "k2".into()
            }
        );
        let probe = StaleKeyProbe {
            key: "k1".into(),
            calls: Mutex::new(0),
        };
        let resolutions = reconcile_uncertain(
            &mut state,
            &probe,
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(probe.calls(), 2);
        assert_eq!(resolutions.len(), 2);
        assert_eq!(
            resolutions[0].as_ref().unwrap_err().code,
            "GRAPH_RECONCILE_RECEIPT_STALE"
        );
        assert_eq!(
            resolutions[1],
            Ok(Resolution::Settled {
                action_key: "k2".into(),
                receipt_id: "rcpt-1".into(),
            })
        );
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(
            state.record("k2").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert!(state.inbox().is_empty());
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let resolutions = reconcile_uncertain(
            &mut state,
            &probe,
            &scope(),
            &request.owner_id,
            request.now,
        )
        .unwrap();
        assert_eq!(
            resolutions,
            vec![Ok(Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            })]
        );
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn id_validation_matches_workflow_char_limits() {
        let (state, request) = pending();
        let mut astral = request.clone();
        astral.action_key = "🔑".repeat(101);
        assert!(astral.validate().is_ok());
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        let mut bad = request.clone();
        bad.action_key = "a".repeat(124);
        assert_eq!(code(bad.validate()), "GRAPH_RECONCILE_INVALID");
        let mut bad = request.clone();
        bad.action_key = "k 1".into();
        assert_eq!(code(bad.validate()), "GRAPH_RECONCILE_INVALID");
        let mut bad = request.clone();
        bad.owner_id = "o 1".into();
        assert_eq!(code(bad.validate()), "GRAPH_RECONCILE_INVALID");
        let mut bad = request.clone();
        bad.node_id = "n\t1".into();
        assert_eq!(code(bad.validate()), "GRAPH_RECONCILE_INVALID");
        let mut bad = request.clone();
        bad.owner_id = "o".repeat(129);
        assert_eq!(code(bad.validate()), "GRAPH_RECONCILE_INVALID");
        let mut edge = request.clone();
        edge.owner_id = "o".repeat(128);
        edge.action_key = "a".repeat(123);
        assert!(edge.validate().is_ok());
        let mut bad_receipt = receipt(&request, ProbeResult::ConfirmedSuccess);
        bad_receipt.receipt_id = "r 1".into();
        assert_eq!(
            code(bad_receipt.validate(&request)),
            "GRAPH_RECONCILE_INVALID"
        );
        let mut comp = request.clone();
        comp.action_key = format!("comp:{}", "a".repeat(123));
        assert!(comp.validate().is_ok());
        let comp_receipt = receipt(&comp, ProbeResult::ConfirmedFailure);
        assert!(comp_receipt.validate(&comp).is_ok());
        let mut bad_comp = request.clone();
        bad_comp.action_key = format!("comp:{}", "a".repeat(124));
        assert_eq!(code(bad_comp.validate()), "GRAPH_RECONCILE_INVALID");
        let bad_comp_receipt = receipt(&bad_comp, ProbeResult::ConfirmedFailure);
        assert_eq!(
            code(bad_comp_receipt.validate(&bad_comp)),
            "GRAPH_RECONCILE_INVALID"
        );
    }

    #[test]
    fn note_unknown_mismatch_returns_reconcile_key_conflict() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let mut bad = request.clone();
        bad.node_id = "n2".into();
        let noted = note_unknown(&mut state, &bad).unwrap_err();
        assert_eq!(noted.code, "GRAPH_RECONCILE_KEY_CONFLICT");
        assert_eq!(noted.kind, FailureKind::Conflict);
        let probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        let probed = reconcile(&mut state, &probe, &bad).unwrap_err();
        assert_eq!(probed.code, noted.code);
        assert_eq!(probed.kind, noted.kind);
        assert_eq!(probe.calls(), 0);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
    }

    #[test]
    fn note_unknown_replay_after_escalation_returns_escalated() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let escalated = escalate_unknown(&mut state, &request).unwrap();
        let revision = state.revision();
        assert_eq!(note_unknown(&mut state, &request).unwrap(), escalated);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.inbox().len(), 1);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
    }

    #[test]
    fn escalate_terminal_with_stale_revision_replays_duplicate() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let claimed = request.clone();
        reconcile(
            &mut state,
            &CountingProbe::new(ProbeResult::ConfirmedSuccess),
            &request,
        )
        .unwrap();
        let revision = state.revision();
        assert_eq!(
            escalate_unknown(&mut state, &claimed).unwrap(),
            Resolution::Duplicate {
                decision: RecoveryDecision::Settled {
                    action_key: "k1".into()
                },
            }
        );
        assert_eq!(state.revision(), revision);
        assert!(state.inbox().is_empty());
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        let mut missing = claimed.clone();
        missing.action_key = "k9".into();
        assert_eq!(
            code(escalate_unknown(&mut state, &missing)),
            "GRAPH_RECONCILE_KEY_UNKNOWN"
        );
        assert_eq!(state.revision(), revision);
    }
}
