use crate::domain::graph_approval::{
    ApprovalDecideArgs, ApprovalDecision, ApprovalScope, ApprovalState, ApprovalStatus, EnterArgs,
    MAX_ID_CHARS, named_authority,
};
use crate::domain::graph_checkpoint::{CheckpointScope, CheckpointState};
use crate::domain::task_decision::TaskDecisionAuthority;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin};

pub type InboxFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const MAX_OPEN: usize = 100;

pub struct DecideArgs<'a> {
    pub expected_revision: u64,
    pub scope: &'a ApprovalScope,
    pub decider: &'a str,
    pub action: ApprovalDecision,
    pub note: &'a str,
    pub key: &'a str,
    pub now: i64,
}

pub struct ResumeArgs<'a> {
    pub checkpoint: &'a CheckpointState,
    pub checkpoint_revision: u64,
    pub checkpoint_scope: &'a CheckpointScope,
    pub lease_generation: u64,
    pub step_key: &'a str,
    pub next_node: Option<&'a str>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_INBOX_INVALID",
        "Provide a valid tenant, decider, and inbox limit.",
    )
}

fn mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_SCOPE_MISMATCH",
        "Provide a decision for this tenant, run, node, and iteration.",
    )
}

fn self_decision() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_APPROVAL_SELF_DECISION",
        "This approval would be a self-approval.",
    )
}

fn not_current() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_APPROVAL_NOT_CURRENT_APPROVER",
        "Only the named approver of the current approval can decide.",
    )
}

fn expired() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_EXPIRED",
        "The approval window has closed; reload before deciding.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub trait AuthorityPort: Send {
    fn current<'a>(
        &'a mut self,
        state: &'a ApprovalState,
        decider: &'a str,
    ) -> InboxFuture<'a, TaskDecisionAuthority>;
}

pub fn resolve(state: &ApprovalState, decider: &str, live: bool) -> TaskDecisionAuthority {
    let base = named_authority(
        decider,
        state.approver_user_id(),
        state.approver_pool(),
        state.requester_user_id(),
        state.assignee_user_id(),
        state.phase(),
    );
    if live || !base.can_decide {
        return base;
    }
    TaskDecisionAuthority {
        can_decide: false,
        blocked_reason: Some("Only the named approver of the current step can decide.".into()),
    }
}

fn eligible(state: &ApprovalState, decider: &str, pooled: bool) -> bool {
    (state.approver_user_id() == decider
        || (pooled && state.approver_pool().iter().any(|id| id == decider)))
        && (state.phase() == "completion" || decider != state.requester_user_id())
        && state.assignee_user_id() != Some(decider)
}

fn finish(mut pending: Vec<ApprovalState>, limit: usize) -> Vec<ApprovalState> {
    pending.sort_by(|left, right| {
        left.expires_at()
            .cmp(&right.expires_at())
            .then_with(|| left.suspended_at().cmp(&right.suspended_at()))
            .then_with(|| left.scope().tenant_id().cmp(right.scope().tenant_id()))
            .then_with(|| left.scope().run_id().cmp(right.scope().run_id()))
            .then_with(|| left.scope().node_id().cmp(right.scope().node_id()))
            .then_with(|| left.scope().iteration().cmp(&right.scope().iteration()))
    });
    let mut seen = std::collections::HashSet::new();
    pending.retain(|state| seen.insert(state.scope().clone()));
    pending.truncate(limit);
    pending
}

pub fn open(
    states: &[ApprovalState],
    tenant_id: &str,
    decider: &str,
    now: i64,
    limit: usize,
) -> Result<Vec<ApprovalState>, BusinessError> {
    if !ok_id(tenant_id) || !ok_id(decider) || limit == 0 || limit > MAX_OPEN {
        return Err(invalid());
    }
    let mut pending = Vec::new();
    for state in states {
        if state.scope().tenant_id() != tenant_id {
            continue;
        }
        let state = state.resume_at(now)?;
        if state.status() == ApprovalStatus::Pending && eligible(&state, decider, false) {
            pending.push(state);
        }
    }
    Ok(finish(pending, limit))
}

pub async fn open_live<P: AuthorityPort>(
    port: &mut P,
    states: &[ApprovalState],
    tenant_id: &str,
    decider: &str,
    now: i64,
    limit: usize,
) -> Result<Vec<ApprovalState>, BusinessError> {
    if !ok_id(tenant_id) || !ok_id(decider) || limit == 0 || limit > MAX_OPEN {
        return Err(invalid());
    }
    let mut pending = Vec::new();
    for state in states {
        if state.scope().tenant_id() != tenant_id {
            continue;
        }
        let state = state.resume_at(now)?;
        if state.status() == ApprovalStatus::Pending && eligible(&state, decider, true) {
            let authority = port.current(&state, decider).await?;
            let expected = named_authority(
                decider,
                state.approver_user_id(),
                state.approver_pool(),
                state.requester_user_id(),
                state.assignee_user_id(),
                state.phase(),
            );
            if authority.can_decide
                && authority.can_decide == expected.can_decide
                && authority.blocked_reason == expected.blocked_reason
            {
                pending.push(state);
            }
        }
    }
    Ok(finish(pending, limit))
}

pub fn suspend(args: EnterArgs<'_>) -> Result<ApprovalState, BusinessError> {
    ApprovalState::enter(args)
}

pub async fn decide<P: AuthorityPort>(
    port: &mut P,
    state: &ApprovalState,
    args: DecideArgs<'_>,
) -> Result<ApprovalState, BusinessError> {
    let DecideArgs {
        expected_revision,
        scope,
        decider,
        action,
        note,
        key,
        now,
    } = args;
    if !ok_id(decider) || !ok_id(key) {
        return Err(invalid());
    }
    if scope != state.scope() {
        return Err(mismatch());
    }
    if state.assignee_user_id() == Some(decider)
        || (state.phase() != "completion" && decider == state.requester_user_id())
    {
        return Err(self_decision());
    }
    let effective_note = if note.trim().is_empty() {
        None
    } else {
        Some(note)
    };
    if now >= state.suspended_at()
        && state.decision_key() == Some(key)
        && state.decided_by() == Some(decider)
        && state.decision() == Some(action)
        && state.note() == effective_note
    {
        if now >= state.expires_at() {
            return Err(expired());
        }
        let authority = port.current(state, decider).await?;
        let expected = named_authority(
            decider,
            state.approver_user_id(),
            state.approver_pool(),
            state.requester_user_id(),
            state.assignee_user_id(),
            state.phase(),
        );
        if !expected.can_decide
            || authority.can_decide != expected.can_decide
            || authority.blocked_reason != expected.blocked_reason
        {
            return Err(not_current());
        }
        return state.resume();
    }
    let authority = port.current(state, decider).await?;
    let expected = named_authority(
        decider,
        state.approver_user_id(),
        state.approver_pool(),
        state.requester_user_id(),
        state.assignee_user_id(),
        state.phase(),
    );
    if !expected.can_decide
        || authority.can_decide != expected.can_decide
        || authority.blocked_reason != expected.blocked_reason
    {
        return Err(not_current());
    }
    state.decide(ApprovalDecideArgs {
        expected_revision,
        scope,
        decider_user_id: decider,
        authority: &authority,
        action,
        note,
        key,
        now,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decided {
    pub approval: ApprovalState,
    pub checkpoint: CheckpointState,
    pub resume_error: Option<BusinessError>,
}

pub fn resume(
    state: &ApprovalState,
    checkpoint: &CheckpointState,
    expected_revision: u64,
    scope: &CheckpointScope,
    lease_generation: u64,
    key: &str,
    next_node: Option<&str>,
) -> Result<CheckpointState, BusinessError> {
    state.complete_checkpoint(
        checkpoint,
        expected_revision,
        scope,
        lease_generation,
        key,
        next_node,
    )
}

pub async fn decide_and_resume<P: AuthorityPort>(
    port: &mut P,
    state: &ApprovalState,
    args: DecideArgs<'_>,
    resume_args: ResumeArgs<'_>,
) -> Result<Decided, BusinessError> {
    let ResumeArgs {
        checkpoint,
        checkpoint_revision,
        checkpoint_scope,
        lease_generation,
        step_key,
        next_node,
    } = resume_args;
    if checkpoint_scope != checkpoint.scope()
        || checkpoint.scope().tenant_id() != args.scope.tenant_id()
        || checkpoint.scope().run_id() != args.scope.run_id()
    {
        return Err(mismatch());
    }
    let approval = decide(port, state, args).await?;
    let (checkpoint, resume_error) = if approval.status() == ApprovalStatus::Approved {
        match resume(
            &approval,
            checkpoint,
            checkpoint_revision,
            checkpoint_scope,
            lease_generation,
            step_key,
            next_node,
        ) {
            Ok(resumed) => (resumed, None),
            Err(error) => (checkpoint.clone(), Some(error)),
        }
    } else {
        (checkpoint.clone(), None)
    };
    Ok(Decided {
        approval,
        checkpoint,
        resume_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_checkpoint::GraphPin;
    use crate::domain::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};

    #[derive(Default)]
    struct Scripted {
        live: bool,
        calls: usize,
        forged: Option<TaskDecisionAuthority>,
    }

    impl Scripted {
        fn live() -> Self {
            Self {
                live: true,
                calls: 0,
                forged: None,
            }
        }
    }

    impl AuthorityPort for Scripted {
        fn current<'a>(
            &'a mut self,
            state: &'a ApprovalState,
            decider: &'a str,
        ) -> InboxFuture<'a, TaskDecisionAuthority> {
            Box::pin(async move {
                self.calls += 1;
                Ok(if let Some(authority) = &self.forged {
                    authority.clone()
                } else {
                    resolve(state, decider, self.live)
                })
            })
        }
    }

    struct Failing;

    impl AuthorityPort for Failing {
        fn current<'a>(
            &'a mut self,
            _state: &'a ApprovalState,
            _decider: &'a str,
        ) -> InboxFuture<'a, TaskDecisionAuthority> {
            Box::pin(async {
                Err(BusinessError::invalid(
                    "TEST_PORT_UNAVAILABLE",
                    "unavailable",
                ))
            })
        }
    }

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".into(),
                    kind: NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "a".into(),
                    kind: NodeKind::Approval,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "e".into(),
                    kind: NodeKind::End,
                    label: None,
                    config: None,
                },
            ],
            vec![
                GraphEdge {
                    id: "e1".into(),
                    from: "s".into(),
                    to: "a".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "a".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn cp_scope() -> CheckpointScope {
        CheckpointScope::new("tenant-1", "run-1").unwrap()
    }

    fn scope() -> ApprovalScope {
        ApprovalScope::new("tenant-1", "run-1", "a", 0).unwrap()
    }

    fn pin() -> GraphPin {
        GraphPin::from_document("graph-1", 7, &document()).unwrap()
    }

    fn waiting() -> CheckpointState {
        CheckpointState::new(cp_scope(), pin(), "a").unwrap()
    }

    fn running() -> CheckpointState {
        waiting().acquire_lease(0, &cp_scope()).unwrap()
    }

    fn pending(
        approver: &str,
        pool: &[&str],
        requester: &str,
        assignee: Option<&str>,
        phase: &str,
        start: i64,
        expiry: i64,
    ) -> ApprovalState {
        suspend(EnterArgs {
            scope: scope(),
            checkpoint: &waiting(),
            approver_user_id: approver,
            approver_pool: pool,
            requester_user_id: requester,
            assignee_user_id: assignee,
            phase,
            suspended_at: start,
            expires_at: expiry,
        })
        .unwrap()
    }

    fn suspended() -> ApprovalState {
        pending(
            "approver-1",
            &["pool-2", "pool-1"],
            "requester-1",
            Some("assignee-1"),
            "start",
            100,
            200,
        )
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[test]
    fn open_lists_only_direct_pending_for_actor_scoped_to_tenant() {
        let direct = suspended();
        let pooled = pending(
            "other-1",
            &["approver-1"],
            "requester-1",
            None,
            "start",
            100,
            300,
        );
        let self_item = pending("requester-1", &[], "requester-1", None, "start", 100, 200);
        let assignee_item = pending(
            "approver-1",
            &[],
            "requester-1",
            Some("approver-1"),
            "start",
            100,
            200,
        );
        let foreign_cp = CheckpointState::new(
            CheckpointScope::new("tenant-2", "run-1").unwrap(),
            pin(),
            "a",
        )
        .unwrap();
        let foreign = suspend(EnterArgs {
            scope: ApprovalScope::new("tenant-2", "run-1", "a", 0).unwrap(),
            checkpoint: &foreign_cp,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let states = vec![pooled, direct, self_item, assignee_item, foreign];
        let list = open(&states, "tenant-1", "approver-1", 150, MAX_OPEN).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].approver_user_id(), "approver-1");
        assert_eq!(list[0].expires_at(), 200);
        let bounded = open(&states, "tenant-1", "approver-1", 150, 1).unwrap();
        assert_eq!(bounded.len(), 1);
        assert_eq!(bounded[0].expires_at(), 200);
        assert!(
            open(&states, "tenant-1", "approver-1", 200, MAX_OPEN)
                .unwrap()
                .iter()
                .all(|state| state.expires_at() > 200)
        );
        assert!(
            open(&states, "tenant-1", "stranger-1", 150, MAX_OPEN)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn open_rejects_bad_actor_tenant_and_limit() {
        let states = vec![suspended()];
        assert_eq!(
            code(open(&states, "tenant-1", "approver-1", 150, 0)),
            "GRAPH_INBOX_INVALID"
        );
        assert_eq!(
            code(open(&states, "tenant-1", "approver-1", 150, MAX_OPEN + 1)),
            "GRAPH_INBOX_INVALID"
        );
        assert_eq!(
            code(open(&states, "tenant-1", "has space", 150, MAX_OPEN)),
            "GRAPH_INBOX_INVALID"
        );
        assert_eq!(
            code(open(&states, "", "approver-1", 150, MAX_OPEN)),
            "GRAPH_INBOX_INVALID"
        );
    }

    #[test]
    fn suspend_binds_enter_and_rejects_foreign_checkpoint() {
        let state = pending("approver-1", &[], "requester-1", None, "start", 100, 200);
        assert_eq!(state.status(), ApprovalStatus::Pending);
        assert_eq!(state.revision(), 0);
        let foreign_cp = CheckpointState::new(
            CheckpointScope::new("tenant-2", "run-1").unwrap(),
            pin(),
            "a",
        )
        .unwrap();
        assert_eq!(
            code(suspend(EnterArgs {
                scope: scope(),
                checkpoint: &foreign_cp,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
    }

    #[tokio::test]
    async fn decide_approves_with_current_server_authority() {
        let mut port = Scripted::live();
        let state = decide(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(state.status(), ApprovalStatus::Approved);
        assert_eq!(state.revision(), 1);
        assert_eq!(state.decided_by(), Some("approver-1"));
        assert_eq!(state.decision_key(), Some("k1"));
        assert_eq!(port.calls, 1);
        let rejected = decide(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "pool-2",
                action: ApprovalDecision::Reject,
                note: "needs fixes",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        assert_eq!(rejected.decided_by(), Some("pool-2"));
        assert_eq!(rejected.note(), Some("needs fixes"));
        assert_eq!(port.calls, 2);
    }

    #[tokio::test]
    async fn decide_rejects_revoked_live_authority_and_forged_allow() {
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(revoked.calls, 1);
        let mut forged = Scripted {
            live: true,
            calls: 0,
            forged: Some(TaskDecisionAuthority {
                can_decide: true,
                blocked_reason: Some("forged".into()),
            }),
        };
        assert_eq!(
            code(
                decide(
                    &mut forged,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                decide(
                    &mut forged,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "stranger-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[tokio::test]
    async fn decide_rejects_start_requester_and_assignee_at_every_phase_without_port_call() {
        let mut port = Scripted::live();
        let requester_state =
            pending("requester-1", &[], "requester-1", None, "start", 100, 200);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &requester_state,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "requester-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        for phase in ["start", "completion"] {
            let assignee_state = pending(
                "assignee-1",
                &[],
                "requester-1",
                Some("assignee-1"),
                phase,
                100,
                200,
            );
            assert_eq!(
                code(
                    decide(
                        &mut port,
                        &assignee_state,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "assignee-1",
                            action: ApprovalDecision::Reject,
                            note: "self",
                            key: "k1",
                            now: 150
                        }
                    )
                    .await
                ),
                "GRAPH_APPROVAL_SELF_DECISION",
                "{phase}"
            );
        }
        assert_eq!(port.calls, 0);
    }

    #[tokio::test]
    async fn decide_allows_only_authorized_completion_requester() {
        for phase in ["start", "unknown", ""] {
            let authority = named_authority(
                "requester-1",
                "requester-1",
                &[],
                "requester-1",
                None,
                phase,
            );
            assert!(!authority.can_decide, "{phase}");
            assert_eq!(
                authority.blocked_reason.as_deref(),
                Some("This approval would be a self-approval.")
            );
        }
        let direct = pending(
            "requester-1",
            &[],
            "requester-1",
            None,
            "completion",
            100,
            200,
        );
        let pooled = pending(
            "approver-1",
            &["requester-1"],
            "requester-1",
            None,
            "completion",
            100,
            200,
        );
        let start_direct = pending(
            "requester-1",
            &[],
            "requester-1",
            None,
            "start",
            100,
            200,
        );
        let requester_only = pending(
            "approver-1",
            &[],
            "requester-1",
            None,
            "completion",
            100,
            200,
        );
        let triple = pending(
            "requester-1",
            &[],
            "requester-1",
            Some("requester-1"),
            "completion",
            100,
            200,
        );
        let assignee_pool = pending(
            "approver-1",
            &["assignee-1"],
            "requester-1",
            Some("assignee-1"),
            "completion",
            100,
            200,
        );
        assert_eq!(
            open(
                std::slice::from_ref(&direct),
                "tenant-1",
                "requester-1",
                150,
                MAX_OPEN
            )
            .unwrap(),
            vec![direct.clone()]
        );
        assert!(
            open(
                std::slice::from_ref(&start_direct),
                "tenant-1",
                "requester-1",
                150,
                MAX_OPEN
            )
            .unwrap()
            .is_empty()
        );
        assert!(
            open(
                std::slice::from_ref(&requester_only),
                "tenant-1",
                "requester-1",
                150,
                MAX_OPEN
            )
            .unwrap()
            .is_empty()
        );
        assert!(
            open(
                std::slice::from_ref(&triple),
                "tenant-1",
                "requester-1",
                150,
                MAX_OPEN
            )
            .unwrap()
            .is_empty()
        );
        let mut live = Scripted::live();
        assert_eq!(
            open_live(
                &mut live,
                std::slice::from_ref(&pooled),
                "tenant-1",
                "requester-1",
                150,
                MAX_OPEN
            )
            .await
            .unwrap(),
            vec![pooled.clone()]
        );
        let mut revoked = Scripted::default();
        assert!(
            open_live(
                &mut revoked,
                std::slice::from_ref(&pooled),
                "tenant-1",
                "requester-1",
                150,
                MAX_OPEN
            )
            .await
            .unwrap()
            .is_empty()
        );
        let mut port = Scripted::live();
        let applied = decide(
            &mut port,
            &direct,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "requester-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(applied.decided_by(), Some("requester-1"));
        assert_eq!(
            decide(
                &mut port,
                &applied,
                DecideArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    decider: "requester-1",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150
                }
            )
            .await
            .unwrap(),
            applied
        );
        let pooled_applied = decide(
            &mut port,
            &pooled,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "requester-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(pooled_applied.decided_by(), Some("requester-1"));
        assert_eq!(port.calls, 3);
        let calls = port.calls;
        for (state, decider) in [
            (&start_direct, "requester-1"),
            (&triple, "requester-1"),
            (&assignee_pool, "assignee-1"),
        ] {
            assert_eq!(
                code(
                    decide(
                        &mut port,
                        state,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider,
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        }
                    )
                    .await
                ),
                "GRAPH_APPROVAL_SELF_DECISION",
                "{decider}"
            );
        }
        let start_pooled = pending(
            "approver-1",
            &["requester-1"],
            "requester-1",
            None,
            "start",
            100,
            200,
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &start_pooled,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "requester-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        assert_eq!(port.calls, calls);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &requester_only,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "requester-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(port.calls, calls + 1);
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &direct,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "requester-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(revoked.calls, 1);
        let mut forged = Scripted {
            live: true,
            calls: 0,
            forged: Some(TaskDecisionAuthority {
                can_decide: true,
                blocked_reason: Some("forged".into()),
            }),
        };
        assert_eq!(
            code(
                decide(
                    &mut forged,
                    &pooled,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "requester-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[tokio::test]
    async fn decide_rejects_expired_scope_and_reason_before_recording() {
        let mut port = Scripted::live();
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 200
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_EXPIRED"
        );
        let foreign = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let calls = port.calls;
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &foreign,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(port.calls, calls);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Reject,
                        note: "   ",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "REASON_REQUIRED"
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 9,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "has space",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_INBOX_INVALID"
        );
    }

    #[tokio::test]
    async fn decide_replays_same_key_and_terminates_new_key() {
        let mut port = Scripted::live();
        let applied = decide(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        let replayed = decide(
            &mut port,
            &applied,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, applied);
        assert_eq!(port.calls, 2);
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(revoked.calls, 1);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 9_999
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_EXPIRED"
        );
        assert_eq!(port.calls, 2);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Reject,
                        note: "changed",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k2",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_TERMINATED"
        );
    }

    #[tokio::test]
    async fn replay_binds_scope_actor_and_key_and_requires_live_call() {
        let mut live = Scripted::live();
        let applied = decide(
            &mut live,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        let mut failing = Failing;
        assert_eq!(
            code(
                decide(
                    &mut failing,
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "TEST_PORT_UNAVAILABLE"
        );
        let foreign = ApprovalScope::new("tenant-2", "run-1", "a", 0).unwrap();
        assert_eq!(
            code(
                decide(
                    &mut live,
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &foreign,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(live.calls, 1);
        assert_eq!(
            code(
                decide(
                    &mut live,
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
    }

    #[tokio::test]
    async fn resume_completes_checkpoint_only_after_approval() {
        assert_eq!(
            code(resume(
                &suspended(),
                &running(),
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
        let mut port = Scripted::live();
        let decided = decide_and_resume(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &running(),
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(decided.approval.status(), ApprovalStatus::Approved);
        assert_eq!(decided.checkpoint.revision(), 2);
        assert_eq!(decided.checkpoint.current_node(), Some("e"));
        assert!(decided.checkpoint.is_completed("a"));
        assert_eq!(decided.checkpoint.step_output("a"), Some("approved"));
        let replayed = resume(
            &decided.approval,
            &decided.checkpoint,
            1,
            &cp_scope(),
            1,
            "step-k",
            Some("e"),
        )
        .unwrap();
        assert_eq!(replayed, decided.checkpoint);
    }

    #[tokio::test]
    async fn decide_and_resume_leaves_checkpoint_untouched_on_reject() {
        let mut port = Scripted::live();
        let checkpoint = running();
        let decided = decide_and_resume(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Reject,
                note: "no",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &checkpoint,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(decided.approval.status(), ApprovalStatus::Rejected);
        assert_eq!(decided.checkpoint, checkpoint);
        assert_eq!(decided.checkpoint.current_node(), Some("a"));
        assert!(!decided.checkpoint.is_completed("a"));
        assert_eq!(
            code(resume(
                &decided.approval,
                &checkpoint,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
    }

    #[tokio::test]
    async fn decide_and_resume_completes_completion_requester_and_hands_off_on_foreign_pin() {
        let mut port = Scripted::live();
        let completion = pending(
            "requester-1",
            &["pool-1"],
            "requester-1",
            None,
            "completion",
            100,
            200,
        );
        let completed = decide_and_resume(
            &mut port,
            &completion,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "requester-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &running(),
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(completed.approval.status(), ApprovalStatus::Approved);
        assert_eq!(completed.approval.decided_by(), Some("requester-1"));
        assert_eq!(completed.resume_error, None);
        assert_eq!(completed.checkpoint.current_node(), Some("e"));
        assert!(completed.checkpoint.is_completed("a"));
        assert_eq!(port.calls, 1);
        let other_pin = GraphPin::from_document("graph-1", 8, &document()).unwrap();
        let foreign = CheckpointState::new(cp_scope(), other_pin, "a")
            .unwrap()
            .acquire_lease(0, &cp_scope())
            .unwrap();
        let handed_off = decide_and_resume(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &foreign,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(handed_off.approval.status(), ApprovalStatus::Approved);
        assert_eq!(handed_off.approval.decided_by(), Some("approver-1"));
        assert_eq!(handed_off.approval.decision_key(), Some("k1"));
        assert_eq!(handed_off.checkpoint, foreign);
        assert_eq!(
            handed_off.resume_error.map(|error| error.code),
            Some("GRAPH_APPROVAL_PIN_MISMATCH")
        );
    }

    #[tokio::test]
    async fn decide_and_resume_completes_handoff_replays_duplicate_and_rejects_expired_pending() {
        let mut port = Scripted::live();
        let other_pin = GraphPin::from_document("graph-1", 8, &document()).unwrap();
        let foreign = CheckpointState::new(cp_scope(), other_pin, "a")
            .unwrap()
            .acquire_lease(0, &cp_scope())
            .unwrap();
        let handed_off = decide_and_resume(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &foreign,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            handed_off.resume_error.map(|error| error.code),
            Some("GRAPH_APPROVAL_PIN_MISMATCH")
        );
        let completed = decide_and_resume(
            &mut port,
            &handed_off.approval,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &running(),
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(completed.resume_error, None);
        assert_eq!(completed.approval, handed_off.approval);
        assert_eq!(completed.checkpoint.revision(), 2);
        assert_eq!(completed.checkpoint.current_node(), Some("e"));
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide_and_resume(
                    &mut revoked,
                    &completed.approval,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &completed.checkpoint,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                decide_and_resume(
                    &mut port,
                    &completed.approval,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 9_999
                    },
                    ResumeArgs {
                        checkpoint: &completed.checkpoint,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_EXPIRED"
        );
        assert_eq!(
            code(
                decide_and_resume(
                    &mut port,
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k2",
                        now: 200
                    },
                    ResumeArgs {
                        checkpoint: &running(),
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_EXPIRED"
        );
    }

    #[tokio::test]
    async fn decide_and_resume_redelivery_after_release_and_transfer_replays_without_second_step() {
        let mut port = Scripted::live();
        let approval_scope = scope();
        let decide_args = |approval_now| DecideArgs {
            expected_revision: 0,
            scope: &approval_scope,
            decider: "approver-1",
            action: ApprovalDecision::Approve,
            note: "",
            key: "k1",
            now: approval_now,
        };
        let first = decide_and_resume(
            &mut port,
            &suspended(),
            decide_args(150),
            ResumeArgs {
                checkpoint: &running(),
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(first.resume_error, None);
        assert_eq!(first.checkpoint.revision(), 2);
        assert_eq!(first.checkpoint.steps().len(), 1);
        let released = first
            .checkpoint
            .release_lease(2, &cp_scope(), 1)
            .unwrap();
        assert_eq!(released.revision(), 3);
        assert_eq!(released.lease_generation(), 1);
        assert!(released.is_completed("a"));
        assert_eq!(released.current_node(), Some("e"));
        let replayed_released = decide_and_resume(
            &mut port,
            &first.approval,
            decide_args(150),
            ResumeArgs {
                checkpoint: &released,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed_released.resume_error, None);
        assert_eq!(replayed_released.checkpoint, released);
        assert_eq!(replayed_released.checkpoint.steps().len(), 1);
        let transferred = released.acquire_lease(3, &cp_scope()).unwrap();
        assert_eq!(transferred.revision(), 4);
        assert_eq!(transferred.lease_generation(), 2);
        let stale = decide_and_resume(
            &mut port,
            &first.approval,
            decide_args(150),
            ResumeArgs {
                checkpoint: &transferred,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(stale.approval, first.approval);
        assert_eq!(
            stale.resume_error.map(|error| error.code),
            Some("GRAPH_CHECKPOINT_LEASE_FENCED")
        );
        assert_eq!(stale.checkpoint, transferred);
        assert_eq!(stale.checkpoint.steps().len(), 1);
        let replayed = decide_and_resume(
            &mut port,
            &first.approval,
            decide_args(150),
            ResumeArgs {
                checkpoint: &transferred,
                checkpoint_revision: 4,
                checkpoint_scope: &cp_scope(),
                lease_generation: 2,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed.resume_error, None);
        assert_eq!(replayed.checkpoint, transferred);
        assert_eq!(replayed.checkpoint.revision(), 4);
        assert_eq!(replayed.checkpoint.steps().len(), 1);
        assert_eq!(replayed.checkpoint.step_output("a"), Some("approved"));
    }

    #[tokio::test]
    async fn decide_rejects_delegated_approver_after_permission_expires_without_effects() {
        let state = suspended();
        assert!(
            open(
                std::slice::from_ref(&state),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN
            )
            .unwrap()
            .is_empty()
        );
        let mut live = Scripted::live();
        assert_eq!(
            open_live(
                &mut live,
                std::slice::from_ref(&state),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN,
            )
            .await
            .unwrap(),
            vec![state.clone()]
        );
        let mut revoked_view = Scripted::default();
        assert!(
            open_live(
                &mut revoked_view,
                std::slice::from_ref(&state),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN,
            )
            .await
            .unwrap()
            .is_empty()
        );
        let mut expired = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut expired,
                    &state,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                decide(
                    &mut expired,
                    &state,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Reject,
                        note: "no",
                        key: "k2",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(state.status(), ApprovalStatus::Pending);
        assert_eq!(state.revision(), 0);
        assert_eq!(state.decided_by(), None);
        assert_eq!(state.decision_key(), None);
        let checkpoint = running();
        assert_eq!(
            code(
                decide_and_resume(
                    &mut expired,
                    &state,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &checkpoint,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(checkpoint, running());
        assert!(
            open(
                std::slice::from_ref(&state),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN
            )
            .unwrap()
            .is_empty()
        );
        assert!(
            open_live(
                &mut revoked_view,
                std::slice::from_ref(&state),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN,
            )
            .await
            .unwrap()
            .is_empty()
        );
        assert_eq!(
            open_live(
                &mut live,
                std::slice::from_ref(&state),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN,
            )
            .await
            .unwrap(),
            vec![state]
        );
    }

    #[tokio::test]
    async fn open_live_hides_revoked_delegate_from_count_filter_and_sorting() {
        struct TargetRevoked {
            target: ApprovalScope,
        }

        impl AuthorityPort for TargetRevoked {
            fn current<'a>(
                &'a mut self,
                state: &'a ApprovalState,
                decider: &'a str,
            ) -> InboxFuture<'a, TaskDecisionAuthority> {
                Box::pin(async move { Ok(resolve(state, decider, state.scope() != &self.target)) })
            }
        }

        let target = suspended();
        let legit_cp = CheckpointState::new(
            CheckpointScope::new("tenant-1", "run-2").unwrap(),
            pin(),
            "a",
        )
        .unwrap();
        let legit = suspend(EnterArgs {
            scope: ApprovalScope::new("tenant-1", "run-2", "a", 0).unwrap(),
            checkpoint: &legit_cp,
            approver_user_id: "pool-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 300,
        })
        .unwrap();
        let states = vec![target.clone(), legit.clone()];
        let mut live = Scripted::live();
        assert_eq!(
            open_live(&mut live, &states, "tenant-1", "pool-1", 150, MAX_OPEN)
                .await
                .unwrap(),
            vec![target.clone(), legit.clone()]
        );
        let mut live = Scripted::live();
        assert_eq!(
            open_live(&mut live, &states, "tenant-1", "pool-1", 150, 1)
                .await
                .unwrap(),
            vec![target.clone()]
        );
        let mut revoked = TargetRevoked {
            target: target.scope().clone(),
        };
        let visible = open_live(&mut revoked, &states, "tenant-1", "pool-1", 150, MAX_OPEN)
            .await
            .unwrap();
        assert_eq!(visible, vec![legit.clone()]);
        let mut revoked = TargetRevoked {
            target: target.scope().clone(),
        };
        assert_eq!(
            open_live(&mut revoked, &states, "tenant-1", "pool-1", 150, 1)
                .await
                .unwrap(),
            vec![legit.clone()]
        );
        let mut revoked = TargetRevoked {
            target: target.scope().clone(),
        };
        assert_eq!(
            visible,
            open_live(
                &mut revoked,
                std::slice::from_ref(&legit),
                "tenant-1",
                "pool-1",
                150,
                MAX_OPEN,
            )
            .await
            .unwrap()
        );
        assert_eq!(
            open(&states, "tenant-1", "pool-1", 150, MAX_OPEN).unwrap(),
            vec![legit.clone()]
        );
        let mut forged = Scripted {
            live: true,
            calls: 0,
            forged: Some(TaskDecisionAuthority {
                can_decide: true,
                blocked_reason: Some("forged".into()),
            }),
        };
        assert!(
            open_live(&mut forged, &states, "tenant-1", "pool-1", 150, MAX_OPEN)
                .await
                .unwrap()
                .is_empty()
        );
        let mut live = Scripted::live();
        assert_eq!(
            code(open_live(&mut live, &states, "tenant-1", "pool-1", 150, 0).await),
            "GRAPH_INBOX_INVALID"
        );
    }

    #[tokio::test]
    async fn delegated_replay_revalidates_authority_expiry_and_self() {
        let mut live = Scripted::live();
        let applied = decide(
            &mut live,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "pool-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(applied.decided_by(), Some("pool-1"));
        let mut live = Scripted::live();
        assert_eq!(
            decide(
                &mut live,
                &applied,
                DecideArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    decider: "pool-1",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150
                }
            )
            .await
            .unwrap(),
            applied
        );
        assert_eq!(live.calls, 1);
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(revoked.calls, 1);
        let mut forged = Scripted {
            live: true,
            calls: 0,
            forged: Some(TaskDecisionAuthority {
                can_decide: true,
                blocked_reason: Some("forged".into()),
            }),
        };
        assert_eq!(
            code(
                decide(
                    &mut forged,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut failing = Failing;
        assert_eq!(
            code(
                decide(
                    &mut failing,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "TEST_PORT_UNAVAILABLE"
        );
        let mut live = Scripted::live();
        for now in [200, 9_999] {
            assert_eq!(
                code(
                    decide(
                        &mut live,
                        &applied,
                        DecideArgs {
                            expected_revision: 1,
                            scope: &scope(),
                            decider: "pool-1",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now
                        }
                    )
                    .await
                ),
                "GRAPH_APPROVAL_EXPIRED",
                "{now}"
            );
        }
        assert_eq!(live.calls, 0);
        let mut live = Scripted::live();
        for decider in ["requester-1", "assignee-1"] {
            assert_eq!(
                code(
                    decide(
                        &mut live,
                        &applied,
                        DecideArgs {
                            expected_revision: 1,
                            scope: &scope(),
                            decider,
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        }
                    )
                    .await
                ),
                "GRAPH_APPROVAL_SELF_DECISION",
                "{decider}"
            );
        }
        assert_eq!(live.calls, 0);
        let checkpoint = running();
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide_and_resume(
                    &mut revoked,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "pool-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &checkpoint,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(checkpoint, running());
    }

    #[tokio::test]
    async fn named_replay_revalidates_authority_expiry_and_self() {
        let mut live = Scripted::live();
        let applied = decide(
            &mut live,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(applied.decided_by(), Some("approver-1"));
        let mut live = Scripted::live();
        assert_eq!(
            decide(
                &mut live,
                &applied,
                DecideArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    decider: "approver-1",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150
                }
            )
            .await
            .unwrap(),
            applied
        );
        assert_eq!(live.calls, 1);
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(revoked.calls, 1);
        let mut forged = Scripted {
            live: true,
            calls: 0,
            forged: Some(TaskDecisionAuthority {
                can_decide: true,
                blocked_reason: Some("forged".into()),
            }),
        };
        assert_eq!(
            code(
                decide(
                    &mut forged,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut failing = Failing;
        assert_eq!(
            code(
                decide(
                    &mut failing,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "TEST_PORT_UNAVAILABLE"
        );
        let mut live = Scripted::live();
        for now in [200, 9_999] {
            assert_eq!(
                code(
                    decide(
                        &mut live,
                        &applied,
                        DecideArgs {
                            expected_revision: 1,
                            scope: &scope(),
                            decider: "approver-1",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now
                        }
                    )
                    .await
                ),
                "GRAPH_APPROVAL_EXPIRED",
                "{now}"
            );
        }
        assert_eq!(live.calls, 0);
        let mut live = Scripted::live();
        for decider in ["requester-1", "assignee-1"] {
            assert_eq!(
                code(
                    decide(
                        &mut live,
                        &applied,
                        DecideArgs {
                            expected_revision: 1,
                            scope: &scope(),
                            decider,
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        }
                    )
                    .await
                ),
                "GRAPH_APPROVAL_SELF_DECISION",
                "{decider}"
            );
        }
        assert_eq!(live.calls, 0);
        let checkpoint = running();
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide_and_resume(
                    &mut revoked,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &checkpoint,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(checkpoint, running());
        let mut live = Scripted::live();
        let resumed = decide_and_resume(
            &mut live,
            &applied,
            DecideArgs {
                expected_revision: 1,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &checkpoint,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(resumed.approval, applied);
        assert_eq!(resumed.resume_error, None);
        assert_eq!(resumed.checkpoint.revision(), 2);
        assert_eq!(live.calls, 1);
    }

    #[tokio::test]
    async fn foreign_replay_is_denied_by_owner_decide_without_decided_state() {
        let mut live = Scripted::live();
        let applied = decide(
            &mut live,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "pool-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(applied.decided_by(), Some("pool-1"));
        let mut revoked = Scripted::default();
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut live = Scripted::live();
        assert_eq!(
            code(
                decide(
                    &mut live,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "stranger-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut live = Scripted::live();
        assert_eq!(
            code(
                decide(
                    &mut live,
                    &applied,
                    DecideArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
    }

    #[tokio::test]
    async fn lost_reply_replay_preserves_manager_identity_and_rejects_cross_company() {
        let mut port = Scripted::live();
        let applied = decide_and_resume(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &running(),
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(applied.approval.decided_by(), Some("approver-1"));
        assert_eq!(applied.resume_error, None);
        let replayed = decide_and_resume(
            &mut port,
            &applied.approval,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
            ResumeArgs {
                checkpoint: &applied.checkpoint,
                checkpoint_revision: 1,
                checkpoint_scope: &cp_scope(),
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed.approval, applied.approval);
        assert_eq!(replayed.approval.decided_by(), Some("approver-1"));
        assert_eq!(replayed.resume_error, None);
        assert_eq!(replayed.checkpoint, applied.checkpoint);
        assert_eq!(port.calls, 2);
        let foreign_scope = CheckpointScope::new("tenant-2", "run-1").unwrap();
        let foreign = CheckpointState::new(foreign_scope.clone(), pin(), "a")
            .unwrap()
            .acquire_lease(0, &foreign_scope)
            .unwrap();
        assert_eq!(
            code(
                decide_and_resume(
                    &mut port,
                    &applied.approval,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &foreign,
                        checkpoint_revision: 1,
                        checkpoint_scope: &foreign_scope,
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(
                decide_and_resume(
                    &mut port,
                    &applied.approval,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &applied.checkpoint,
                        checkpoint_revision: 1,
                        checkpoint_scope: &foreign_scope,
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(port.calls, 2);
    }

    #[tokio::test]
    async fn decide_replay_and_resume_require_current_company_scope() {
        struct Scoped {
            company: &'static str,
        }

        impl AuthorityPort for Scoped {
            fn current<'a>(
                &'a mut self,
                state: &'a ApprovalState,
                decider: &'a str,
            ) -> InboxFuture<'a, TaskDecisionAuthority> {
                Box::pin(async move {
                    Ok(resolve(
                        state,
                        decider,
                        state.scope().tenant_id() == self.company,
                    ))
                })
            }
        }

        let mut scoped = Scoped {
            company: "tenant-1",
        };
        let applied = decide(
            &mut scoped,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(
            decide(
                &mut scoped,
                &applied,
                DecideArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    decider: "approver-1",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150
                }
            )
            .await
            .unwrap(),
            applied
        );
        let foreign_cp_scope = CheckpointScope::new("tenant-2", "run-1").unwrap();
        let foreign_scope = ApprovalScope::new("tenant-2", "run-1", "a", 0).unwrap();
        let foreign_cp = CheckpointState::new(foreign_cp_scope.clone(), pin(), "a").unwrap();
        let foreign_pending = suspend(EnterArgs {
            scope: foreign_scope.clone(),
            checkpoint: &foreign_cp,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        assert_eq!(
            code(
                decide(
                    &mut scoped,
                    &foreign_pending,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &foreign_scope,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut live = Scripted::live();
        let foreign_applied = decide(
            &mut live,
            &foreign_pending,
            DecideArgs {
                expected_revision: 0,
                scope: &foreign_scope,
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            code(
                decide(
                    &mut scoped,
                    &foreign_applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &foreign_scope,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let foreign_running = foreign_cp.acquire_lease(0, &foreign_cp_scope).unwrap();
        assert_eq!(
            code(
                decide_and_resume(
                    &mut scoped,
                    &foreign_applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &foreign_scope,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &foreign_running,
                        checkpoint_revision: 1,
                        checkpoint_scope: &foreign_cp_scope,
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(foreign_running.revision(), 1);
        assert!(!foreign_running.is_completed("a"));
    }

    #[test]
    fn open_lists_each_unresolved_scope_once_with_foreign_redacted() {
        let direct = suspended();
        let late = pending(
            "approver-1",
            &[],
            "requester-1",
            None,
            "start",
            100,
            300,
        );
        let foreign_cp = CheckpointState::new(
            CheckpointScope::new("tenant-2", "run-1").unwrap(),
            pin(),
            "a",
        )
        .unwrap();
        let foreign = suspend(EnterArgs {
            scope: ApprovalScope::new("tenant-2", "run-1", "a", 0).unwrap(),
            checkpoint: &foreign_cp,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let middle_cp = CheckpointState::new(
            CheckpointScope::new("tenant-1", "run-2").unwrap(),
            pin(),
            "a",
        )
        .unwrap();
        let middle = suspend(EnterArgs {
            scope: ApprovalScope::new("tenant-1", "run-2", "a", 0).unwrap(),
            checkpoint: &middle_cp,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 250,
        })
        .unwrap();
        let states = vec![
            foreign.clone(),
            late,
            middle.clone(),
            direct.clone(),
            direct.clone(),
            foreign,
        ];
        assert_eq!(
            open(&states, "tenant-1", "approver-1", 150, MAX_OPEN).unwrap(),
            vec![direct.clone(), middle.clone()]
        );
        assert_eq!(
            open(&states, "tenant-1", "approver-1", 150, 1).unwrap(),
            vec![direct]
        );
    }

    #[tokio::test]
    async fn open_live_lists_each_unresolved_scope_once() {
        let direct = suspended();
        let states = vec![direct.clone(), direct.clone()];
        let mut live = Scripted::live();
        assert_eq!(
            open_live(&mut live, &states, "tenant-1", "approver-1", 150, MAX_OPEN)
                .await
                .unwrap(),
            vec![direct]
        );
    }
}
