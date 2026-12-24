use crate::agent_supplementary_menu::{ApprovedByScope, approved_for};
use crate::graph_approval::{ApprovedStepEvidence, TrustedAuthority};
use crate::pos_events::SettledSaleEvent;
use crate::vip_qualification::{PublishedVipRule, TrustedVipQualification};
use crate::vip_workspace_grants::PgVipWorkspaceGrants;
use erpx_agent_server::public::supplementary_menu::{PgSupplementaryMenu, SupplementaryMenuPorts};
use erpx_agent_server::public::workspace_revision::PgWorkspaceRevision;
use erpx_crm_server::public::vip_reward::{
    RewardAuthorizer, RewardError, RewardEvidence, RewardFuture, RewardGrant, grant_reward,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use erpx_workflow_server::public::graph_approval::{
    ApprovalDecision, ApprovalState, ApprovalStatus, named_authority,
};
use sqlx::{Connection, PgConnection};
use std::future::Future;
use std::pin::Pin;

pub(crate) type VipWorkspaceFuture<'a> =
    Pin<Box<dyn Future<Output = Result<VipWorkspaceGrants, RewardError>> + Send + 'a>>;

pub(crate) type VipQualificationFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<QualifiedVipRule>, RewardError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VipActor {
    pub(crate) user_id: String,
    pub(crate) company_id: String,
    pub(crate) branch_id: Option<String>,
    pub(crate) org_wide: bool,
}

impl VipActor {
    pub(crate) fn from_context(current: &AuthorizedWorkContext) -> Option<Self> {
        let selection = current.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        if assignment.revoked || assignment.company_id != workspace.company_id {
            return None;
        }
        let user_id = current.user_id().as_str().to_owned();
        let company_id = workspace.company_id.as_str().to_owned();
        if user_id.trim().is_empty() || company_id.trim().is_empty() {
            return None;
        }
        Some(Self {
            user_id,
            company_id,
            branch_id: workspace
                .branch_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            org_wide: assignment.scope_kind == WorkScopeKind::Holding,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct VipWorkspaceGrants {
    pub(crate) menu_granted: bool,
    pub(crate) record_granted: bool,
    pub(crate) field_granted: bool,
}

pub(crate) trait VipWorkspaceGrantPort: Send {
    fn grants<'a>(
        &'a mut self,
        actor: &'a VipActor,
        reward: &'a RewardGrant,
    ) -> VipWorkspaceFuture<'a>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualifiedVipRule {
    pub(crate) rule_id: String,
    pub(crate) rule_revision: i64,
}

pub(crate) trait VipRewardQualificationPort: Send {
    fn qualify<'a>(
        &'a mut self,
        actor: &'a VipActor,
        reward: &'a RewardGrant,
    ) -> VipQualificationFuture<'a>;
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

fn settled_matches(event: &SettledSaleEvent, reward: &RewardGrant) -> bool {
    !blank(&event.branch_id)
        && !blank(&event.number)
        && !blank(&event.business_date)
        && event.company_id == reward.company_id
        && event.branch_id == reward.branch_id
        && event.sale_id == reward.sale_id
        && event.party_id.as_deref() == Some(reward.party_id.as_str())
        && !blank(&reward.party_id)
        && event.currency == reward.currency
        && event.total_minor == reward.total_minor
        && event.version == reward.sale_version
}

fn settled_reload_matches(
    reloaded: &SettledSaleEvent,
    claimed: &SettledSaleEvent,
    reward: &RewardGrant,
) -> bool {
    reloaded == claimed && settled_matches(reloaded, reward)
}

fn approval_binds_reward(
    evidence: &ApprovedStepEvidence,
    reward: &RewardGrant,
    approval: &ApprovalState,
) -> bool {
    evidence.tenant_id == reward.company_id
        && evidence.run_id == reward.graph_run_id
        && evidence.approval_id == reward.approval_id
        && evidence.manager_id == reward.manager_id
        && evidence.node_id == approval.scope().node_id()
        && evidence.iteration == approval.scope().iteration()
        && evidence.revision == approval.revision()
        && approval.decided_at() == Some(evidence.decided_at)
}

#[cfg(test)]
fn manager_approved(actor: &VipActor, reward: &RewardGrant, approval: &ApprovalState) -> bool {
    let scope = approval.scope();
    approval.status() == ApprovalStatus::Approved
        && approval.revision() != 0
        && approval
            .decided_at()
            .is_some_and(|decided_at| decided_at < approval.expires_at())
        && approval.resume().is_ok()
        && approval.decision() == Some(ApprovalDecision::Approve)
        && approval.decided_by() == Some(reward.manager_id.as_str())
        && approval.decision_key() == Some(reward.approval_id.as_str())
        && scope.tenant_id() == reward.company_id
        && scope.run_id() == reward.graph_run_id
        && actor.user_id == reward.manager_id
        && named_authority(
            &reward.manager_id,
            approval.approver_user_id(),
            approval.approver_pool(),
            approval.requester_user_id(),
            approval.assignee_user_id(),
            approval.phase(),
        )
        .can_decide
}

#[cfg(test)]
pub(crate) struct VipRewardAuthorizer<W, Q>
where
    W: VipWorkspaceGrantPort,
    Q: VipRewardQualificationPort,
{
    actor: VipActor,
    settled: SettledSaleEvent,
    approval: ApprovalState,
    workspace: W,
    qualification: Q,
}

#[cfg(test)]
impl<W, Q> VipRewardAuthorizer<W, Q>
where
    W: VipWorkspaceGrantPort,
    Q: VipRewardQualificationPort,
{
    pub(crate) fn new(
        actor: VipActor,
        settled: SettledSaleEvent,
        approval: ApprovalState,
        workspace: W,
        qualification: Q,
    ) -> Self {
        Self {
            actor,
            settled,
            approval,
            workspace,
            qualification,
        }
    }
}

#[cfg(test)]
impl<W, Q> RewardAuthorizer for VipRewardAuthorizer<W, Q>
where
    W: VipWorkspaceGrantPort,
    Q: VipRewardQualificationPort,
{
    fn authorize<'a>(&'a mut self, reward: &'a RewardGrant) -> RewardFuture<'a, RewardEvidence> {
        Box::pin(async move {
            let company_matches = self.actor.company_id == reward.company_id;
            let settled_source = settled_matches(&self.settled, reward);
            let record_scope = !blank(&reward.branch_id)
                && self.settled.branch_id == reward.branch_id
                && (self.actor.org_wide
                    || self.actor.branch_id.as_deref() == Some(reward.branch_id.as_str()));
            let recipient_authorized = company_matches
                && self.settled.party_id.as_deref() == Some(reward.party_id.as_str())
                && !blank(&reward.party_id);
            let approved = manager_approved(&self.actor, reward, &self.approval);
            let actor_valid = !blank(&self.actor.user_id) && !blank(&self.actor.company_id);
            if reward.validate().is_err()
                || !actor_valid
                || !company_matches
                || !settled_source
                || !record_scope
                || !recipient_authorized
                || !approved
            {
                Ok(RewardEvidence {
                    grant: reward.clone(),
                    settled_source,
                    rule_qualifies: false,
                    recipient_authorized,
                    manager_approved: approved,
                    menu_granted: false,
                    record_granted: false,
                    field_granted: false,
                })
            } else {
                let workspace = self.workspace.grants(&self.actor, reward).await?;
                let qualification = self.qualification.qualify(&self.actor, reward).await?;
                Ok(RewardEvidence {
                    grant: reward.clone(),
                    settled_source,
                    rule_qualifies: qualification.is_some_and(|rule| {
                        rule.rule_id == reward.rule_id && rule.rule_revision == reward.rule_revision
                    }),
                    recipient_authorized,
                    manager_approved: approved,
                    menu_granted: workspace.menu_granted && company_matches,
                    record_granted: workspace.record_granted && company_matches && record_scope,
                    field_granted: workspace.field_granted && company_matches,
                })
            }
        })
    }
}

struct CheckedVipRewardAuthorizer {
    actor: VipActor,
    settled: SettledSaleEvent,
    evidence: ApprovedStepEvidence,
    approval: ApprovalState,
    expected: RewardGrant,
    grants: VipWorkspaceGrants,
    rule_qualifies: bool,
}

impl CheckedVipRewardAuthorizer {
    fn new(
        actor: VipActor,
        settled: SettledSaleEvent,
        evidence: ApprovedStepEvidence,
        approval: ApprovalState,
        expected: RewardGrant,
        grants: VipWorkspaceGrants,
        rule_qualifies: bool,
    ) -> Self {
        Self {
            actor,
            settled,
            evidence,
            approval,
            expected,
            grants,
            rule_qualifies,
        }
    }
}

impl RewardAuthorizer for CheckedVipRewardAuthorizer {
    fn authorize<'a>(&'a mut self, reward: &'a RewardGrant) -> RewardFuture<'a, RewardEvidence> {
        Box::pin(async move {
            let exact = reward == &self.expected;
            let company_matches = self.actor.company_id == reward.company_id;
            let settled_source = settled_matches(&self.settled, reward);
            let record_scope = !blank(&reward.branch_id)
                && self.settled.branch_id == reward.branch_id
                && (self.actor.org_wide
                    || self.actor.branch_id.as_deref() == Some(reward.branch_id.as_str()));
            let recipient_authorized = company_matches
                && self.settled.party_id.as_deref() == Some(reward.party_id.as_str())
                && !blank(&reward.party_id);
            let approved = approval_binds_reward(&self.evidence, reward, &self.approval);
            let bound = bind_actor_reward(&self.actor, reward).is_ok();
            if !exact
                || !bound
                || !settled_source
                || !record_scope
                || !recipient_authorized
                || !approved
            {
                Ok(RewardEvidence {
                    grant: reward.clone(),
                    settled_source,
                    rule_qualifies: false,
                    recipient_authorized,
                    manager_approved: approved,
                    menu_granted: false,
                    record_granted: false,
                    field_granted: false,
                })
            } else {
                Ok(RewardEvidence {
                    grant: reward.clone(),
                    settled_source,
                    rule_qualifies: self.rule_qualifies,
                    recipient_authorized,
                    manager_approved: approved,
                    menu_granted: self.grants.menu_granted && company_matches,
                    record_granted: self.grants.record_granted && company_matches && record_scope,
                    field_granted: self.grants.field_granted && company_matches,
                })
            }
        })
    }
}

#[cfg(test)]
pub(crate) async fn grant_vip_reward<W, Q>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    settled: SettledSaleEvent,
    approval: ApprovalState,
    workspace: W,
    qualification: Q,
    reward: &RewardGrant,
) -> Result<bool, RewardError>
where
    W: VipWorkspaceGrantPort,
    Q: VipRewardQualificationPort,
{
    let actor = VipActor::from_context(current).ok_or(RewardError::Denied)?;
    let mut authorizer =
        VipRewardAuthorizer::new(actor, settled, approval, workspace, qualification);
    grant_reward(connection, &mut authorizer, reward).await
}

fn reward_grants_error(error: PgTransactionError<RewardError>) -> RewardError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => RewardError::Unavailable,
    }
}

fn reward_tx_error(error: PgTransactionError<BusinessError>) -> RewardError {
    match error {
        PgTransactionError::Business(_) => RewardError::Denied,
        PgTransactionError::Persistence(_) => RewardError::Unavailable,
    }
}

fn bind_actor_reward(actor: &VipActor, reward: &RewardGrant) -> Result<(), RewardError> {
    reward.validate()?;
    if blank(&actor.user_id)
        || blank(&actor.company_id)
        || actor.company_id != reward.company_id
        || actor.user_id != reward.manager_id
    {
        return Err(RewardError::Denied);
    }
    Ok(())
}

async fn durable_exact_reward(
    connection: &mut PgConnection,
    reward: &RewardGrant,
) -> Result<bool, RewardError> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.crm_vip_reward_grants WHERE company_id=$1 \
         AND branch_id=$2 AND sale_id=$3 AND party_id=$4 AND rule_id=$5 AND graph_run_id=$6 \
         AND approval_id=$7 AND manager_id=$8 AND currency=$9 AND sale_version=$10 \
         AND rule_revision=$11 AND total_minor=$12)",
    )
    .bind(&reward.company_id)
    .bind(&reward.branch_id)
    .bind(&reward.sale_id)
    .bind(&reward.party_id)
    .bind(&reward.rule_id)
    .bind(&reward.graph_run_id)
    .bind(&reward.approval_id)
    .bind(&reward.manager_id)
    .bind(&reward.currency)
    .bind(reward.sale_version)
    .bind(reward.rule_revision)
    .bind(reward.total_minor)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| RewardError::Unavailable)
}

fn authorization_inputs(
    durable_replay: bool,
    fresh: Option<(VipWorkspaceGrants, bool)>,
) -> (VipWorkspaceGrants, bool) {
    if durable_replay {
        return (
            VipWorkspaceGrants {
                menu_granted: true,
                record_granted: true,
                field_granted: true,
            },
            true,
        );
    }
    fresh.unwrap_or((
        VipWorkspaceGrants {
            menu_granted: false,
            record_granted: false,
            field_granted: false,
        },
        false,
    ))
}

pub(crate) async fn grant_authorized_vip_reward(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    pool: DatabasePool,
    holding_slug: String,
    menu_id: String,
    workspace_id: String,
    approved: ApprovedByScope,
    rule_branch_id: Option<String>,
    rule_id: &str,
    currency: &str,
    min_total_minor: i64,
    settled: SettledSaleEvent,
    approval: ApprovalState,
    reward: &RewardGrant,
) -> Result<bool, RewardError> {
    let actor = VipActor::from_context(current).ok_or(RewardError::Denied)?;
    bind_actor_reward(&actor, reward)?;
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| RewardError::Denied)?;
    let company_id = actor.company_id.as_str();
    let approved_fields = approved_for(&approved, &holding_slug, company_id);
    let workspace = PgVipWorkspaceGrants::new(
        current,
        pool,
        holding_slug,
        menu_id.clone(),
        workspace_id.clone(),
        approved,
    );
    let mut tx: sqlx::Transaction<'_, sqlx::Postgres> = (&mut *connection)
        .begin()
        .await
        .map_err(|_| RewardError::Unavailable)?;
    let now: i64 =
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| RewardError::Unavailable)?;
    let evidence = TrustedAuthority::from_context(current)
        .approved_step_evidence(
            &approval,
            &reward.company_id,
            &reward.graph_run_id,
            &reward.approval_id,
            &reward.manager_id,
            now,
        )
        .map_err(|_| RewardError::Denied)?;
    if !approval_binds_reward(&evidence, reward, &approval) {
        return Err(RewardError::Denied);
    }
    let reloaded = crate::pos_effects::load_settled_sale(
        &mut *tx,
        &company,
        &reward.branch_id,
        &reward.sale_id,
    )
    .await
    .map_err(reward_tx_error)?;
    if !settled_reload_matches(&reloaded, &settled, reward) {
        return Err(RewardError::Denied);
    }
    let durable_replay = durable_exact_reward(&mut *tx, reward).await?;
    let fresh = if durable_replay {
        None
    } else {
        let document = {
            let mut revisions = PgWorkspaceRevision::new(&mut *tx);
            revisions
                .active_revision(company_id, &workspace_id)
                .await
                .map_err(reward_tx_error)?
                .map(|record| record.document)
        };
        let menu = {
            let mut menus = PgSupplementaryMenu::new(&mut *tx);
            menus
                .published(&menu_id, company_id)
                .await
                .map_err(reward_tx_error)?
        };
        let rule = PublishedVipRule::from_published_workspace(
            menu.as_ref(),
            document.as_ref(),
            &approved_fields,
            rule_branch_id,
            rule_id,
            currency,
            min_total_minor,
        )?;
        let grants = workspace
            .current_grants(&mut *tx, &actor, reward)
            .await
            .map_err(reward_grants_error)?;
        let mut qualification = TrustedVipQualification::new(rule, reloaded.clone());
        let qualified = qualification.qualify(&actor, reward).await?;
        Some((
            grants,
            qualified.is_some_and(|qualified| {
                qualified.rule_id == reward.rule_id && qualified.rule_revision == reward.rule_revision
            }),
        ))
    };
    let (grants, rule_qualifies) = authorization_inputs(durable_replay, fresh);
    let mut authorizer = CheckedVipRewardAuthorizer::new(
        actor,
        reloaded,
        evidence,
        approval,
        reward.clone(),
        grants,
        rule_qualifies,
    );
    let outcome = grant_reward(&mut *tx, &mut authorizer, reward).await;
    match outcome {
        Ok(inserted) => {
            tx.commit().await.map_err(|_| RewardError::Unavailable)?;
            Ok(inserted)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_workflow_server::public::graph::{
        EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind,
    };
    use erpx_workflow_server::public::graph_approval::{ApprovalDecideArgs, ApprovalScope};
    use erpx_workflow_server::public::graph_inbox::{EnterArgs, suspend};
    use erpx_workflow_server::public::graph_run::{CheckpointScope, CheckpointState, GraphPin};
    use std::task::{Context, Poll, Waker};

    struct FakeWorkspace {
        calls: usize,
    }

    impl VipWorkspaceGrantPort for FakeWorkspace {
        fn grants<'a>(
            &'a mut self,
            _actor: &'a VipActor,
            _reward: &'a RewardGrant,
        ) -> VipWorkspaceFuture<'a> {
            self.calls += 1;
            Box::pin(async move {
                Ok(VipWorkspaceGrants {
                    menu_granted: true,
                    record_granted: true,
                    field_granted: true,
                })
            })
        }
    }

    struct FakeQualification {
        rule: Option<QualifiedVipRule>,
        calls: usize,
    }

    impl VipRewardQualificationPort for FakeQualification {
        fn qualify<'a>(
            &'a mut self,
            _actor: &'a VipActor,
            _reward: &'a RewardGrant,
        ) -> VipQualificationFuture<'a> {
            self.calls += 1;
            let rule = self.rule.clone();
            Box::pin(async move { Ok(rule) })
        }
    }

    fn reward() -> RewardGrant {
        RewardGrant {
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            sale_id: "sale-1".to_owned(),
            party_id: "party-1".to_owned(),
            rule_id: "rule-1".to_owned(),
            graph_run_id: "graph-run-1".to_owned(),
            approval_id: "approval-1".to_owned(),
            manager_id: "manager-1".to_owned(),
            currency: "THB".to_owned(),
            sale_version: 1,
            rule_revision: 1,
            total_minor: 12_500,
        }
    }

    fn settled() -> SettledSaleEvent {
        SettledSaleEvent {
            sale_id: "sale-1".to_owned(),
            company_id: "company-1".to_owned(),
            number: "S-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            business_date: "2026-12-22".to_owned(),
            currency: "THB".to_owned(),
            total_minor: 12_500,
            party_id: Some("party-1".to_owned()),
            version: 1,
        }
    }

    fn actor() -> VipActor {
        VipActor {
            user_id: "manager-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            org_wide: false,
        }
    }

    fn suspended() -> ApprovalState {
        let document = GraphDocument::new(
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
        .unwrap();
        let scope = ApprovalScope::new("company-1", "graph-run-1", "a", 0).unwrap();
        let checkpoint_scope = CheckpointScope::new("company-1", "graph-run-1").unwrap();
        let pin = GraphPin::from_document("graph-1", 7, &document).unwrap();
        let waiting = CheckpointState::new(checkpoint_scope, pin, "a").unwrap();
        suspend(EnterArgs {
            scope,
            checkpoint: &waiting,
            approver_user_id: "manager-1",
            approver_pool: &[],
            requester_user_id: "cashier-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap()
    }

    fn approval() -> ApprovalState {
        let pending = suspended();
        let scope = ApprovalScope::new("company-1", "graph-run-1", "a", 0).unwrap();
        let revision = pending.revision() as u64;
        let authority = named_authority(
            "manager-1",
            pending.approver_user_id(),
            pending.approver_pool(),
            pending.requester_user_id(),
            pending.assignee_user_id(),
            pending.phase(),
        );
        pending
            .decide(ApprovalDecideArgs {
                expected_revision: revision,
                scope: &scope,
                decider_user_id: "manager-1",
                authority: &authority,
                action: ApprovalDecision::Approve,
                note: "",
                key: "approval-1",
                now: 150,
            })
            .unwrap()
    }

    fn authorizer(
        actor: VipActor,
        settled: SettledSaleEvent,
    ) -> VipRewardAuthorizer<FakeWorkspace, FakeQualification> {
        VipRewardAuthorizer::new(
            actor,
            settled,
            approval(),
            FakeWorkspace { calls: 0 },
            FakeQualification {
                rule: Some(QualifiedVipRule {
                    rule_id: "rule-1".to_owned(),
                    rule_revision: 1,
                }),
                calls: 0,
            },
        )
    }

    fn authorize(
        port: &mut VipRewardAuthorizer<FakeWorkspace, FakeQualification>,
        reward: &RewardGrant,
    ) -> RewardEvidence {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = port.authorize(reward);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(result) => result.expect("authorization resolves"),
            Poll::Pending => panic!("fixture future must be ready"),
        }
    }

    fn assert_no_calls(
        port: &mut VipRewardAuthorizer<FakeWorkspace, FakeQualification>,
        reward: &RewardGrant,
    ) {
        let evidence = authorize(port, reward);
        assert_eq!(evidence.require(reward), Err(RewardError::Denied));
        assert_eq!(port.workspace.calls, 0);
        assert_eq!(port.qualification.calls, 0);
    }

    #[test]
    fn cross_scope_inputs_never_reach_external_ports() {
        let reward = reward();
        let mut valid = authorizer(actor(), settled());
        assert_eq!(authorize(&mut valid, &reward).require(&reward), Ok(()));
        assert_eq!(valid.workspace.calls, 1);
        assert_eq!(valid.qualification.calls, 1);

        let mut foreign_tenant = actor();
        foreign_tenant.company_id = "company-2".to_owned();
        assert_no_calls(&mut authorizer(foreign_tenant, settled()), &reward);

        let mut foreign_branch = actor();
        foreign_branch.branch_id = Some("branch-2".to_owned());
        assert_no_calls(&mut authorizer(foreign_branch, settled()), &reward);

        let mut wrong_actor = actor();
        wrong_actor.user_id = "cashier-1".to_owned();
        assert_no_calls(&mut authorizer(wrong_actor, settled()), &reward);

        let mut altered_sale = settled();
        altered_sale.total_minor = 12_501;
        assert_no_calls(&mut authorizer(actor(), altered_sale), &reward);

        let mut altered_party = self::reward();
        altered_party.party_id = "party-2".to_owned();
        assert_no_calls(&mut authorizer(actor(), settled()), &altered_party);

        let mut foreign_run = self::reward();
        foreign_run.graph_run_id = "graph-run-2".to_owned();
        assert_no_calls(&mut authorizer(actor(), settled()), &foreign_run);

        let mut invalid = self::reward();
        invalid.total_minor = 0;
        assert_no_calls(&mut authorizer(actor(), settled()), &invalid);

        let mut pending = VipRewardAuthorizer::new(
            actor(),
            settled(),
            suspended(),
            FakeWorkspace { calls: 0 },
            FakeQualification {
                rule: Some(QualifiedVipRule {
                    rule_id: "rule-1".to_owned(),
                    rule_revision: 1,
                }),
                calls: 0,
            },
        );
        assert_no_calls(&mut pending, &reward);
    }

    #[test]
    fn complete_evidence_reresolves_ports_on_each_authorization() {
        let reward = reward();
        let mut port = authorizer(actor(), settled());
        let evidence = authorize(&mut port, &reward);
        assert_eq!(evidence.require(&reward), Ok(()));
        let again = authorize(&mut port, &reward);
        assert_eq!(again.require(&reward), Ok(()));
        assert_eq!(port.workspace.calls, 2);
        assert_eq!(port.qualification.calls, 2);
    }

    #[test]
    fn altered_actor_is_denied() {
        let reward = reward();
        let mut foreign = actor();
        foreign.user_id = "cashier-1".to_owned();
        let mut port = authorizer(foreign, settled());
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut other_company = actor();
        other_company.company_id = "company-2".to_owned();
        let mut port = authorizer(other_company, settled());
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.recipient_authorized);
        assert!(!evidence.menu_granted);
        assert!(!evidence.record_granted);
        assert!(!evidence.field_granted);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));
    }

    #[test]
    fn altered_recipient_is_denied() {
        let mut reward = reward();
        reward.party_id = "party-2".to_owned();
        let mut port = authorizer(actor(), settled());
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.settled_source);
        assert!(!evidence.recipient_authorized);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));
    }

    #[test]
    fn altered_amount_is_denied() {
        let mut reward = reward();
        reward.total_minor = 12_501;
        let mut port = authorizer(actor(), settled());
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.settled_source);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));
    }

    #[test]
    fn missing_branch_is_denied() {
        let reward = reward();
        let mut settled = settled();
        settled.branch_id = String::new();
        let mut port = authorizer(actor(), settled);
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.settled_source);
        assert!(!evidence.record_granted);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut foreign_branch = actor();
        foreign_branch.branch_id = Some("branch-2".to_owned());
        let mut port = authorizer(foreign_branch, self::settled());
        let evidence = authorize(&mut port, &reward);
        assert!(evidence.settled_source);
        assert!(!evidence.record_granted);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));
    }

    #[test]
    fn foreign_run_and_unqualified_rule_are_denied() {
        let mut reward = reward();
        reward.graph_run_id = "graph-run-2".to_owned();
        let mut port = authorizer(actor(), settled());
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let reward = self::reward();
        let mut port = authorizer(actor(), settled());
        port.qualification.rule = None;
        let evidence = authorize(&mut port, &reward);
        assert!(!evidence.rule_qualifies);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));
    }

    fn checked_authorizer(
        grants: VipWorkspaceGrants,
        rule_qualifies: bool,
    ) -> CheckedVipRewardAuthorizer {
        CheckedVipRewardAuthorizer::new(
            actor(),
            settled(),
            step_evidence(),
            approval(),
            reward(),
            grants,
            rule_qualifies,
        )
    }

    fn authorize_checked(
        port: &mut CheckedVipRewardAuthorizer,
        reward: &RewardGrant,
    ) -> RewardEvidence {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = port.authorize(reward);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(result) => result.expect("authorization resolves"),
            Poll::Pending => panic!("fixture future must be ready"),
        }
    }

    #[test]
    fn checked_authorizer_accepts_only_exact_reward_and_reauthorizes_on_replay() {
        let reward = reward();
        let all = VipWorkspaceGrants {
            menu_granted: true,
            record_granted: true,
            field_granted: true,
        };
        let mut port = checked_authorizer(all, true);
        assert_eq!(
            authorize_checked(&mut port, &reward).require(&reward),
            Ok(())
        );
        assert_eq!(
            authorize_checked(&mut port, &reward).require(&reward),
            Ok(())
        );

        let mut altered = self::reward();
        altered.rule_id = "rule-2".to_owned();
        let evidence = authorize_checked(&mut port, &altered);
        assert!(!evidence.rule_qualifies);
        assert!(!evidence.menu_granted);
        assert!(!evidence.record_granted);
        assert!(!evidence.field_granted);
        assert_eq!(evidence.require(&altered), Err(RewardError::Denied));

        let mut unqualified = checked_authorizer(all, false);
        let evidence = authorize_checked(&mut unqualified, &reward);
        assert!(!evidence.rule_qualifies);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut ungranted = checked_authorizer(
            VipWorkspaceGrants {
                menu_granted: false,
                record_granted: true,
                field_granted: true,
            },
            true,
        );
        let evidence = authorize_checked(&mut ungranted, &reward);
        assert!(!evidence.menu_granted);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut foreign_manager = checked_authorizer(all, true);
        foreign_manager.evidence.manager_id = "cashier-1".to_owned();
        let evidence = authorize_checked(&mut foreign_manager, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut foreign_approval = checked_authorizer(all, true);
        foreign_approval.evidence.approval_id = "approval-2".to_owned();
        let evidence = authorize_checked(&mut foreign_approval, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut foreign_run_evidence = checked_authorizer(all, true);
        foreign_run_evidence.evidence.run_id = "graph-run-2".to_owned();
        let evidence = authorize_checked(&mut foreign_run_evidence, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut foreign_tenant_evidence = checked_authorizer(all, true);
        foreign_tenant_evidence.evidence.tenant_id = "company-2".to_owned();
        let evidence = authorize_checked(&mut foreign_tenant_evidence, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut foreign_node_evidence = checked_authorizer(all, true);
        foreign_node_evidence.evidence.node_id = "b".to_owned();
        let evidence = authorize_checked(&mut foreign_node_evidence, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut stale_iteration_evidence = checked_authorizer(all, true);
        stale_iteration_evidence.evidence.iteration = 1;
        let evidence = authorize_checked(&mut stale_iteration_evidence, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut stale_revision_evidence = checked_authorizer(all, true);
        stale_revision_evidence.evidence.revision += 1;
        let evidence = authorize_checked(&mut stale_revision_evidence, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut stale_decided_evidence = checked_authorizer(all, true);
        stale_decided_evidence.evidence.decided_at += 1;
        let evidence = authorize_checked(&mut stale_decided_evidence, &reward);
        assert!(!evidence.manager_approved);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));
    }

    #[test]
    fn bound_actor_and_reward_pass_only_when_company_and_manager_match() {
        assert_eq!(bind_actor_reward(&actor(), &reward()), Ok(()));
        let mut other_company = actor();
        other_company.company_id = "company-2".to_owned();
        assert_eq!(
            bind_actor_reward(&other_company, &reward()),
            Err(RewardError::Denied)
        );
        let mut other_manager = actor();
        other_manager.user_id = "cashier-1".to_owned();
        assert_eq!(
            bind_actor_reward(&other_manager, &reward()),
            Err(RewardError::Denied)
        );
        let mut blank_actor = actor();
        blank_actor.user_id = " ".to_owned();
        assert_eq!(
            bind_actor_reward(&blank_actor, &reward()),
            Err(RewardError::Denied)
        );
        let mut invalid = reward();
        invalid.total_minor = 0;
        assert_eq!(
            bind_actor_reward(&actor(), &invalid),
            Err(RewardError::Invalid)
        );
    }

    #[test]
    fn durable_replay_bypasses_fresh_rule_but_stale_fresh_rule_is_denied() {
        let reward = reward();
        let all = VipWorkspaceGrants {
            menu_granted: true,
            record_granted: true,
            field_granted: true,
        };
        let (grants, rule_qualifies) = authorization_inputs(true, None);
        let mut replay = checked_authorizer(grants, rule_qualifies);
        assert_eq!(authorize_checked(&mut replay, &reward).require(&reward), Ok(()));

        let (grants, rule_qualifies) = authorization_inputs(false, Some((all, false)));
        let mut stale = checked_authorizer(grants, rule_qualifies);
        let evidence = authorize_checked(&mut stale, &reward);
        assert!(!evidence.rule_qualifies);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let (grants, rule_qualifies) = authorization_inputs(false, None);
        let mut missing = checked_authorizer(grants, rule_qualifies);
        let evidence = authorize_checked(&mut missing, &reward);
        assert!(!evidence.rule_qualifies);
        assert!(!evidence.menu_granted);
        assert_eq!(evidence.require(&reward), Err(RewardError::Denied));

        let mut altered = self::reward();
        altered.rule_revision = 2;
        let (grants, rule_qualifies) = authorization_inputs(true, None);
        let mut replay = checked_authorizer(grants, rule_qualifies);
        let evidence = authorize_checked(&mut replay, &altered);
        assert!(!evidence.rule_qualifies);
        assert_eq!(evidence.require(&altered), Err(RewardError::Denied));
    }

    fn step_evidence() -> ApprovedStepEvidence {
        let approval = approval();
        ApprovedStepEvidence {
            tenant_id: "company-1".to_owned(),
            run_id: "graph-run-1".to_owned(),
            node_id: "a".to_owned(),
            iteration: 0,
            approval_id: "approval-1".to_owned(),
            manager_id: "manager-1".to_owned(),
            decided_at: approval.decided_at().expect("approved fixture has a decision time"),
            revision: approval.revision(),
        }
    }

    #[test]
    fn approval_evidence_must_bind_exact_node_run_and_reward() {
        let reward = reward();
        let approval = approval();
        assert!(approval_binds_reward(&step_evidence(), &reward, &approval));
        for mutate in [
            (|e: &mut ApprovedStepEvidence| e.tenant_id = "company-2".to_owned())
                as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.run_id = "graph-run-2".to_owned())
                as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.approval_id = "approval-2".to_owned())
                as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.manager_id = "cashier-1".to_owned())
                as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.node_id = "b".to_owned())
                as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.iteration = 1) as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.revision += 1) as fn(&mut ApprovedStepEvidence),
            (|e: &mut ApprovedStepEvidence| e.decided_at += 1) as fn(&mut ApprovedStepEvidence),
        ] {
            let mut evidence = step_evidence();
            mutate(&mut evidence);
            assert!(!approval_binds_reward(&evidence, &reward, &approval));
        }
        let mut foreign_reward = self::reward();
        foreign_reward.graph_run_id = "graph-run-2".to_owned();
        assert!(!approval_binds_reward(
            &step_evidence(),
            &foreign_reward,
            &approval
        ));
    }

    #[test]
    fn reloaded_settled_must_match_claimed_and_reward() {
        let reward = reward();
        assert!(settled_reload_matches(&settled(), &settled(), &reward));
        let mut claimed = settled();
        claimed.total_minor = 12_501;
        assert!(!settled_reload_matches(&settled(), &claimed, &reward));
        let mut reloaded = settled();
        reloaded.party_id = Some("party-2".to_owned());
        assert!(!settled_reload_matches(&reloaded, &settled(), &reward));
        let mut foreign = self::reward();
        foreign.sale_id = "sale-2".to_owned();
        assert!(!settled_reload_matches(&settled(), &settled(), &foreign));
    }
}
