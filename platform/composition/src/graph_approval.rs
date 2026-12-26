use crate::agent_supplementary_menu::ApprovedByScope;
use crate::pos_events::SettledSaleEvent;
use crate::vip_reward::grant_authorized_vip_reward;
use erpx_crm_server::public::vip_reward::{RewardError, RewardGrant};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::assignment_applies;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_approval::{
    ApprovalDecision, ApprovalScope, ApprovalState, ApprovalStatus, PgGraphApprovalStore,
};
use erpx_workflow_server::public::graph_run::GraphRunScope;
use erpx_workflow_server::public::graph_inbox::{
    AuthorityPort, DecideArgs, Decided, InboxFuture, ResumeArgs, decide, open_live, resolve,
    resume,
};
use erpx_workflow_server::public::task_decision::TaskDecisionAuthority;
use sqlx::PgConnection;

fn not_current() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_APPROVAL_NOT_CURRENT_APPROVER",
        "Only the named approver of the current approval can decide.",
    )
}

fn mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_SCOPE_MISMATCH",
        "Provide a decision for this tenant, run, node, and iteration.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_APPROVAL_NOT_FOUND",
        "The graph approval does not exist in this scope.",
    )
}

type Error = PgTransactionError<BusinessError>;

fn scope_coherent(scope: &GraphRunScope, approval: &ApprovalScope) -> bool {
    approval.tenant_id() == scope.company.as_str() && approval.run_id() == scope.run_key
}

async fn load_prior(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    args: &DecideArgs<'_>,
) -> Result<ApprovalState, Error> {
    if !scope_coherent(scope, args.scope) {
        return Err(mismatch().into());
    }
    PgGraphApprovalStore::new()
        .load_locked(connection, scope, args.scope.node_id(), args.scope.iteration())
        .await?
        .ok_or_else(|| Error::Business(not_found()))
}

fn ensure_resumed(decided: Decided) -> Result<Decided, Error> {
    if let Some(error) = &decided.resume_error {
        return Err(error.clone().into());
    }
    Ok(decided)
}

fn stale(error: &BusinessError) -> bool {
    matches!(
        error.code,
        "GRAPH_APPROVAL_REVISION_CONFLICT" | "GRAPH_APPROVAL_SOURCE_INVALID"
    )
}

fn ordered_keys<'a>(
    keys: &'a [(GraphRunScope, &'a str, u32)],
) -> Vec<&'a (GraphRunScope, &'a str, u32)> {
    let mut ordered: Vec<&(GraphRunScope, &str, u32)> = keys.iter().collect();
    ordered.sort_by(|a, b| {
        (
            a.0.company.as_str(),
            a.0.product.as_str(),
            a.0.workflow.as_str(),
            a.0.run_key.as_str(),
            a.1,
            a.2,
        )
            .cmp(&(
                b.0.company.as_str(),
                b.0.product.as_str(),
                b.0.workflow.as_str(),
                b.0.run_key.as_str(),
                b.1,
                b.2,
            ))
    });
    ordered.dedup();
    ordered
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DeciderFacts {
    pub(crate) user_ids: Vec<String>,
    pub(crate) company_id: String,
    pub(crate) assignment_user_id: String,
    pub(crate) assignment_company_id: String,
    pub(crate) assignment_role: String,
    pub(crate) assignment_applies: bool,
    pub(crate) revoked: bool,
    pub(crate) valid_from: i64,
    pub(crate) expires_at: i64,
}

impl DeciderFacts {
    pub(crate) fn from_context(current: &AuthorizedWorkContext) -> Self {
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
            valid_from: assignment.valid_from,
            expires_at: selection.expires_at().min(current.expires_at()),
        }
    }

    fn current(&self, now: i64) -> bool {
        self.valid_from <= now && now < self.expires_at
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
            && (state.phase() == "completion"
                || !self
                    .user_ids
                    .iter()
                    .any(|id| id == state.requester_user_id()))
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

    fn expired(&self, state: &ApprovalState, decider: &str) -> bool {
        state.status() == ApprovalStatus::Expired && self.addressed(state, decider)
    }
}

pub struct TrustedAuthority {
    facts: DeciderFacts,
    now: Option<i64>,
}

impl TrustedAuthority {
    pub(crate) fn new(facts: DeciderFacts) -> Self {
        Self { facts, now: None }
    }

    pub fn from_context(current: &AuthorizedWorkContext) -> Self {
        Self::new(DeciderFacts::from_context(current))
    }

    pub async fn decide(
        &mut self,
        state: &ApprovalState,
        args: DecideArgs<'_>,
    ) -> Result<ApprovalState, BusinessError> {
        if !self.facts.current(args.now) {
            return Err(not_current());
        }
        if state.decision_key() == Some(args.key) && !self.facts.recorded(state, args.decider) {
            return Err(not_current());
        }
        let armed = self.now.replace(args.now);
        let result = decide(self, state, args).await;
        self.now = armed;
        result
    }

    pub async fn decide_and_resume(
        &mut self,
        state: &ApprovalState,
        args: DecideArgs<'_>,
        resume_args: ResumeArgs<'_>,
    ) -> Result<Decided, BusinessError> {
        let DecideArgs {
            expected_revision,
            scope,
            decider,
            action,
            note,
            key,
            now,
        } = args;
        let ResumeArgs {
            checkpoint,
            checkpoint_revision,
            checkpoint_scope,
            lease_generation,
            step_key,
            next_node,
        } = resume_args;
        if !self.facts.current(now) {
            return Err(not_current());
        }
        if state.decision_key() == Some(key) && !self.facts.recorded(state, decider) {
            return Err(not_current());
        }
        if checkpoint_scope != checkpoint.scope()
            || checkpoint.scope().tenant_id() != scope.tenant_id()
            || checkpoint.scope().run_id() != scope.run_id()
        {
            return Err(mismatch());
        }
        let armed = self.now.replace(now);
        let decided = decide(
            self,
            state,
            DecideArgs {
                expected_revision,
                scope,
                decider,
                action,
                note,
                key,
                now,
            },
        )
        .await;
        self.now = armed;
        let approval = decided?;
        if approval.scope() != scope || !self.facts.recorded(&approval, decider) {
            return Err(not_current());
        }
        if approval.status() != ApprovalStatus::Approved {
            return Ok(Decided {
                approval,
                checkpoint: checkpoint.clone(),
                resume_error: None,
            });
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
            Err(error) => {
                let exact = resume(
                    &approval,
                    checkpoint,
                    checkpoint.revision(),
                    checkpoint_scope,
                    checkpoint.lease_generation(),
                    step_key,
                    next_node,
                )
                .is_ok_and(|resumed| resumed == *checkpoint);
                if exact {
                    (checkpoint.clone(), None)
                } else {
                    (checkpoint.clone(), Some(error))
                }
            }
        };
        Ok(Decided {
            approval,
            checkpoint,
            resume_error,
        })
    }

    pub async fn open_live(
        &mut self,
        states: &[ApprovalState],
        tenant_id: &str,
        decider: &str,
        now: i64,
        limit: usize,
    ) -> Result<Vec<ApprovalState>, BusinessError> {
        if !self.facts.current(now) {
            return Err(not_current());
        }
        let armed = self.now.replace(now);
        let result = open_live(self, states, tenant_id, decider, now, limit).await;
        self.now = armed;
        result
    }

    pub async fn open_live_persisted(
        &mut self,
        connection: &mut PgConnection,
        keys: &[(GraphRunScope, &str, u32)],
        tenant_id: &str,
        decider: &str,
        now: i64,
        limit: usize,
    ) -> Result<Vec<ApprovalState>, Error> {
        let store = PgGraphApprovalStore::new();
        let mut states = Vec::with_capacity(keys.len());
        for (scope, node_id, iteration) in ordered_keys(keys) {
            match store.load_locked(connection, scope, *node_id, *iteration).await {
                Ok(Some(state)) => states.push(state),
                Ok(None) => {}
                Err(Error::Business(error)) if stale(&error) => {}
                Err(error) => return Err(error),
            }
        }
        self.open_live(&states, tenant_id, decider, now, limit)
            .await
            .map_err(Error::from)
    }

    pub async fn decide_persisted(
        &mut self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        args: DecideArgs<'_>,
    ) -> Result<ApprovalState, Error> {
        let prior = load_prior(connection, scope, &args).await?;
        let decided = self.decide(&prior, args).await?;
        PgGraphApprovalStore::new()
            .record_decision(connection, scope, &prior, &decided)
            .await?;
        Ok(decided)
    }

    pub async fn decide_and_resume_persisted(
        &mut self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        args: DecideArgs<'_>,
        resume_args: ResumeArgs<'_>,
    ) -> Result<Decided, Error> {
        let prior = load_prior(connection, scope, &args).await?;
        let decided = ensure_resumed(
            self.decide_and_resume(&prior, args, resume_args).await?,
        )?;
        PgGraphApprovalStore::new()
            .record_decision(connection, scope, &prior, &decided.approval)
            .await?;
        Ok(decided)
    }

    pub fn approved_step_evidence(
        &self,
        state: &ApprovalState,
        tenant_id: &str,
        run_id: &str,
        approval_id: &str,
        manager_id: &str,
        now: i64,
    ) -> Result<ApprovedStepEvidence, BusinessError> {
        let scope = state.scope();
        let (Some(approval), Some(manager), Some(decided_at)) =
            (state.decision_key(), state.decided_by(), state.decided_at())
        else {
            return Err(not_current());
        };
        if !self.facts.current(now)
            || decided_at > now
            || now >= state.expires_at()
            || state.revision() == 0
            || scope.tenant_id() != tenant_id
            || scope.run_id() != run_id
            || state.status() != ApprovalStatus::Approved
            || state.decision() != Some(ApprovalDecision::Approve)
            || approval != approval_id
            || manager != manager_id
            || !self.facts.recorded(state, manager_id)
        {
            return Err(not_current());
        }
        state.resume()?;
        Ok(ApprovedStepEvidence {
            tenant_id: scope.tenant_id().to_owned(),
            run_id: scope.run_id().to_owned(),
            node_id: scope.node_id().to_owned(),
            iteration: scope.iteration(),
            approval_id: approval.to_owned(),
            manager_id: manager.to_owned(),
            decided_at,
            revision: state.revision(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovedStepEvidence {
    pub tenant_id: String,
    pub run_id: String,
    pub node_id: String,
    pub iteration: u32,
    pub approval_id: String,
    pub manager_id: String,
    pub decided_at: i64,
    pub revision: u64,
}

fn approved_vip_reward(
    evidence: &ApprovedStepEvidence,
    settled: &SettledSaleEvent,
    rule_id: &str,
    rule_revision: i64,
) -> Result<RewardGrant, RewardError> {
    let party_id = settled.party_id.clone().ok_or(RewardError::Denied)?;
    if evidence.tenant_id != settled.company_id
        || evidence.run_id.trim().is_empty()
        || evidence.approval_id.trim().is_empty()
        || evidence.manager_id.trim().is_empty()
        || party_id.trim().is_empty()
    {
        return Err(RewardError::Denied);
    }
    let reward = RewardGrant {
        company_id: evidence.tenant_id.clone(),
        branch_id: settled.branch_id.clone(),
        sale_id: settled.sale_id.clone(),
        party_id,
        rule_id: rule_id.to_owned(),
        graph_run_id: evidence.run_id.clone(),
        approval_id: evidence.approval_id.clone(),
        manager_id: evidence.manager_id.clone(),
        currency: settled.currency.clone(),
        sale_version: settled.version,
        rule_revision,
        total_minor: settled.total_minor,
    };
    reward.validate().map_err(|_| RewardError::Denied)?;
    Ok(reward)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn grant_approved_vip_reward(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    pool: DatabasePool,
    holding_slug: String,
    menu_id: String,
    workspace_id: String,
    approved: ApprovedByScope,
    rule_branch_id: Option<String>,
    rule_id: &str,
    rule_revision: i64,
    min_total_minor: i64,
    settled: SettledSaleEvent,
    approval: &ApprovalState,
    now: i64,
) -> Result<bool, RewardError> {
    let (Some(approval_id), Some(manager_id)) =
        (approval.decision_key(), approval.decided_by())
    else {
        return Err(RewardError::Denied);
    };
    if current.user_id().as_str() != manager_id {
        return Err(RewardError::Denied);
    }
    let evidence = TrustedAuthority::from_context(current)
        .approved_step_evidence(
            approval,
            &settled.company_id,
            approval.scope().run_id(),
            approval_id,
            manager_id,
            now,
        )
        .map_err(|_| RewardError::Denied)?;
    let reward = approved_vip_reward(&evidence, &settled, rule_id, rule_revision)?;
    let currency = settled.currency.clone();
    grant_authorized_vip_reward(
        connection,
        current,
        pool,
        holding_slug,
        menu_id,
        workspace_id,
        approved,
        rule_branch_id,
        rule_id,
        &currency,
        min_total_minor,
        settled,
        approval.clone(),
        &reward,
    )
    .await
}

impl AuthorityPort for TrustedAuthority {
    fn current<'a>(
        &'a mut self,
        state: &'a ApprovalState,
        decider: &'a str,
    ) -> InboxFuture<'a, TaskDecisionAuthority> {
        Box::pin(async move {
            let current = self.now.is_some_and(|now| self.facts.current(now));
            Ok(resolve(
                state,
                decider,
                current
                    && (self.facts.live(state, decider)
                        || self.facts.recorded(state, decider)
                        || self.facts.expired(state, decider)),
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
    use erpx_workflow_server::public::graph_inbox::{EnterArgs, suspend};
    use erpx_workflow_server::public::graph_run::{
        CheckpointScope, CheckpointState, GraphPin, StepArgs,
    };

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
        suspend(EnterArgs {
            scope: scope(),
            checkpoint: &waiting(),
            approver_user_id: approver,
            approver_pool: pool,
            requester_user_id: requester,
            assignee_user_id: assignee,
            phase,
            suspended_at: 100,
            expires_at: 200,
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
            valid_from: 0,
            expires_at: i64::MAX,
        }
    }

    fn trusted(user_id: &str) -> TrustedAuthority {
        let mut port = TrustedAuthority::new(facts(&[user_id], "tenant-1", user_id, false));
        port.now = Some(150);
        port
    }

    async fn decide(
        port: &mut TrustedAuthority,
        state: &ApprovalState,
        args: DecideArgs<'_>,
    ) -> Result<ApprovalState, erpx_platform_shared_server::public::BusinessError> {
        let armed = port.now.replace(args.now);
        let result =
            erpx_workflow_server::public::graph_inbox::decide(port, state, args).await;
        port.now = armed;
        result
    }

    async fn open_live(
        port: &mut TrustedAuthority,
        states: &[ApprovalState],
        tenant_id: &str,
        decider: &str,
        now: i64,
        limit: usize,
    ) -> Result<Vec<ApprovalState>, erpx_platform_shared_server::public::BusinessError> {
        let armed = port.now.replace(now);
        let result = erpx_workflow_server::public::graph_inbox::open_live(
            port, states, tenant_id, decider, now, limit,
        )
        .await;
        port.now = armed;
        result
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
        let mut revoked =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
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
        let mut mismatched = TrustedAuthority::new(DeciderFacts {
            user_ids: vec!["approver-1".to_owned()],
            company_id: "tenant-1".to_owned(),
            assignment_user_id: "approver-1".to_owned(),
            assignment_company_id: "tenant-2".to_owned(),
            assignment_role: "member".to_owned(),
            assignment_applies: true,
            revoked: false,
            valid_from: 0,
            expires_at: i64::MAX,
        });
        mismatched.now = Some(150);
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
        assert_eq!(state.status(), ApprovalStatus::Rejected);
        assert_eq!(state.decided_by(), Some("pool-2"));
        let mut stranger = trusted("stranger-1");
        assert_eq!(
            code(
                decide(
                    &mut stranger,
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
    async fn forged_approving_actor_alias_override_denied() {
        let state_in = pending("approver-alt", &[], "requester-1", None, "start");
        let mut port = TrustedAuthority::new(facts(
            &["approver-1", "approver-alt"],
            "tenant-1",
            "approver-1",
            false,
        ));
        port.now = Some(150);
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
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-alt",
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
        assert_eq!(state_in.status(), ApprovalStatus::Pending);
        assert_eq!(state_in.decided_by(), None);
    }

    #[tokio::test]
    async fn replay_with_revoked_facts_returns_recorded_decision() {
        let mut port = trusted("approver-1");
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
        let mut revoked =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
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
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(applied.decided_by(), Some("approver-1"));
        assert_eq!(applied.decision_key(), Some("k1"));
    }

    #[tokio::test]
    async fn recorded_decision_reports_replay_authority_and_expired_error() {
        let mut port = trusted("approver-1");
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
        let expired = suspended().resume_at(200).unwrap();
        assert_eq!(expired.status(), ApprovalStatus::Expired);
        assert!(
            port.current(&expired, "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &expired,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k3",
                        now: 150
                    }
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
        let wrong_step = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let active = suspend(EnterArgs {
            scope: wrong_step.clone(),
            checkpoint: &waiting(),
            approver_user_id: "approver-2",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &active,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &wrong_step,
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
                    &mut port,
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &wrong_step,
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
        let mut active_port = trusted("approver-2");
        assert_eq!(
            code(
                active_port
                    .decide(
                        &applied,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "approver-2",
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
        let mut pooled_port = trusted("pool-1");
        assert_eq!(
            code(
                pooled_port
                    .decide(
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
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut wrong_scope_port = trusted("approver-2");
        assert_eq!(
            code(
                wrong_scope_port
                    .decide(
                        &applied,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &wrong_step,
                            decider: "approver-2",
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
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "requester-alt",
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
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "assignee-alt",
                        action: ApprovalDecision::Reject,
                        note: "self",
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
    async fn pending_decision_binds_exact_revision() {
        let mut port = trusted("approver-1");
        let state = suspended();
        assert_eq!(state.revision(), 0);
        assert_eq!(
            code(
                decide(
                    &mut port,
                    &state,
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
        assert_eq!(state.status(), ApprovalStatus::Pending);
        assert_eq!(state.decided_by(), None);
        let applied = decide(
            &mut port,
            &state,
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
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "pool-2",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        },
                        ResumeArgs {
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
        let mut pooled = trusted("pool-2");
        let decided = pooled
            .decide_and_resume(
                &suspended(),
                DecideArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    decider: "pool-2",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150,
                },
                ResumeArgs {
                    checkpoint: &running,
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
        assert_eq!(decided.approval.decided_by(), Some("pool-2"));
        assert_eq!(decided.resume_error, None);
        assert!(decided.checkpoint.is_completed("a"));
        assert_eq!(
            code(
                revoked_pool
                    .decide_and_resume(
                        &decided.approval,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "pool-2",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        },
                        ResumeArgs {
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn resume_recheck_rejects_foreign_step_replay() {
        let mut port = trusted("approver-1");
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
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let wrong_step = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let active = suspend(EnterArgs {
            scope: wrong_step.clone(),
            checkpoint: &waiting(),
            approver_user_id: "approver-2",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        assert_eq!(
            code(
                port.decide_and_resume(
                    &active,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &wrong_step,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &running,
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
        assert!(!running.is_completed("a"));
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &wrong_step,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &running,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn decide_and_resume_rejects_foreign_checkpoint_before_deciding() {
        let mut port = trusted("approver-1");
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let applied = port
            .decide_and_resume(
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
                    checkpoint: &running,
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
        let replayed = port
            .decide_and_resume(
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
        assert_eq!(replayed.checkpoint, applied.checkpoint);
        assert_eq!(replayed.resume_error, None);
        let foreign_scope = CheckpointScope::new("tenant-2", "run-1").unwrap();
        let pin = GraphPin::from_document("graph-1", 7, &document()).unwrap();
        let foreign = CheckpointState::new(foreign_scope.clone(), pin, "a")
            .unwrap()
            .acquire_lease(0, &foreign_scope)
            .unwrap();
        assert_eq!(
            code(
                port.decide_and_resume(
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
                port.decide_and_resume(
                    &suspended(),
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Reject,
                        note: "no",
                        key: "k2",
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
                port.decide_and_resume(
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
        assert!(!foreign.is_completed("a"));
        assert_eq!(replayed.approval.decided_by(), Some("approver-1"));
    }

    #[tokio::test]
    async fn stale_assignee_replay_after_reassignment_does_not_wake_newer_approval() {
        let mut port = trusted("approver-1");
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
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let newer_step = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let newer = suspend(EnterArgs {
            scope: newer_step.clone(),
            checkpoint: &waiting(),
            approver_user_id: "approver-2",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: Some("approver-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        assert_eq!(
            code(
                port.decide_and_resume(
                    &newer,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &newer_step,
                        decider: "approver-1",
                        action: ApprovalDecision::Approve,
                        note: "",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &running,
                        checkpoint_revision: 1,
                        checkpoint_scope: &cp_scope(),
                        lease_generation: 1,
                        step_key: "step-k",
                        next_node: Some("e")
                    }
                )
                .await
            ),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        assert_eq!(newer.status(), ApprovalStatus::Pending);
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn unapplicable_assignment_and_empty_role_denied() {
        let mut unscoped = facts(&["approver-1"], "tenant-1", "approver-1", false);
        unscoped.assignment_applies = false;
        let mut port = TrustedAuthority::new(unscoped);
        port.now = Some(150);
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
        let mut roleless = facts(&["approver-1"], "tenant-1", "approver-1", false);
        roleless.assignment_role = String::new();
        let mut port = TrustedAuthority::new(roleless);
        port.now = Some(150);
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
                DecideArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    decider: "pool-2",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150,
                },
                ResumeArgs {
                    checkpoint: &running,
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
        assert_eq!(decided.approval.decided_by(), Some("pool-2"));
        assert_eq!(decided.resume_error, None);
        assert!(decided.checkpoint.is_completed("a"));
        let mut current_pool = trusted("pool-2");
        let replayed = decide(
            &mut current_pool,
            &decided.approval,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "pool-2",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, decided.approval);
        let mut current_pool = trusted("pool-2");
        let resumed = current_pool
            .decide_and_resume(
                &decided.approval,
                DecideArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    decider: "pool-2",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150,
                },
                ResumeArgs {
                    checkpoint: &running,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp_scope(),
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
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
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-2",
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
                revoked_pool
                    .decide_and_resume(
                        &decided.approval,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "pool-2",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        },
                        ResumeArgs {
                            checkpoint: &running,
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
        let mut changed_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-1", "pool-9", false));
        assert_eq!(
            code(
                decide(
                    &mut changed_pool,
                    &decided.approval,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-2",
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
        let mut foreign_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-2", "pool-2", false));
        assert_eq!(
            code(
                foreign_pool
                    .decide_and_resume(
                        &decided.approval,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "pool-2",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150
                        },
                        ResumeArgs {
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
        let mut named = trusted("approver-1");
        let named_applied = decide(
            &mut named,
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
        let mut current_named = trusted("approver-1");
        let named_resumed = current_named
            .decide_and_resume(
                &named_applied,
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
                    checkpoint: &running,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp_scope(),
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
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
                            checkpoint: &running,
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
        let mut changed_named =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-9", false));
        assert_eq!(
            code(
                changed_named
                    .decide_and_resume(
                        &named_applied,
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
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn named_replay_revalidates_authority_without_effects() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut named = trusted("approver-1");
        let rejected = decide(
            &mut named,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Reject,
                note: "needs fixes",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        let mut current_named = trusted("approver-1");
        let replayed = decide(
            &mut current_named,
            &rejected,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Reject,
                note: "needs fixes",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, rejected);
        let mut current_named = trusted("approver-1");
        let resumed = current_named
            .decide_and_resume(
                &rejected,
                DecideArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    decider: "approver-1",
                    action: ApprovalDecision::Reject,
                    note: "needs fixes",
                    key: "k1",
                    now: 150,
                },
                ResumeArgs {
                    checkpoint: &running,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp_scope(),
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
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
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "approver-1",
                        action: ApprovalDecision::Reject,
                        note: "needs fixes",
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
                revoked_named
                    .decide_and_resume(
                        &rejected,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "approver-1",
                            action: ApprovalDecision::Reject,
                            note: "needs fixes",
                            key: "k1",
                            now: 150
                        },
                        ResumeArgs {
                            checkpoint: &running,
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
        let mut current_pool = trusted("pool-2");
        let replayed = decide(
            &mut current_pool,
            &rejected,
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
        assert_eq!(replayed, rejected);
        let mut revoked_pool =
            TrustedAuthority::new(facts(&["pool-2"], "tenant-1", "pool-2", true));
        assert_eq!(
            code(
                decide(
                    &mut revoked_pool,
                    &rejected,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-2",
                        action: ApprovalDecision::Reject,
                        note: "needs fixes",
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
                revoked_pool
                    .decide_and_resume(
                        &rejected,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &scope(),
                            decider: "pool-2",
                            action: ApprovalDecision::Reject,
                            note: "needs fixes",
                            key: "k1",
                            now: 150
                        },
                        ResumeArgs {
                            checkpoint: &running,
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
        let mut unscoped = facts(&["approver-1"], "tenant-1", "approver-1", false);
        unscoped.assignment_applies = false;
        let mut port = TrustedAuthority::new(unscoped);
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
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
                        checkpoint: &running,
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
        let mut roleless = facts(&["approver-1"], "tenant-1", "approver-1", false);
        roleless.assignment_role = String::new();
        let mut port = TrustedAuthority::new(roleless);
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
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
                        checkpoint: &running,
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
        let mut port = TrustedAuthority::new(DeciderFacts {
            user_ids: vec!["approver-1".to_owned()],
            company_id: "tenant-1".to_owned(),
            assignment_user_id: "approver-1".to_owned(),
            assignment_company_id: "tenant-2".to_owned(),
            assignment_role: "member".to_owned(),
            assignment_applies: true,
            revoked: false,
            valid_from: 0,
            expires_at: i64::MAX,
        });
        assert_eq!(
            code(
                port.decide_and_resume(
                    &applied,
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
                        checkpoint: &running,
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
        let mut revoked_named =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                revoked_named
                    .decide_and_resume(
                        &suspended(),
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
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn resumed_replay_rechecks_tenant_and_role() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut named = trusted("approver-1");
        let applied = decide(
            &mut named,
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
        let mut pooled = trusted("pool-2");
        let rejected = decide(
            &mut pooled,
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
        let mut foreign =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-2", "approver-1", false));
        assert_eq!(
            code(
                foreign
                    .decide_and_resume(
                        &applied,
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
                            checkpoint: &running,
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
        let mut roleless = facts(&["pool-2"], "tenant-1", "pool-2", false);
        roleless.assignment_role = String::new();
        let mut port = TrustedAuthority::new(roleless);
        assert_eq!(
            code(
                port.decide_and_resume(
                    &rejected,
                    DecideArgs {
                        expected_revision: 0,
                        scope: &scope(),
                        decider: "pool-2",
                        action: ApprovalDecision::Reject,
                        note: "needs fixes",
                        key: "k1",
                        now: 150
                    },
                    ResumeArgs {
                        checkpoint: &running,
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
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn threaded_checkpoint_replay_resumes_once_and_rejects_stale_proof() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut port = trusted("approver-1");
        let decided = port
            .decide_and_resume(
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
                    checkpoint: &running,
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
        assert_eq!(decided.resume_error, None);
        assert!(decided.checkpoint.is_completed("a"));
        assert_eq!(decided.checkpoint.revision(), 2);
        let mut current = trusted("approver-1");
        let replayed = current
            .decide_and_resume(
                &decided.approval,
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
                    checkpoint: &decided.checkpoint,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp_scope(),
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
            )
            .await
            .unwrap();
        assert_eq!(replayed.approval, decided.approval);
        assert_eq!(replayed.checkpoint, decided.checkpoint);
        assert_eq!(replayed.checkpoint.revision(), 2);
        assert_eq!(replayed.resume_error, None);
        let mut revoked =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                revoked.decide_and_resume(
                    &decided.approval,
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
                        checkpoint: &decided.checkpoint,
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
        let mut changed =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-9", false));
        assert_eq!(
            code(
                changed.decide_and_resume(
                    &decided.approval,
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
                        checkpoint: &decided.checkpoint,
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
        let mut roleless = facts(&["approver-1"], "tenant-1", "approver-1", false);
        roleless.assignment_role = String::new();
        let mut roleless_port = TrustedAuthority::new(roleless);
        assert_eq!(
            code(
                roleless_port
                    .decide_and_resume(
                        &decided.approval,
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
                            checkpoint: &decided.checkpoint,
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
        assert_eq!(decided.checkpoint.revision(), 2);
        assert!(decided.checkpoint.is_completed("a"));
    }

    #[tokio::test]
    async fn completed_duplicate_callback_acks_once_after_lease_rotation() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut port = trusted("approver-1");
        let decided = port
            .decide_and_resume(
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
                    checkpoint: &running,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp_scope(),
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
            )
            .await
            .unwrap();
        assert_eq!(decided.resume_error, None);
        assert_eq!(decided.checkpoint.revision(), 2);
        let released = decided
            .checkpoint
            .release_lease(2, &cp_scope(), 1)
            .unwrap();
        let reacquired = released.acquire_lease(3, &cp_scope()).unwrap();
        assert_eq!(reacquired.revision(), 4);
        assert_eq!(reacquired.lease_generation(), 2);
        assert!(reacquired.is_completed("a"));
        let step_scope = scope();
        let cp = cp_scope();
        let args = || DecideArgs {
            expected_revision: 0,
            scope: &step_scope,
            decider: "approver-1",
            action: ApprovalDecision::Approve,
            note: "",
            key: "k1",
            now: 150,
        };
        let mut current = trusted("approver-1");
        let replayed = current
            .decide_and_resume(
                &decided.approval,
                args(),
                ResumeArgs {
                    checkpoint: &reacquired,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp,
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
            )
            .await
            .unwrap();
        assert_eq!(replayed.approval, decided.approval);
        assert_eq!(replayed.checkpoint, reacquired);
        assert_eq!(replayed.checkpoint.revision(), 4);
        assert_eq!(replayed.resume_error, None);
        assert_eq!(
            replayed
                .checkpoint
                .steps()
                .iter()
                .filter(|step| step.node_id() == "a")
                .count(),
            1
        );
        let divergent = current
            .decide_and_resume(
                &decided.approval,
                args(),
                ResumeArgs {
                    checkpoint: &reacquired,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp,
                    lease_generation: 1,
                    step_key: "step-k2",
                    next_node: Some("e"),
                },
            )
            .await
            .unwrap();
        assert_eq!(divergent.approval, decided.approval);
        assert_eq!(divergent.checkpoint, reacquired);
        assert!(divergent.resume_error.is_some());
    }

    #[tokio::test]
    async fn duplicate_callback_ack_rejects_receipt_with_divergent_history() {
        let cp = cp_scope();
        let seeded = waiting()
            .acquire_lease(0, &cp)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cp,
                lease_generation: 1,
                node_id: "s",
                key: "pre-k",
                output: "done",
                next_node: Some("a"),
            })
            .unwrap()
            .release_lease(2, &cp, 1)
            .unwrap();
        assert_eq!(seeded.revision(), 3);
        let pending = suspend(EnterArgs {
            scope: scope(),
            checkpoint: &seeded,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let running = seeded.acquire_lease(3, &cp).unwrap();
        let mut port = trusted("approver-1");
        let decided = port
            .decide_and_resume(
                &pending,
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
                    checkpoint: &running,
                    checkpoint_revision: 4,
                    checkpoint_scope: &cp,
                    lease_generation: 2,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
            )
            .await
            .unwrap();
        assert_eq!(decided.resume_error, None);
        assert!(decided.checkpoint.is_completed("s"));
        assert!(decided.checkpoint.is_completed("a"));
        let fork = waiting()
            .acquire_lease(0, &cp)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &cp,
                lease_generation: 1,
                node_id: "a",
                key: "step-k",
                output: "approved",
                next_node: Some("e"),
            })
            .unwrap();
        assert_eq!(fork.pin(), decided.approval.pin());
        assert!(fork.encode().is_ok());
        assert!(fork.steps().iter().any(|step| {
            step.node_id() == "a" && step.key() == "step-k" && step.output() == "approved"
        }));
        assert!(!fork.is_completed("s"));
        let step_scope = scope();
        let replayed = port
            .decide_and_resume(
                &decided.approval,
                DecideArgs {
                    expected_revision: 0,
                    scope: &step_scope,
                    decider: "approver-1",
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150,
                },
                ResumeArgs {
                    checkpoint: &fork,
                    checkpoint_revision: 1,
                    checkpoint_scope: &cp,
                    lease_generation: 1,
                    step_key: "step-k",
                    next_node: Some("e"),
                },
            )
            .await
            .unwrap();
        assert_eq!(replayed.approval, decided.approval);
        assert_eq!(replayed.checkpoint, fork);
        assert_eq!(
            replayed.resume_error.as_ref().unwrap().code,
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
    }

    #[tokio::test]
    async fn completion_requester_intersection_decides_for_named_pool_and_alias() {
        let named_state = pending(
            "requester-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        let mut named_port = trusted("requester-1");
        assert!(
            named_port
                .current(&named_state, "requester-1")
                .await
                .unwrap()
                .can_decide
        );
        let applied = decide(
            &mut named_port,
            &named_state,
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
        let mut replay_port = trusted("requester-1");
        let replayed = decide(
            &mut replay_port,
            &applied,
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
        assert_eq!(replayed, applied);
        let pooled_state = pending(
            "approver-1",
            &["requester-1"],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        let mut pooled_port = trusted("requester-1");
        let rejected = decide(
            &mut pooled_port,
            &pooled_state,
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "requester-1",
                action: ApprovalDecision::Reject,
                note: "needs fixes",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(rejected.status(), ApprovalStatus::Rejected);
        assert_eq!(rejected.decided_by(), Some("requester-1"));
        let alias_state = pending(
            "approver-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        let mut alias_port = TrustedAuthority::new(facts(
            &["approver-1", "requester-1"],
            "tenant-1",
            "approver-1",
            false,
        ));
        alias_port.now = Some(150);
        assert!(
            alias_port
                .current(&alias_state, "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        let alias_applied = decide(
            &mut alias_port,
            &alias_state,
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
        assert_eq!(alias_applied.status(), ApprovalStatus::Approved);
        assert_eq!(alias_applied.decided_by(), Some("approver-1"));
    }

    #[tokio::test]
    async fn start_requester_intersection_and_requester_only_completion_denied() {
        let start_state = pending(
            "requester-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        let mut start_port = trusted("requester-1");
        assert!(
            !start_port
                .current(&start_state, "requester-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut start_port,
                    &start_state,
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
        let alias_state = pending(
            "approver-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        let mut alias_port = TrustedAuthority::new(facts(
            &["approver-1", "requester-1"],
            "tenant-1",
            "approver-1",
            false,
        ));
        alias_port.now = Some(150);
        assert!(
            !alias_port
                .current(&alias_state, "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut alias_port,
                    &alias_state,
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
        let requester_only = pending("approver-1", &[], "requester-1", None, "completion");
        let mut requester_port = trusted("requester-1");
        assert!(
            !requester_port
                .current(&requester_only, "requester-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut requester_port,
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
        assert_eq!(requester_only.status(), ApprovalStatus::Pending);
    }

    #[tokio::test]
    async fn completion_intersection_denied_when_revoked_unauthorized_or_assignee() {
        let state = pending(
            "requester-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        let mut revoked =
            TrustedAuthority::new(facts(&["requester-1"], "tenant-1", "requester-1", true));
        revoked.now = Some(150);
        assert!(
            !revoked
                .current(&state, "requester-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut revoked,
                    &state,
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
        let mut unauthorized =
            TrustedAuthority::new(facts(&["requester-1"], "tenant-1", "approver-9", false));
        unauthorized.now = Some(150);
        assert!(
            !unauthorized
                .current(&state, "requester-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut unauthorized,
                    &state,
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
        let assignee_state = pending(
            "requester-1",
            &[],
            "requester-1",
            Some("requester-1"),
            "completion",
        );
        let mut assignee_port = trusted("requester-1");
        assert!(
            !assignee_port
                .current(&assignee_state, "requester-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut assignee_port,
                    &assignee_state,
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
        let alias_assignee_state = pending(
            "approver-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        let mut alias_assignee_port = TrustedAuthority::new(facts(
            &["approver-1", "assignee-1", "requester-1"],
            "tenant-1",
            "approver-1",
            false,
        ));
        alias_assignee_port.now = Some(150);
        assert!(
            !alias_assignee_port
                .current(&alias_assignee_state, "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut alias_assignee_port,
                    &alias_assignee_state,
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
        assert_eq!(alias_assignee_state.status(), ApprovalStatus::Pending);
    }

    #[tokio::test]
    async fn expired_cached_context_denied_for_fresh_and_replayed_challenge() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut valid = facts(&["approver-1"], "tenant-1", "approver-1", false);
        valid.expires_at = 151;
        let mut valid_port = TrustedAuthority::new(valid);
        let applied = valid_port
            .decide(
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
        let mut stale = facts(&["approver-1"], "tenant-1", "approver-1", false);
        stale.expires_at = 150;
        let mut stale_port = TrustedAuthority::new(stale);
        assert_eq!(
            code(
                stale_port
                    .decide(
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
                stale_port
                    .decide(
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
        assert_eq!(
            code(
                stale_port
                    .decide_and_resume(
                        &applied,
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
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(applied.decided_by(), Some("approver-1"));
    }

    #[tokio::test]
    async fn supplied_now_gates_context_through_free_decide_and_open_live() {
        let mut diverged_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        diverged_facts.expires_at = 200;
        let mut diverged_port = TrustedAuthority::new(diverged_facts);
        let diverged = decide(
            &mut diverged_port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            },
        )
        .await
        .unwrap();
        assert_eq!(diverged.status(), ApprovalStatus::Approved);
        assert_eq!(
            open_live(
                &mut diverged_port,
                &[suspended()],
                "tenant-1",
                "approver-1",
                150,
                100
            )
            .await
            .unwrap()
            .len(),
            1
        );
        assert_eq!(
            diverged_port
                .open_live(&[suspended()], "tenant-1", "approver-1", 150, 100)
                .await
                .unwrap()
                .len(),
            1
        );
        let mut stale_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        stale_facts.expires_at = 150;
        let mut stale_port = TrustedAuthority::new(stale_facts);
        stale_port.now = Some(150);
        assert!(
            !stale_port
                .current(&suspended(), "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                decide(
                    &mut stale_port,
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
        assert!(
            open_live(
                &mut stale_port,
                &[suspended()],
                "tenant-1",
                "approver-1",
                150,
                100
            )
            .await
            .unwrap()
            .is_empty()
        );
        let mut valid_port = trusted("approver-1");
        let applied = decide(
            &mut valid_port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            },
        )
        .await
        .unwrap();
        assert_eq!(
            code(
                decide(
                    &mut stale_port,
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
        assert_eq!(
            open_live(
                &mut valid_port,
                &[suspended()],
                "tenant-1",
                "approver-1",
                150,
                100
            )
            .await
            .unwrap()
            .len(),
            1
        );
        let mut unarmed_port =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", false));
        assert!(
            !unarmed_port
                .current(&suspended(), "approver-1")
                .await
                .unwrap()
                .can_decide
        );
        assert_eq!(
            code(
                erpx_workflow_server::public::graph_inbox::decide(
                    &mut unarmed_port,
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
        assert!(
            erpx_workflow_server::public::graph_inbox::open_live(
                &mut unarmed_port,
                &[suspended()],
                "tenant-1",
                "approver-1",
                150,
                100
            )
            .await
            .unwrap()
            .is_empty()
        );
        let mut future_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        future_facts.expires_at = i64::MAX - 1;
        let mut future_port = TrustedAuthority::new(future_facts);
        future_port.now = Some(i64::MAX);
        assert!(
            !future_port
                .current(&suspended(), "approver-1")
                .await
                .unwrap()
                .can_decide
        );
    }

    #[tokio::test]
    async fn revoked_manager_cannot_approve_stale_step_or_deliver_effects() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut named = trusted("approver-1");
        let applied = decide(
            &mut named,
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
        let newer_step = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        let newer = suspend(EnterArgs {
            scope: newer_step.clone(),
            checkpoint: &waiting(),
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let mut revoked =
            TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true));
        assert_eq!(
            code(
                revoked
                    .decide_and_resume(
                        &newer,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &newer_step,
                            decider: "approver-1",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150,
                        },
                        ResumeArgs {
                            checkpoint: &running,
                            checkpoint_revision: 1,
                            checkpoint_scope: &cp_scope(),
                            lease_generation: 1,
                            step_key: "step-k",
                            next_node: Some("e"),
                        },
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(newer.status(), ApprovalStatus::Pending);
        assert!(!running.is_completed("a"));
        let mut unscoped = facts(&["approver-1"], "tenant-1", "approver-1", false);
        unscoped.assignment_applies = false;
        let mut unscoped_port = TrustedAuthority::new(unscoped);
        assert_eq!(
            code(
                unscoped_port
                    .decide_and_resume(
                        &newer,
                        DecideArgs {
                            expected_revision: 0,
                            scope: &newer_step,
                            decider: "approver-1",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150,
                        },
                        ResumeArgs {
                            checkpoint: &running,
                            checkpoint_revision: 1,
                            checkpoint_scope: &cp_scope(),
                            lease_generation: 1,
                            step_key: "step-k",
                            next_node: Some("e"),
                        },
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(newer.status(), ApprovalStatus::Pending);
        assert!(!running.is_completed("a"));
        assert_eq!(
            code(
                revoked
                    .decide_and_resume(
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
                        ResumeArgs {
                            checkpoint: &running,
                            checkpoint_revision: 1,
                            checkpoint_scope: &cp_scope(),
                            lease_generation: 1,
                            step_key: "step-k",
                            next_node: Some("e"),
                        },
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
    }

    #[tokio::test]
    async fn open_live_wrapper_rejects_stale_context() {
        let mut stale_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        stale_facts.expires_at = 150;
        let mut stale_port = TrustedAuthority::new(stale_facts);
        assert_eq!(
            code(
                stale_port
                    .open_live(&[suspended()], "tenant-1", "approver-1", 150, 100)
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut valid_port = trusted("approver-1");
        assert_eq!(
            valid_port
                .open_live(&[suspended()], "tenant-1", "approver-1", 150, 100)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn approved_step_evidence_requires_exact_approved_current_manager() {
        let mut port = trusted("approver-1");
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
        assert_eq!(
            port.approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 150)
                .unwrap(),
            ApprovedStepEvidence {
                tenant_id: "tenant-1".to_owned(),
                run_id: "run-1".to_owned(),
                node_id: "a".to_owned(),
                iteration: 0,
                approval_id: "k1".to_owned(),
                manager_id: "approver-1".to_owned(),
                decided_at: 150,
                revision: 1,
            }
        );
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        for (tenant, run, approval, manager) in [
            ("tenant-2", "run-1", "k1", "approver-1"),
            ("tenant-1", "run-2", "k1", "approver-1"),
            ("tenant-1", "run-1", "k2", "approver-1"),
            ("tenant-1", "run-1", "k1", "pool-1"),
            ("tenant-1", "run-1", "k1", "approver-2"),
        ] {
            assert_eq!(
                code(port.approved_step_evidence(&applied, tenant, run, approval, manager, 150)),
                "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
            );
        }
        assert_eq!(
            code(port.approved_step_evidence(&suspended(), "tenant-1", "run-1", "k1", "approver-1", 150)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let rejected = decide(
            &mut port,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "approver-1",
                action: ApprovalDecision::Reject,
                note: "needs fixes",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            code(port.approved_step_evidence(&rejected, "tenant-1", "run-1", "k1", "approver-1", 150)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let revoked = TrustedAuthority::new(facts(
            &["approver-1"],
            "tenant-1",
            "approver-1",
            true,
        ));
        assert_eq!(
            code(revoked.approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 150)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let foreign = TrustedAuthority::new(facts(
            &["approver-1"],
            "tenant-2",
            "approver-1",
            false,
        ));
        assert_eq!(
            code(foreign.approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 150)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut stale_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        stale_facts.expires_at = 150;
        let stale = TrustedAuthority::new(stale_facts);
        assert_eq!(
            code(stale.approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 150)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut pooled = trusted("pool-2");
        let pooled_applied = decide(
            &mut pooled,
            &suspended(),
            DecideArgs {
                expected_revision: 0,
                scope: &scope(),
                decider: "pool-2",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            pooled
                .approved_step_evidence(&pooled_applied, "tenant-1", "run-1", "k1", "pool-2", 150)
                .unwrap()
                .manager_id,
            "pool-2"
        );
    }

    #[tokio::test]
    async fn approved_step_evidence_rejects_future_stale_and_revisionless_decisions() {
        let mut port = trusted("approver-1");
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
        assert_eq!(applied.decided_at(), Some(150));
        assert_eq!(applied.revision(), 1);
        assert!(
            port.approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 150)
                .is_ok()
        );
        assert!(
            port.approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 199)
                .is_ok()
        );
        for now in [149, 200, 201] {
            assert_eq!(
                code(port.approved_step_evidence(
                    &applied,
                    "tenant-1",
                    "run-1",
                    "k1",
                    "approver-1",
                    now
                )),
                "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
            );
        }
        let forged = ApprovalState::parse(
            &applied
                .encode()
                .unwrap()
                .replace("\"revision\":1", "\"revision\":0"),
        )
        .unwrap();
        assert_eq!(forged.status(), ApprovalStatus::Approved);
        assert_eq!(forged.revision(), 0);
        assert_eq!(
            code(port.approved_step_evidence(
                &forged,
                "tenant-1",
                "run-1",
                "k1",
                "approver-1",
                150
            )),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let revoked = TrustedAuthority::new(facts(
            &["approver-1"],
            "tenant-1",
            "approver-1",
            true,
        ));
        assert_eq!(
            code(revoked.approved_step_evidence(
                &applied,
                "tenant-1",
                "run-1",
                "k1",
                "approver-1",
                150
            )),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[tokio::test]
    async fn not_yet_valid_assignment_denied_on_fresh_resume_replay_and_evidence() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut future_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        future_facts.valid_from = 151;
        let mut future = TrustedAuthority::new(future_facts);
        let step_scope = scope();
        let args = || DecideArgs {
            expected_revision: 0,
            scope: &step_scope,
            decider: "approver-1",
            action: ApprovalDecision::Approve,
            note: "",
            key: "k1",
            now: 150,
        };
        let checkpoint_scope = cp_scope();
        fn resume<'a>(
            checkpoint: &'a CheckpointState,
            checkpoint_scope: &'a CheckpointScope,
        ) -> ResumeArgs<'a> {
            ResumeArgs {
                checkpoint,
                checkpoint_revision: 1,
                checkpoint_scope,
                lease_generation: 1,
                step_key: "step-k",
                next_node: Some("e"),
            }
        }
        assert_eq!(
            code(
                future
                    .decide_and_resume(&suspended(), args(), resume(&running, &checkpoint_scope))
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(!running.is_completed("a"));
        let mut boundary_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
        boundary_facts.valid_from = 150;
        let mut boundary = TrustedAuthority::new(boundary_facts);
        let applied = boundary
            .decide_and_resume(&suspended(), args(), resume(&running, &checkpoint_scope))
            .await
            .unwrap();
        assert_eq!(applied.approval.status(), ApprovalStatus::Approved);
        assert_eq!(applied.resume_error, None);
        assert!(applied.checkpoint.is_completed("a"));
        let replayed = boundary
            .decide_and_resume(
                &applied.approval,
                args(),
                resume(&applied.checkpoint, &checkpoint_scope),
            )
            .await
            .unwrap();
        assert_eq!(replayed.approval, applied.approval);
        assert_eq!(replayed.checkpoint, applied.checkpoint);
        assert_eq!(
            code(
                future
                    .decide_and_resume(
                        &applied.approval,
                        args(),
                        resume(&applied.checkpoint, &checkpoint_scope)
                    )
                    .await
            ),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(future.approved_step_evidence(
                &applied.approval,
                "tenant-1",
                "run-1",
                "k1",
                "approver-1",
                150
            )),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert!(boundary
            .approved_step_evidence(&applied.approval, "tenant-1", "run-1", "k1", "approver-1", 150)
            .is_ok());
        assert_eq!(applied.checkpoint.revision(), 2);
    }

    #[tokio::test]
    async fn approved_step_evidence_revalidates_current_role_scope_and_reassignment() {
        let running = waiting().acquire_lease(0, &cp_scope()).unwrap();
        let mut named = trusted("approver-1");
        let applied = decide(
            &mut named,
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
        let evidence = |port: &TrustedAuthority| {
            code(port.approved_step_evidence(
                &applied,
                "tenant-1",
                "run-1",
                "k1",
                "approver-1",
                150,
            ))
        };
        assert!(trusted("approver-1")
            .approved_step_evidence(&applied, "tenant-1", "run-1", "k1", "approver-1", 150)
            .is_ok());
        let mut roleless = facts(&["approver-1"], "tenant-1", "approver-1", false);
        roleless.assignment_role = String::new();
        assert_eq!(
            evidence(&TrustedAuthority::new(roleless)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut unscoped = facts(&["approver-1"], "tenant-1", "approver-1", false);
        unscoped.assignment_applies = false;
        assert_eq!(
            evidence(&TrustedAuthority::new(unscoped)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut mismatched = facts(&["approver-1"], "tenant-1", "approver-1", false);
        mismatched.assignment_company_id = "tenant-2".to_owned();
        assert_eq!(
            evidence(&TrustedAuthority::new(mismatched)),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            evidence(&TrustedAuthority::new(facts(
                &["approver-1"],
                "tenant-1",
                "approver-9",
                false
            ))),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let mut alias_merged =
            TrustedAuthority::new(facts(&["approver-1", "assignee-1"], "tenant-1", "approver-1", false));
        assert_eq!(
            evidence(&alias_merged),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(
                alias_merged
                    .decide_and_resume(
                        &applied,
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
                            checkpoint: &running,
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
        assert!(!running.is_completed("a"));
        assert_eq!(applied.status(), ApprovalStatus::Approved);
    }

    use crate::pos_events::SettledSaleEvent;
    use crate::vip_reward::{
        QualifiedVipRule, VipActor, VipQualificationFuture, VipRewardAuthorizer,
        VipRewardQualificationPort, VipWorkspaceFuture, VipWorkspaceGrantPort, VipWorkspaceGrants,
    };
    use erpx_crm_server::public::vip_reward::{RewardAuthorizer, RewardError, RewardGrant};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct VipFakeWorkspace {
        calls: Arc<AtomicUsize>,
    }

    impl VipWorkspaceGrantPort for VipFakeWorkspace {
        fn grants<'a>(
            &'a mut self,
            _actor: &'a VipActor,
            _reward: &'a RewardGrant,
        ) -> VipWorkspaceFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(VipWorkspaceGrants {
                    menu_granted: true,
                    record_granted: true,
                    field_granted: true,
                })
            })
        }
    }

    struct VipFakeQualification {
        calls: Arc<AtomicUsize>,
    }

    impl VipRewardQualificationPort for VipFakeQualification {
        fn qualify<'a>(
            &'a mut self,
            _actor: &'a VipActor,
            _reward: &'a RewardGrant,
        ) -> VipQualificationFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(Some(QualifiedVipRule {
                    rule_id: "rule-1".to_owned(),
                    rule_revision: 1,
                }))
            })
        }
    }

    fn vip_reward() -> RewardGrant {
        RewardGrant {
            company_id: "tenant-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            sale_id: "sale-1".to_owned(),
            party_id: "party-1".to_owned(),
            rule_id: "rule-1".to_owned(),
            graph_run_id: "run-1".to_owned(),
            approval_id: "k1".to_owned(),
            manager_id: "approver-1".to_owned(),
            currency: "THB".to_owned(),
            sale_version: 1,
            rule_revision: 1,
            total_minor: 12_500,
        }
    }

    fn vip_authorizer(
        approval: ApprovalState,
        workspace_calls: Arc<AtomicUsize>,
        qualification_calls: Arc<AtomicUsize>,
    ) -> VipRewardAuthorizer<VipFakeWorkspace, VipFakeQualification> {
        VipRewardAuthorizer::new(
            VipActor {
                user_id: "approver-1".to_owned(),
                company_id: "tenant-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                org_wide: false,
            },
            SettledSaleEvent {
                sale_id: "sale-1".to_owned(),
                company_id: "tenant-1".to_owned(),
                number: "S-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                business_date: "2026-12-22".to_owned(),
                currency: "THB".to_owned(),
                total_minor: 12_500,
                party_id: Some("party-1".to_owned()),
                version: 1,
            },
            approval,
            VipFakeWorkspace {
                calls: workspace_calls,
            },
            VipFakeQualification {
                calls: qualification_calls,
            },
        )
    }

    #[tokio::test]
    async fn real_trusted_transition_feeds_vip_reward_manager_decision() {
        let mut port = trusted("approver-1");
        let step_scope = scope();
        let args = || DecideArgs {
            expected_revision: 0,
            scope: &step_scope,
            decider: "approver-1",
            action: ApprovalDecision::Approve,
            note: "",
            key: "k1",
            now: 150,
        };
        let applied = port.decide(&suspended(), args()).await.unwrap();
        assert_eq!(applied.status(), ApprovalStatus::Approved);
        assert_eq!(applied.decision_key(), Some("k1"));
        let replayed = port.decide(&applied, args()).await.unwrap();
        assert_eq!(replayed, applied);
        assert_eq!(replayed.decision_key(), Some("k1"));
        assert_eq!(
            port.approved_step_evidence(&replayed, "tenant-1", "run-1", "k1", "approver-1", 150)
                .unwrap(),
            ApprovedStepEvidence {
                tenant_id: "tenant-1".to_owned(),
                run_id: "run-1".to_owned(),
                node_id: "a".to_owned(),
                iteration: 0,
                approval_id: "k1".to_owned(),
                manager_id: "approver-1".to_owned(),
                decided_at: 150,
                revision: 1,
            }
        );
        let reward = vip_reward();
        let workspace_calls = Arc::new(AtomicUsize::new(0));
        let qualification_calls = Arc::new(AtomicUsize::new(0));
        let mut authorizer = vip_authorizer(
            replayed.clone(),
            workspace_calls.clone(),
            qualification_calls.clone(),
        );
        let evidence = authorizer.authorize(&reward).await.unwrap();
        assert!(evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Ok(()));
        assert_eq!(workspace_calls.load(Ordering::SeqCst), 1);
        assert_eq!(qualification_calls.load(Ordering::SeqCst), 1);
        let mut rebound_run = reward.clone();
        rebound_run.graph_run_id = "run-2".to_owned();
        let workspace_calls = Arc::new(AtomicUsize::new(0));
        let qualification_calls = Arc::new(AtomicUsize::new(0));
        let mut authorizer = vip_authorizer(
            replayed.clone(),
            workspace_calls.clone(),
            qualification_calls.clone(),
        );
        let evidence = authorizer.authorize(&rebound_run).await.unwrap();
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&rebound_run), Err(RewardError::Denied));
        assert_eq!(workspace_calls.load(Ordering::SeqCst), 0);
        assert_eq!(qualification_calls.load(Ordering::SeqCst), 0);
        let mut rebound_tenant = reward.clone();
        rebound_tenant.company_id = "tenant-2".to_owned();
        let workspace_calls = Arc::new(AtomicUsize::new(0));
        let mut authorizer = vip_authorizer(
            replayed.clone(),
            workspace_calls.clone(),
            Arc::new(AtomicUsize::new(0)),
        );
        let evidence = authorizer.authorize(&rebound_tenant).await.unwrap();
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&rebound_tenant), Err(RewardError::Denied));
        assert_eq!(workspace_calls.load(Ordering::SeqCst), 0);
        let mut rebound_approval = reward.clone();
        rebound_approval.approval_id = "k2".to_owned();
        let workspace_calls = Arc::new(AtomicUsize::new(0));
        let qualification_calls = Arc::new(AtomicUsize::new(0));
        let mut authorizer = vip_authorizer(
            replayed,
            workspace_calls.clone(),
            qualification_calls.clone(),
        );
        let evidence = authorizer.authorize(&rebound_approval).await.unwrap();
        assert!(!evidence.manager_approved);
        assert_eq!(
            evidence.require(&rebound_approval),
            Err(RewardError::Denied)
        );
        assert_eq!(workspace_calls.load(Ordering::SeqCst), 0);
        assert_eq!(qualification_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn approved_vip_reward_derives_identity_from_evidence_and_settled_sale() {
        let evidence = ApprovedStepEvidence {
            tenant_id: "tenant-1".to_owned(),
            run_id: "run-1".to_owned(),
            node_id: "a".to_owned(),
            iteration: 0,
            approval_id: "k1".to_owned(),
            manager_id: "approver-1".to_owned(),
            decided_at: 150,
            revision: 1,
        };
        let settled = SettledSaleEvent {
            sale_id: "sale-1".to_owned(),
            company_id: "tenant-1".to_owned(),
            number: "S-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            business_date: "2026-12-22".to_owned(),
            currency: "THB".to_owned(),
            total_minor: 12_500,
            party_id: Some("party-1".to_owned()),
            version: 1,
        };
        assert_eq!(
            approved_vip_reward(&evidence, &settled, "rule-1", 1).unwrap(),
            vip_reward()
        );
        let mut foreign = settled.clone();
        foreign.company_id = "tenant-2".to_owned();
        assert_eq!(
            approved_vip_reward(&evidence, &foreign, "rule-1", 1),
            Err(RewardError::Denied)
        );
        for invalid in [
            {
                let mut e = settled.clone();
                e.party_id = Some(" party-1".to_owned());
                e
            },
            {
                let mut e = settled.clone();
                e.branch_id = String::new();
                e
            },
            {
                let mut e = settled.clone();
                e.sale_id = String::new();
                e
            },
            {
                let mut e = settled.clone();
                e.currency = String::new();
                e
            },
            {
                let mut e = settled.clone();
                e.version = 0;
                e
            },
            {
                let mut e = settled.clone();
                e.total_minor = 0;
                e
            },
        ] {
            assert_eq!(
                approved_vip_reward(&evidence, &invalid, "rule-1", 1),
                Err(RewardError::Denied)
            );
        }
        assert_eq!(
            approved_vip_reward(&evidence, &settled, " ", 1),
            Err(RewardError::Denied)
        );
        assert_eq!(
            approved_vip_reward(&evidence, &settled, "rule-1", 0),
            Err(RewardError::Denied)
        );
        let mut no_party = settled;
        no_party.party_id = None;
        assert_eq!(
            approved_vip_reward(&evidence, &no_party, "rule-1", 1),
            Err(RewardError::Denied)
        );
    }

    #[test]
    fn persisted_scope_requires_tenant_and_run_key_match() {
        let run_scope = GraphRunScope {
            company: erpx_platform_shared_server::public::CompanyId::new(
                "tenant-1".to_owned(),
            )
            .unwrap(),
            product: "prod".to_owned(),
            workflow: "graph-1".to_owned(),
            run_key: "run-1".to_owned(),
        };
        assert!(scope_coherent(&run_scope, &scope()));
        let foreign_run = ApprovalScope::new("tenant-1", "run-2", "a", 0).unwrap();
        assert!(!scope_coherent(&run_scope, &foreign_run));
        let foreign_tenant = ApprovalScope::new("tenant-2", "run-1", "a", 0).unwrap();
        assert!(!scope_coherent(&run_scope, &foreign_tenant));
    }

    #[test]
    fn persisted_decision_with_resume_error_is_not_recorded() {
        let failed = Decided {
            approval: suspended(),
            checkpoint: waiting(),
            resume_error: Some(mismatch()),
        };
        let error = ensure_resumed(failed).unwrap_err();
        assert_eq!(
            match error {
                Error::Business(error) => error.code,
                Error::Persistence(_) => "persistence",
            },
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        let resumed = Decided {
            approval: suspended(),
            checkpoint: waiting(),
            resume_error: None,
        };
        assert_eq!(ensure_resumed(resumed).unwrap().approval, suspended());
    }

    #[test]
    fn persisted_inbox_keys_are_sorted_and_deduped() {
        let run = |run_key: &str| GraphRunScope {
            company: erpx_platform_shared_server::public::CompanyId::new(
                "tenant-1".to_owned(),
            )
            .unwrap(),
            product: "prod".to_owned(),
            workflow: "graph-1".to_owned(),
            run_key: run_key.to_owned(),
        };
        let keys = vec![
            (run("run-2"), "b", 0),
            (run("run-1"), "a", 1),
            (run("run-1"), "a", 1),
            (run("run-1"), "a", 0),
        ];
        assert_eq!(ordered_keys(&keys), vec![&keys[3], &keys[1], &keys[0]]);
    }

    #[test]
    fn only_stale_or_incoherent_keys_are_skipped() {
        assert!(stale(&BusinessError::new(
            FailureKind::Conflict,
            "GRAPH_APPROVAL_REVISION_CONFLICT",
            "stale",
        )));
        assert!(stale(&BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_APPROVAL_SOURCE_INVALID",
            "incoherent",
        )));
        assert!(!stale(&BusinessError::invalid(
            "GRAPH_APPROVAL_INVALID",
            "invalid",
        )));
        assert!(!stale(&not_current()));
    }

    const PERSISTED_DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";
    const PERSISTED_OWNER: &str = "owner-1-token-0001";

    fn persisted_run(company_id: &str, run_key: &str) -> GraphRunScope {
        GraphRunScope {
            company: erpx_platform_shared_server::public::CompanyId::new(
                company_id.to_owned(),
            )
            .unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: run_key.to_owned(),
        }
    }

    async fn persisted_now(pool: &DatabasePool) -> i64 {
        sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    async fn persisted_seed_revision(pool: &DatabasePool, company_id: &str) {
        use erpx_platform_shared_server::public::{CompanyId, UserId};
        use erpx_workflow_server::public::graph_revision::{
            ActivateArgs, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
        };
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workflow_graph_revisions \
             WHERE company_id=$1 AND product='finance' AND workflow='approve' AND version=1",
        )
        .bind(company_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        if count != 0 {
            return;
        }
        let company = CompanyId::new(company_id.to_owned()).unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        let revisions = PgGraphRevisionStore::new();
        let revision = GraphRevision {
            company: company.clone(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 1,
            document: GraphDocument::parse(PERSISTED_DOC).unwrap(),
            created_by: UserId::new("user-1").unwrap(),
            created_at: 100,
        };
        assert_eq!(
            revisions
                .insert_revision(&mut *tx, &revision)
                .await
                .unwrap(),
            GraphRevisionInsert::Inserted
        );
        revisions
            .activate(
                &mut *tx,
                ActivateArgs {
                    company: &company,
                    product: "finance",
                    workflow: "approve",
                    target_version: 1,
                    expected_pointer: 0,
                    now: 100,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn persisted_seed_at_approval(
        pool: &DatabasePool,
        company_id: &str,
        run_key: &str,
    ) -> (GraphRunScope, CheckpointState) {
        use erpx_workflow_server::public::graph_run::{PgGraphRunStore, RunCompleteStepArgs};
        persisted_seed_revision(pool, company_id).await;
        let scope = persisted_run(company_id, run_key);
        let now = persisted_now(pool).await;
        {
            let mut tx = pool.raw().begin().await.unwrap();
            PgGraphRunStore::new()
                .start(&mut *tx, &scope, "s", now)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let now = persisted_now(pool).await;
        let leased = {
            let mut tx = pool.raw().begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .acquire_lease(&mut *tx, &scope, PERSISTED_OWNER, now, now + 600_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        let now = persisted_now(pool).await;
        let stepped = {
            let mut tx = pool.raw().begin().await.unwrap();
            let run = PgGraphRunStore::new()
                .complete_step(
                    &mut *tx,
                    RunCompleteStepArgs {
                        scope: &scope,
                        owner_token: PERSISTED_OWNER,
                        expected_revision: leased.checkpoint.revision(),
                        node_id: "s",
                        step_key: "k-s",
                        output: "out-s",
                        next_node: Some("a"),
                        now,
                    },
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            run
        };
        assert_eq!(stepped.checkpoint.current_node(), Some("a"));
        (scope, stepped.checkpoint)
    }

    async fn persisted_load(
        pool: &DatabasePool,
        scope: &GraphRunScope,
        node_id: &str,
        iteration: u32,
    ) -> Option<ApprovalState> {
        let mut tx = pool.raw().begin().await.unwrap();
        let state = PgGraphApprovalStore::new()
            .load_locked(&mut *tx, scope, node_id, iteration)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        state
    }

    fn persisted_code<T: std::fmt::Debug>(result: Result<T, Error>) -> &'static str {
        match result {
            Ok(value) => panic!("unexpected success: {value:?}"),
            Err(Error::Business(error)) => error.code,
            Err(Error::Persistence(error)) => panic!("unexpected persistence error: {error:?}"),
        }
    }

    #[tokio::test]
    async fn decide_persisted_rejects_revoked_expired_and_aliased_requester() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, MigrationTrack, PoolLimits, connect_pool, load_migrations,
            migrate_database,
        };
        use erpx_workflow_server::public::graph_approval::EnterArgs as ApprovalEnterArgs;
        use sqlx::Connection;
        use std::path::Path;
        use std::str::FromStr as _;
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options =
            sqlx::postgres::PgConnectOptions::from_str(&admin_url).expect("valid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert_eq!(admin_options.get_port(), 5432);
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("erpx_dev_rust_{token}");
        let mut admin = sqlx::postgres::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let run = async {
            let config =
                DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 4,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &migrations)
                .await
                .unwrap();
            let (run_scope, checkpoint) =
                persisted_seed_at_approval(&pool, "tenant-1", "run-1").await;
            let approval_scope = ApprovalScope::new("tenant-1", "run-1", "a", 0).unwrap();
            let pending_state = ApprovalState::enter(ApprovalEnterArgs {
                scope: approval_scope.clone(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &["pool-1"],
                requester_user_id: "requester-1",
                assignee_user_id: Some("assignee-1"),
                phase: "start",
                suspended_at: 100,
                expires_at: 10_000,
            })
            .unwrap();
            {
                let mut tx = pool.raw().begin().await.unwrap();
                PgGraphApprovalStore::new()
                    .insert_pending(&mut *tx, &run_scope, &pending_state)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            let decide_args = || DecideArgs {
                expected_revision: 0,
                scope: &approval_scope,
                decider: "approver-1",
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            };
            let mut expired_facts = facts(&["approver-1"], "tenant-1", "approver-1", false);
            expired_facts.expires_at = 150;
            for mut authority in [
                TrustedAuthority::new(facts(&["approver-1"], "tenant-1", "approver-1", true)),
                TrustedAuthority::new(expired_facts),
                TrustedAuthority::new(facts(
                    &["approver-1", "requester-1"],
                    "tenant-1",
                    "approver-1",
                    false,
                )),
            ] {
                let mut tx = pool.raw().begin().await.unwrap();
                let result = authority
                    .decide_persisted(&mut *tx, &run_scope, decide_args())
                    .await;
                tx.rollback().await.unwrap();
                assert_eq!(
                    persisted_code(result),
                    "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
                );
            }
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(pending_state.clone())
            );
            for foreign in [
                persisted_run("tenant-1", "run-9"),
                persisted_run("tenant-2", "run-1"),
            ] {
                let mut tx = pool.raw().begin().await.unwrap();
                let mut authority = trusted("approver-1");
                let result = authority
                    .decide_persisted(&mut *tx, &foreign, decide_args())
                    .await;
                tx.rollback().await.unwrap();
                assert_eq!(persisted_code(result), "GRAPH_APPROVAL_SCOPE_MISMATCH");
            }
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(pending_state.clone())
            );
            {
                let mut bare = pool.raw().acquire().await.unwrap();
                let mut authority = trusted("approver-1");
                let result = authority
                    .decide_persisted(&mut *bare, &run_scope, decide_args())
                    .await;
                assert_eq!(
                    persisted_code(result),
                    "GRAPH_APPROVAL_TRANSACTION_REQUIRED"
                );
            }
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(pending_state)
            );
            let mut authority = trusted("approver-1");
            let applied = {
                let mut tx = pool.raw().begin().await.unwrap();
                let decided = authority
                    .decide_persisted(&mut *tx, &run_scope, decide_args())
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                decided
            };
            assert_eq!(applied.status(), ApprovalStatus::Approved);
            assert_eq!(applied.revision(), 1);
            assert_eq!(applied.decided_by(), Some("approver-1"));
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(applied.clone())
            );
            let replayed = {
                let mut tx = pool.raw().begin().await.unwrap();
                let replayed = authority
                    .decide_persisted(&mut *tx, &run_scope, decide_args())
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                replayed
            };
            assert_eq!(replayed, applied);
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(applied)
            );
            pool.close().await;
        };
        run.await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn decide_persisted_refuses_expired_boundary_and_keeps_pending() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, MigrationTrack, PoolLimits, connect_pool, load_migrations,
            migrate_database,
        };
        use erpx_workflow_server::public::graph_approval::EnterArgs as ApprovalEnterArgs;
        use sqlx::Connection;
        use std::path::Path;
        use std::str::FromStr as _;
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options =
            sqlx::postgres::PgConnectOptions::from_str(&admin_url).expect("valid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert_eq!(admin_options.get_port(), 5432);
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("erpx_dev_rust_{token}");
        let mut admin = sqlx::postgres::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let run = async {
            let config =
                DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 4,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &migrations)
                .await
                .unwrap();
            let (run_scope, checkpoint) =
                persisted_seed_at_approval(&pool, "tenant-1", "run-1").await;
            let approval_scope = ApprovalScope::new("tenant-1", "run-1", "a", 0).unwrap();
            let pending_state = ApprovalState::enter(ApprovalEnterArgs {
                scope: approval_scope.clone(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &["pool-1"],
                requester_user_id: "requester-1",
                assignee_user_id: Some("assignee-1"),
                phase: "start",
                suspended_at: 100,
                expires_at: 10_000,
            })
            .unwrap();
            assert_eq!(pending_state.revision(), 0);
            {
                let mut tx = pool.raw().begin().await.unwrap();
                PgGraphApprovalStore::new()
                    .insert_pending(&mut *tx, &run_scope, &pending_state)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(pending_state.clone())
            );
            let mut authority = trusted("approver-1");
            authority.now = Some(10_000);
            let current = authority
                .current(&pending_state, "approver-1")
                .await
                .unwrap();
            assert!(current.can_decide);
            for now in [10_000, 10_001] {
                let mut tx = pool.raw().begin().await.unwrap();
                let result = authority
                    .decide_persisted(
                        &mut *tx,
                        &run_scope,
                        DecideArgs {
                            expected_revision: pending_state.revision(),
                            scope: &approval_scope,
                            decider: "approver-1",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k-expired",
                            now,
                        },
                    )
                    .await;
                tx.rollback().await.unwrap();
                assert_eq!(persisted_code(result), "GRAPH_APPROVAL_EXPIRED");
                assert_eq!(
                    persisted_load(&pool, &run_scope, "a", 0).await,
                    Some(pending_state.clone())
                );
            }
            let applied = {
                let mut tx = pool.raw().begin().await.unwrap();
                let decided = authority
                    .decide_persisted(
                        &mut *tx,
                        &run_scope,
                        DecideArgs {
                            expected_revision: pending_state.revision(),
                            scope: &approval_scope,
                            decider: "approver-1",
                            action: ApprovalDecision::Approve,
                            note: "",
                            key: "k1",
                            now: 150,
                        },
                    )
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                decided
            };
            assert_eq!(applied.status(), ApprovalStatus::Approved);
            assert_eq!(applied.revision(), 1);
            assert_eq!(applied.decided_by(), Some("approver-1"));
            assert_eq!(
                persisted_load(&pool, &run_scope, "a", 0).await,
                Some(applied)
            );
            pool.close().await;
        };
        run.await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
