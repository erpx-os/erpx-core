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
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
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
            && ok_id(&self.action_key)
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
            || !ok_id(&self.action_key)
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
    check_revision(state, request.expected_revision)?;
    let decision = state.record_attempt(
        &request.action_key,
        &request.node_id,
        request.reversible,
        request.attempt,
        Outcome::Unknown,
    )?;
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
    check_revision(state, request.expected_revision)?;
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
            ) {
                return Err(error);
            }
            if let Some(item) = &prior {
                return Ok(Resolution::Escalated {
                    action_key: request.action_key.clone(),
                    receipt_id: None,
                    item: item.clone(),
                });
            }
            state.record_probe(&request.action_key, ProbeResult::Inconclusive)?;
            return Ok(Resolution::Escalated {
                action_key: request.action_key.clone(),
                receipt_id: None,
                item: escalated_item(state, &request.action_key)?,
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
    if receipt.outcome == ProbeResult::ConfirmedFailure {
        if let Some(item) = &prior {
            return Ok(Resolution::Escalated {
                action_key: request.action_key.clone(),
                receipt_id: None,
                item: item.clone(),
            });
        }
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
            receipt_id: Some(receipt.receipt_id),
            item: escalated_item(state, &request.action_key)?,
        },
    })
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

    struct SourceInvalidProbe;

    impl ReceiptProbe for SourceInvalidProbe {
        fn probe(&self, _request: &ReconcileRequest) -> Result<OwnerReceipt, BusinessError> {
            Err(source_invalid())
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
        assert_eq!(receipt_id.as_deref(), Some("rcpt-1"));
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
    fn unknown_key_rejected_and_probe_failure_escalates_without_retry() {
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
        let resolution = reconcile(&mut state, &FailingProbe, &request).unwrap();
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
    fn probe_unavailable_escalates_then_settles_once() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let revision = state.revision();
        let escalated = reconcile(&mut state, &FailingProbe, &request).unwrap();
        let Resolution::Escalated {
            action_key,
            receipt_id,
            item,
        } = &escalated
        else {
            panic!("expected escalation")
        };
        assert_eq!(action_key, "k1");
        assert_eq!(*receipt_id, None);
        assert_eq!(item.reason(), ManualItemReason::UnknownOutcome);
        assert_eq!(state.revision(), revision + 1);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.inbox().len(), 1);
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
    fn escalated_unknown_rejects_predated_failure_receipt_without_retry() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let escalated = reconcile(&mut state, &FailingProbe, &request).unwrap();
        let Resolution::Escalated { item, .. } = &escalated else {
            panic!("expected escalation")
        };
        let item = item.clone();
        let revision = state.revision();
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.inbox(), std::slice::from_ref(&item));
        request.expected_revision = revision;
        let mut predated = receipt(&request, ProbeResult::ConfirmedFailure);
        predated.observed_at = request.now - 60_000;
        let predated_probe = FixedReceiptProbe { receipt: predated };
        let replay = Resolution::Escalated {
            action_key: "k1".into(),
            receipt_id: None,
            item: item.clone(),
        };
        assert_eq!(
            reconcile(&mut state, &predated_probe, &request).unwrap(),
            replay
        );
        let fresh_probe = CountingProbe::new(ProbeResult::ConfirmedFailure);
        assert_eq!(
            reconcile(&mut state, &fresh_probe, &request).unwrap(),
            replay
        );
        assert_eq!(fresh_probe.calls(), 1);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.record("k1").unwrap().outcome(), Outcome::Unknown);
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert_eq!(state.inbox(), std::slice::from_ref(&item));
        assert_eq!(
            code(state.record_attempt("k1", "n1", true, 2, Outcome::ConfirmedFailure)),
            "GRAPH_RECOVERY_PROBE_REQUIRED"
        );
        let success_probe = CountingProbe::new(ProbeResult::ConfirmedSuccess);
        assert_eq!(
            reconcile(&mut state, &success_probe, &request).unwrap(),
            Resolution::Settled {
                action_key: "k1".into(),
                receipt_id: "rcpt-1".into(),
            }
        );
        assert_eq!(
            state.record("k1").unwrap().outcome(),
            Outcome::ConfirmedSuccess
        );
        assert_eq!(state.record("k1").unwrap().attempts(), 1);
        assert!(state.inbox().is_empty());
    }

    #[test]
    fn escalated_reconcile_rejects_wrong_company_and_key_without_retry() {
        let (mut state, mut request) = pending();
        request.expected_revision = state.revision();
        let escalated = reconcile(&mut state, &FailingProbe, &request).unwrap();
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
}
