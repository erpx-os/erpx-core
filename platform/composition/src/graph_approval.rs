use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::assignment_applies;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_approval::{
    ApprovalDecision, ApprovalScope, ApprovalState, ApprovalStatus,
};
use erpx_workflow_server::public::graph_inbox::{
    decide, resolve, resume, AuthorityPort, Decided, InboxFuture,
};
use erpx_workflow_server::public::graph_run::{CheckpointScope, CheckpointState};
use erpx_workflow_server::public::task_decision::TaskDecisionAuthority;

fn not_current() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_APPROVAL_NOT_CURRENT_APPROVER",
        "Only the named approver of the current approval can decide.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeciderFacts {
    pub user_ids: Vec<String>,
    pub company_id: String,
    pub assignment_user_id: String,
    pub assignment_company_id: String,
    pub assignment_role: String,
    pub assignment_applies: bool,
    pub revoked: bool,
}

impl DeciderFacts {
    pub fn from_context(current: &AuthorizedWorkContext) -> Self {
        let selection = current.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        let mut user_ids: Vec<String> = current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect();
        let principal = current.user_id().as_str();
        if !user_ids.iter().any(|id| id == principal) {
            user_ids.push(principal.to_owned());
        }
        Self {
            user_ids,
            company_id: workspace.company_id.as_str().to_owned(),
            assignment_user_id: assignment.user_id.as_str().to_owned(),
            assignment_company_id: assignment.company_id.as_str().to_owned(),
            assignment_role: assignment.role.clone(),
            assignment_applies: assignment_applies(assignment, workspace),
            revoked: assignment.revoked,
        }
    }

    fn assigned(&self, decider: &str) -> bool {
        !self.revoked
            && !self.assignment_role.trim().is_empty()
            && self.assignment_applies
            && self.assignment_company_id == self.company_id
            && decider == self.assignment_user_id
            && self
                .user_ids
                .iter()
                .any(|id| id == &self.assignment_user_id)
    }

    fn addressed(&self, state: &ApprovalState, decider: &str) -> bool {
        (state.approver_user_id() == decider
            || state.approver_pool().iter().any(|id| id == decider))
            && !self
                .user_ids
                .iter()
                .any(|id| id == state.requester_user_id())
            && !state
                .assignee_user_id()
                .is_some_and(|id| self.user_ids.iter().any(|uid| uid == id))
            && state.scope().tenant_id() == self.company_id
            && self.assigned(decider)
    }

    fn live(&self, state: &ApprovalState, decider: &str) -> bool {
        state.status() == ApprovalStatus::Pending && self.addressed(state, decider)
    }

    fn recorded(&self, state: &ApprovalState, decider: &str) -> bool {
        matches!(
            state.status(),
            ApprovalStatus::Approved | ApprovalStatus::Rejected
        ) && state.decided_by() == Some(decider)
            && self.addressed(state, decider)
    }
}

pub struct TrustedAuthority {
    facts: DeciderFacts,
}

impl TrustedAuthority {
    pub fn new(facts: DeciderFacts) -> Self {
        Self { facts }
    }

    pub fn from_context(current: &AuthorizedWorkContext) -> Self {
        Self::new(DeciderFacts::from_context(current))
    }

    pub async fn decide_and_resume(
        &mut self,
        state: &ApprovalState,
        expected_revision: u64,
        scope: &ApprovalScope,
        decider: &str,
        action: ApprovalDecision,
        note: &str,
        key: &str,
        now: i64,
        checkpoint: &CheckpointState,
        checkpoint_revision: u64,
        checkpoint_scope: &CheckpointScope,
        lease_generation: u64,
        step_key: &str,
        next_node: Option<&str>,
    ) -> Result<Decided, BusinessError> {
        if state.decision_key() == Some(key) && !self.facts.recorded(state, decider) {
            return Err(not_current());
        }
        let approval = decide(
            self,
            state,
            expected_revision,
            scope,
            decider,
            action,
            note,
            key,
            now,
        )
        .await?;
        if approval.status() != ApprovalStatus::Approved {
            return Ok(Decided {
                approval,
                checkpoint: checkpoint.clone(),
                resume_error: None,
            });
        }
        if approval.scope() != scope || !self.facts.recorded(&approval, decider) {
            return Err(not_current());
        }
        let (checkpoint, resume_error) = match resume(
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
        };
        Ok(Decided {
            approval,
            checkpoint,
            resume_error,
        })
    }
}

impl AuthorityPort for TrustedAuthority {
    fn current<'a>(
        &'a mut self,
        state: &'a ApprovalState,
        decider: &'a str,
    ) -> InboxFuture<'a, TaskDecisionAuthority> {
        Box::pin(async move {
            Ok(resolve(
                state,
                decider,
                self.facts.live(state, decider) || self.facts.recorded(state, decider),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_workflow_server::public::graph::{GraphDocument, GraphNode, NodeKind};
    use erpx_workflow_server::public::graph_approval::{
        ApprovalDecision, ApprovalScope, ApprovalStatus,
    };
    use erpx_workflow_server::public::graph_inbox::{decide, suspend};
    use erpx_workflow_server::public::graph_run::{CheckpointScope, CheckpointState, GraphPin};

    fn document() -> GraphDocument {
        use erpx_workflow_server::public::graph::{EdgeKind, GraphEdge};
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

    fn scope() -> ApprovalScope {
        ApprovalScope::new("tenant-1", "run-1", "a", 0).unwrap()
    }

    fn cp_scope() -> CheckpointScope {
        CheckpointScope::new("tenant-1", "run-1").unwrap()
    }

    fn waiting() -> CheckpointState {
        let pin = GraphPin::from_document("graph-1", 7, &document()).unwrap();
        CheckpointState::new(cp_scope(), pin, "a").unwrap()
    }

    fn pending(
        approver: &str,
        pool: &[&str],
        requester: &str,
        assignee: Option<&str>,
        phase: &str,
    ) -> ApprovalState {
        suspend(
            scope(),
            &waiting(),
            approver,
            pool,
            requester,
            assignee,
            phase,
            100,
            200,
        )
        .unwrap()
    }

    fn suspended() -> ApprovalState {
        pending(
            "approver-1",
            &["pool-2", "pool-1"],
            "requester-1",
            Some("assignee-1"),
            "start",
        )
    }

    fn facts(
        user_ids: &[&str],
        company_id: &str,
        assignment_user_id: &str,
        revoked: bool,
    ) -> DeciderFacts {
        DeciderFacts {
            user_ids: user_ids.iter().map(|id| (*id).to_owned()).collect(),
            company_id: company_id.to_owned(),
            assignment_user_id: assignment_user_id.to_owned(),
            assignment_company_id: company_id.to_owned(),
            assignment_role: "member".to_owned(),
            assignment_applies: true,
            revoked,
        }
    }

    fn trusted(user_id: &str) -> TrustedAuthority {
        TrustedAuthority::new(facts(&[user_id], "tenant-1", user_id, false))
    }

    fn code<T: std::fmt::Debug>(
        result: Result<T, erpx_platform_shared_server::public::BusinessError>,
    ) -> &'static str {
        result.unwrap_err().code
    }

    #[tokio::test]
    async fn trusted_named_approver_decides() {
        let mut port = trusted("approver-1");
        let authority = port.current(&suspended(), "approver-1").await.unwrap();
        assert!(authority.can_decide);
        assert_eq!(authority.blocked_reason, None);
        let state = decide(
            &mut port,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(state.status(), ApprovalStatus::Approved);
        assert_eq!(state.decided_by(), Some("approver-1"));
    }

    #[tokio::test]
    async fn forged_decider_rejected_without_iam_binding() {
        let mut port = trusted("attacker-1");
        let authority = port.current(&suspended(), "approver-1").await.unwrap();
        assert!(!authority.can_decide);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[tokio::test]
    async fn cross_tenant_and_revoked_assignment_rejected() {
        let mut foreign =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-2", "approver-1", false));
        assert_eq!(
            code(
                decide(
                    &mut foreign,
                    &suspended(),
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut revoked =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &suspended(),
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut mismatched = TrustedAuthority::new(DeciderFacts {
            user_ids: vec!["approver-1".to_owned()],
            company_id: "tenant-1".to_owned(),
            assignment_user_id: "approver-1".to_owned(),
            assignment_company_id: "tenant-2".to_owned(),
            assignment_role: "member".to_owned(),
            assignment_applies: true,
            revoked: false,
        });
        assert!(
            !mismatched
                .current(&suspended(), "approver-1")
                .await
                .unwrap()
                .can_decide
        );
    }

    #[tokio::test]
    async fn pool_member_decides_and_stranger_still_denied_by_owner_guard() {
        let mut pooled = trusted("pool-2");
        let state = decide(
            &mut pooled,
            &suspended(),
            0,
            &scope(),
            "pool-2",
            ApprovalDecision::Reject,
            "needs fixes",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(state.status(), ApprovalStatus::Rejected);
        assert_eq!(state.decided_by(), Some("pool-2"));
        let mut stranger = trusted("stranger-1");
        assert_eq!(
            code(
                decide(
                    &mut stranger,
                    &suspended(),
                    0,
                    &scope(),
                    "stranger-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[tokio::test]
    async fn forged_approving_actor_alias_override_denied() {
        let state_in = pending("approver-alt", &[], "requester-1", None, "start");
        let mut port = TrustedAuthority::new(facts(
            &["approver-1", "approver-alt"],
            "tenant-1",
            "approver-1",
            false,
        ));
        assert!(
            !port
                .current(&state_in, "approver-alt")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &state_in,
                    0,
                    &scope(),
                    "approver-alt",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(state_in.status(), ApprovalStatus::Pending);
        assert_eq!(state_in.decided_by(), None);
    }

    #[tokio::test]
    async fn replay_with_revoked_facts_returns_recorded_decision() {
        let mut port = trusted("approver-1");
        let applied = decide(
            &mut port,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        let mut revoked =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &applied,
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(applied.decided_by(), Some("approver-1"));
        assert_eq!(applied.decision_key(), Some("k1"));
    }

    #[tokio::test]
    async fn recorded_decision_reports_replay_authority_and_expired_none() {
        let mut port = trusted("approver-1");
        let applied = decide(
            &mut port,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert!(
            port.current(&applied, "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &applied,
                    1,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k2",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_TERMINATED"
        );
        let replayed = decide(
            &mut port,
            &applied,
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(replayed, applied);
        let expired = suspended().resume_at(200).unwrap();
        assert_eq!(expired.status(), ApprovalStatus::Expired);
        assert!(
            !port
                .current(&expired, "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &expired,
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k3",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_EXPIRED"
        );
    }

    #[tokio::test]
    async fn stale_replay_against_wrong_active_step_rejected() {
        let mut port = trusted("approver-1");
        let applied = decide(
            &mut port,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        let wrong_step = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let active = suspend(
            wrong_step.clone(),
            &waiting(),
            "approver-2",
            &[],
            "requester-1",
            Some("assignee-1"),
            "start",
            100,
            200,
        )
        .unwrap();
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &active,
                    0,
                    &wrong_step,
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &applied,
                    0,
                    &wrong_step,
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        let mut active_port = trusted("approver-2");
        assert_eq!(
            code(
                decide(
                    &mut active_port,
                    &applied,
                    0,
                    &scope(),
                    "approver-2",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
    }

    #[tokio::test]
    async fn alias_self_decision_against_active_step_rejected() {
        let requester_state = pending("requester-alt", &[], "requester-1", None, "start");
        let mut requester_port = TrustedAuthority::new(facts(
            &["requester-1", "requester-alt"],
            "tenant-1",
            "requester-1",
            false,
        ));
        assert_eq!(
            code(
                decide(
                    &mut requester_port,
                    &requester_state,
                    0,
                    &scope(),
                    "requester-alt",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let assignee_state = pending(
            "assignee-alt",
            &[],
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        let mut assignee_port = TrustedAuthority::new(facts(
            &["assignee-1", "assignee-alt"],
            "tenant-1",
            "assignee-1",
            false,
        ));
        assert_eq!(
            code(
                decide(
                    &mut assignee_port,
                    &assignee_state,
                    0,
                    &scope(),
                    "assignee-alt",
                    ApprovalDecision::Reject,
                    "self",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[tokio::test]
    async fn pending_decision_binds_exact_revision() {
        let mut port = trusted("approver-1");
        let state = suspended();
        assert_eq!(state.revision(), 0);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &state,
                    1,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        assert_eq!(state.status(), ApprovalStatus::Pending);
        assert_eq!(state.decided_by(), None);
        let applied = decide(
            &mut port,
            &state,
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(applied.revision(), 1);
    }

    #[tokio::test]
    async fn resume_recheck_rejects_revoked_pool_replay_and_applies_nothing() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut revoked_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-1", "pool-2", true));
        assert_eq!(
            code(
                revoked_pool
                    .decide_and_resume(
                        &suspended(),
                        0,
                        &scope(),
                        "pool-2",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
        let mut pooled = trusted("pool-2");
        let decided = pooled
            .decide_and_resume(
                &suspended(),
                0,
                &scope(),
                "pool-2",
                ApprovalDecision::Approve,
                "",
                "k1",
                150,
                &running,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )
            .await
            .unwrap();
        assert_eq!(decided.approval.status(), ApprovalStatus::Approved);
        assert_eq!(decided.approval.decided_by(), Some("pool-2"));
        assert_eq!(decided.resume_error, None);
        assert!(decided.checkpoint.is_completed("a"));
        assert_eq!(
            code(
                revoked_pool
                    .decide_and_resume(
                        &decided.approval,
                        0,
                        &scope(),
                        "pool-2",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn resume_recheck_rejects_foreign_step_replay() {
        let mut port = trusted("approver-1");
        let applied = decide(
            &mut port,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let wrong_step = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let active = suspend(
            wrong_step.clone(),
            &waiting(),
            "approver-2",
            &[],
            "requester-1",
            Some("assignee-1"),
            "start",
            100,
            200,
        )
        .unwrap();
        assert_eq!(
            code(
                port.decide_and_resume(
                    &active,
                    0,
                    &wrong_step,
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                    &running,
                    1,
                    &cp_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
                    0,
                    &wrong_step,
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                    &running,
                    1,
                    &cp_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn unapplicable_assignment_and_empty_role_denied() {
        let mut unscoped = facts(&["approver-1"], "tenant-1", "approver-1", false);
        unscoped.assignment_applies = false;
        let mut port = TrustedAuthority::new(unscoped);
        assert!(
            !port
                .current(&suspended(), "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &suspended(),
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut roleless = facts(&["approver-1"], "tenant-1", "approver-1", false);
        roleless.assignment_role = String::new();
        let mut port = TrustedAuthority::new(roleless);
        assert!(
            !port
                .current(&suspended(), "approver-1")
                .await
                .unwrap()
                .can_decide
        );
    }

    #[tokio::test]
    async fn repeated_pool_approval_revalidates_current_grant() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut pooled = trusted("pool-2");
        let decided = pooled
            .decide_and_resume(
                &suspended(),
                0,
                &scope(),
                "pool-2",
                ApprovalDecision::Approve,
                "",
                "k1",
                150,
                &running,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )
            .await
            .unwrap();
        assert_eq!(decided.approval.status(), ApprovalStatus::Approved);
        assert_eq!(decided.approval.decided_by(), Some("pool-2"));
        assert_eq!(decided.resume_error, None);
        assert!(decided.checkpoint.is_completed("a"));
        let mut current_pool = trusted("pool-2");
        let replayed = decide(
            &mut current_pool,
            &decided.approval,
            0,
            &scope(),
            "pool-2",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(replayed, decided.approval);
        let mut current_pool = trusted("pool-2");
        let resumed = current_pool
            .decide_and_resume(
                &decided.approval,
                0,
                &scope(),
                "pool-2",
                ApprovalDecision::Approve,
                "",
                "k1",
                150,
                &running,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )
            .await
            .unwrap();
        assert_eq!(resumed.approval, decided.approval);
        assert_eq!(resumed.resume_error, None);
        assert!(resumed.checkpoint.is_completed("a"));
        let mut revoked_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-1", "pool-2", true));
        assert_eq!(
            code(
                decide(
                    &mut revoked_pool,
                    &decided.approval,
                    0,
                    &scope(),
                    "pool-2",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                revoked_pool
                    .decide_and_resume(
                        &decided.approval,
                        0,
                        &scope(),
                        "pool-2",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut changed_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-1", "pool-9", false));
        assert_eq!(
            code(
                decide(
                    &mut changed_pool,
                    &decided.approval,
                    0,
                    &scope(),
                    "pool-2",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut foreign_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-2", "pool-2", false));
        assert_eq!(
            code(
                foreign_pool
                    .decide_and_resume(
                        &decided.approval,
                        0,
                        &scope(),
                        "pool-2",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
        let mut named = trusted("approver-1");
        let named_applied = decide(
            &mut named,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        let mut current_named = trusted("approver-1");
        let named_resumed = current_named
            .decide_and_resume(
                &named_applied,
                0,
                &scope(),
                "approver-1",
                ApprovalDecision::Approve,
                "",
                "k1",
                150,
                &running,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )
            .await
            .unwrap();
        assert_eq!(named_resumed.approval, named_applied);
        assert_eq!(named_resumed.resume_error, None);
        assert!(named_resumed.checkpoint.is_completed("a"));
        let mut revoked_named =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                revoked_named
                    .decide_and_resume(
                        &named_applied,
                        0,
                        &scope(),
                        "approver-1",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut changed_named =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-9", false));
        assert_eq!(
            code(
                changed_named
                    .decide_and_resume(
                        &named_applied,
                        0,
                        &scope(),
                        "approver-1",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn named_replay_revalidates_authority_without_effects() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut named = trusted("approver-1");
        let rejected = decide(
            &mut named,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Reject,
            "needs fixes",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        let mut current_named = trusted("approver-1");
        let replayed = decide(
            &mut current_named,
            &rejected,
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Reject,
            "needs fixes",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(replayed, rejected);
        let mut current_named = trusted("approver-1");
        let resumed = current_named
            .decide_and_resume(
                &rejected,
                0,
                &scope(),
                "approver-1",
                ApprovalDecision::Reject,
                "needs fixes",
                "k1",
                150,
                &running,
                1,
                &cp_scope(),
                1,
                "step-k",
                Some("e"),
            )
            .await
            .unwrap();
        assert_eq!(resumed.approval, rejected);
        assert_eq!(resumed.checkpoint, running);
        assert_eq!(resumed.resume_error, None);
        let mut revoked_named =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                decide(
                    &mut revoked_named,
                    &rejected,
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Reject,
                    "needs fixes",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                revoked_named
                    .decide_and_resume(
                        &rejected,
                        0,
                        &scope(),
                        "approver-1",
                        ApprovalDecision::Reject,
                        "needs fixes",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        assert_eq!(rejected.decided_by(), Some("approver-1"));
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn delegated_replay_revalidates_authority_without_effects() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut pooled = trusted("pool-2");
        let rejected = decide(
            &mut pooled,
            &suspended(),
            0,
            &scope(),
            "pool-2",
            ApprovalDecision::Reject,
            "needs fixes",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        assert_eq!(rejected.decided_by(), Some("pool-2"));
        let mut current_pool = trusted("pool-2");
        let replayed = decide(
            &mut current_pool,
            &rejected,
            0,
            &scope(),
            "pool-2",
            ApprovalDecision::Reject,
            "needs fixes",
            "k1",
            150,
        )
        .await
        .unwrap();
        assert_eq!(replayed, rejected);
        let mut revoked_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-1", "pool-2", true));
        assert_eq!(
            code(
                decide(
                    &mut revoked_pool,
                    &rejected,
                    0,
                    &scope(),
                    "pool-2",
                    ApprovalDecision::Reject,
                    "needs fixes",
                    "k1",
                    150,
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                revoked_pool
                    .decide_and_resume(
                        &rejected,
                        0,
                        &scope(),
                        "pool-2",
                        ApprovalDecision::Reject,
                        "needs fixes",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        assert_eq!(rejected.decided_by(), Some("pool-2"));
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn resume_recheck_rejects_role_scope_loss_and_fresh_revocation() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut named = trusted("approver-1");
        let applied = decide(
            &mut named,
            &suspended(),
            0,
            &scope(),
            "approver-1",
            ApprovalDecision::Approve,
            "",
            "k1",
            150,
        )
        .await
        .unwrap();
        let mut unscoped = facts(&["approver-1"], "tenant-1", "approver-1", false);
        unscoped.assignment_applies = false;
        let mut port = TrustedAuthority::new(unscoped);
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                    &running,
                    1,
                    &cp_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut roleless = facts(&["approver-1"], "tenant-1", "approver-1", false);
        roleless.assignment_role = String::new();
        let mut port = TrustedAuthority::new(roleless);
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                    &running,
                    1,
                    &cp_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut port = TrustedAuthority::new(DeciderFacts {
            user_ids: vec!["approver-1".to_owned()],
            company_id: "tenant-1".to_owned(),
            assignment_user_id: "approver-1".to_owned(),
            assignment_company_id: "tenant-2".to_owned(),
            assignment_role: "member".to_owned(),
            assignment_applies: true,
            revoked: false,
        });
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
                    0,
                    &scope(),
                    "approver-1",
                    ApprovalDecision::Approve,
                    "",
                    "k1",
                    150,
                    &running,
                    1,
                    &cp_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut revoked_named =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                revoked_named
                    .decide_and_resume(
                        &suspended(),
                        0,
                        &scope(),
                        "approver-1",
                        ApprovalDecision::Approve,
                        "",
                        "k1",
                        150,
                        &running,
                        1,
                        &cp_scope(),
                        1,
                        "step-k",
                        Some("e"),
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
    }
}
