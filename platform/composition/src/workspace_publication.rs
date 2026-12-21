use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, MenuHumanDecision, MenuImpactLevel,
    MenuPublishGate, MenuPublishGateReason, MenuPublishOutcome, PgSupplementaryMenu,
    SupplementaryMenuPorts, permission_impact,
};
use erpx_agent_server::public::workspace_revision::{
    PgWorkspaceRevision, WorkspaceDecision, WorkspaceImpactAssessment, WorkspacePublishRequest,
    apply_decision, assess_workspace_revision,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;

use crate::agent_supplementary_menu::{
    ApprovedByScope, MENU_ORGANIZATION_APPROVE_PERMISSION, MENU_PUBLISH_PERMISSION, approved_for,
    sanitize,
};

const MAX_SAFE: i64 = 9_007_199_254_740_991;

const ACTOR_PERMISSION: &str = "SELECT EXISTS(SELECT 1 FROM assignments \
 WHERE company_id=$1 AND user_id=$2 AND revoked_at IS NULL AND scope_kind='holding' \
 AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(role,company_id,$3))";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedWorkspacePublisher {
    actor_id: String,
    company_id: String,
    holding_slug: String,
}

impl VerifiedWorkspacePublisher {
    pub fn actor_id(&self) -> &str {
        &self.actor_id
    }

    pub fn company_id(&self) -> &str {
        &self.company_id
    }

    pub fn holding_slug(&self) -> &str {
        &self.holding_slug
    }
}

pub type WorkspacePublicationAuthorityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<VerifiedWorkspacePublisher, BusinessError>> + Send + 'a>>;

pub trait WorkspacePublicationAuthorityPort {
    fn fresh_publisher<'a>(
        &'a mut self,
        now: i64,
    ) -> WorkspacePublicationAuthorityFuture<'a>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePublisherFacts {
    actor_id: String,
    company_id: String,
    assignment_company_id: String,
    holding_slug: String,
    revoked: bool,
    expires_at: i64,
}

pub struct TrustedWorkspacePublisher {
    facts: WorkspacePublisherFacts,
}

impl TrustedWorkspacePublisher {
    pub fn from_context(current: &AuthorizedWorkContext, holding_slug: String) -> Self {
        let selection = current.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        Self {
            facts: WorkspacePublisherFacts {
                actor_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                assignment_company_id: assignment.company_id.as_str().to_owned(),
                holding_slug,
                revoked: assignment.revoked,
                expires_at: current.expires_at(),
            },
        }
    }

    fn resolved(&self, now: i64) -> Result<VerifiedWorkspacePublisher, BusinessError> {
        if !bounded(&self.facts.actor_id)
            || !bounded(&self.facts.company_id)
            || !bounded(&self.facts.holding_slug)
        {
            return Err(invalid());
        }
        if self.facts.revoked
            || self.facts.assignment_company_id != self.facts.company_id
            || now >= self.facts.expires_at
        {
            return Err(forbidden());
        }
        Ok(VerifiedWorkspacePublisher {
            actor_id: self.facts.actor_id.clone(),
            company_id: self.facts.company_id.clone(),
            holding_slug: self.facts.holding_slug.clone(),
        })
    }
}

impl WorkspacePublicationAuthorityPort for TrustedWorkspacePublisher {
    fn fresh_publisher<'a>(
        &'a mut self,
        now: i64,
    ) -> WorkspacePublicationAuthorityFuture<'a> {
        Box::pin(async move { self.resolved(now) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePublicationCommand {
    pub workspace_id: String,
    pub candidate_version: i64,
    pub expected_pointer_version: i64,
    pub now: i64,
    pub rollback: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePublicationReceipt {
    pub company_id: String,
    pub workspace_id: String,
    pub menu_id: String,
    pub candidate_version: i64,
    pub candidate_hash: String,
    pub baseline_version: i64,
    pub baseline_hash: String,
    pub pointer_version: i64,
    pub actor_id: String,
}

pub struct WorkspacePublicationService {
    holdings: BTreeMap<String, DatabasePool>,
    approved: ApprovedByScope,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_PUBLICATION_UNAVAILABLE",
        "The workspace publication service is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_PUBLICATION_INPUT_INVALID",
        "Provide a bounded workspace publication request.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_PUBLICATION_NOT_AUTHORIZED",
        "The verified publisher is not authorized for this workspace company.",
    )
}

fn require_publisher_permission(granted: bool) -> Result<(), BusinessError> {
    if granted {
        Ok(())
    } else {
        Err(forbidden())
    }
}

fn require_not_author(actor_id: &str, created_by: &str) -> Result<(), BusinessError> {
    if actor_id.trim() == created_by.trim() {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_PUBLICATION_NOT_AUTHORIZED",
            "The author of a workspace revision cannot publish it.",
        ))
    } else {
        Ok(())
    }
}

fn stored_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_PUBLICATION_STORED_INVALID",
        "The stored workspace document revision is unavailable.",
    )
}

fn tx_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn bounded(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
}

fn validate(
    publisher: &VerifiedWorkspacePublisher,
    command: &WorkspacePublicationCommand,
) -> Result<(), BusinessError> {
    if !bounded(&publisher.actor_id)
        || !bounded(&publisher.company_id)
        || !bounded(&publisher.holding_slug)
        || !bounded(&command.workspace_id)
        || !(1..=MAX_SAFE).contains(&command.candidate_version)
        || !(0..=MAX_SAFE).contains(&command.expected_pointer_version)
        || !(1..=MAX_SAFE).contains(&command.now)
    {
        return Err(invalid());
    }
    Ok(())
}

fn pointer_matches(actual: Option<i64>, expected: i64) -> bool {
    actual.unwrap_or(0) == expected
}

fn impact_reapproval(assessment: &WorkspaceImpactAssessment) -> bool {
    assessment.requires_reapproval
        || assessment.diff.structural
        || assessment
            .menu
            .as_ref()
            .is_some_and(|menu| menu.assessment.requires_reapproval)
}

fn stale_approval() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PUBLICATION_STALE_APPROVAL",
        "Re-review the current workspace revision; the approval was made against an earlier revision.",
    )
}

fn reapproval_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PUBLICATION_REAPPROVAL_REQUIRED",
        "Nested data-binding, graph, or collection target changes require routed reapproval before publication.",
    )
}

fn require_impact_approval(
    assessment: &WorkspaceImpactAssessment,
    decision: &WorkspaceDecision,
    actor_id: &str,
) -> Result<(), BusinessError> {
    if !bounded(actor_id)
        || decision.actor_id.as_deref().map(str::trim) != Some(actor_id.trim())
    {
        return Err(stale_approval());
    }
    apply_decision(assessment, decision)?;
    if decision.widened_permissions != assessment.requires_reapproval {
        return Err(stale_approval());
    }
    if impact_reapproval(assessment) {
        if decision.decision != MenuHumanDecision::PublishApproved {
            return Err(stale_approval());
        }
        if assessment.routes.is_empty() {
            return Err(reapproval_required());
        }
    }
    Ok(())
}

fn require_menu_gate_approval(
    gate: Option<&MenuPublishGate>,
    published: &MenuDefinition,
    draft: &MenuDefinition,
    approver_roles: &BTreeSet<String>,
    organization_approver: bool,
) -> Result<(), BusinessError> {
    let current = permission_impact(published, draft)?.assessment;
    if current.impact.level == MenuImpactLevel::High {
        return Err(reapproval_required());
    }
    if !current.requires_reapproval && current.routes.is_empty() {
        return Ok(());
    }
    let gate = gate.ok_or_else(reapproval_required)?;
    if gate.decision == MenuHumanDecision::PublishDenied {
        return Err(forbidden());
    }
    if gate.decision != MenuHumanDecision::PublishApproved
        || gate.outcome != MenuPublishOutcome::Allowed
        || gate.reason != MenuPublishGateReason::ApprovedToPublish
        || !gate.has_publish_permission
    {
        return Err(reapproval_required());
    }
    if !gate
        .actor_id
        .as_deref()
        .is_some_and(|actor| bounded(actor))
    {
        return Err(stale_approval());
    }
    let recorded = &gate.assessment;
    if recorded.company_id != draft.company_id
        || recorded.menu_id != draft.id
        || recorded.draft_version != draft.version
        || recorded.published_version != published.version
        || gate.version_in_use != published.version
        || (!recorded.content_hash.is_empty() && recorded.content_hash != draft.content_hash())
    {
        return Err(stale_approval());
    }
    for route in &current.routes {
        match route.kind.as_str() {
            "organization" => {
                if !organization_approver {
                    return Err(forbidden());
                }
            }
            "role" => {
                let Some(role) = route.role.as_deref() else {
                    return Err(stale_approval());
                };
                if !approver_roles.contains(role) {
                    return Err(forbidden());
                }
            }
            _ => return Err(stale_approval()),
        }
    }
    Ok(())
}

impl WorkspacePublicationService {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        approved: ApprovedByScope,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            approved: sanitize(approved),
        }
    }

    pub async fn publish<P: WorkspacePublicationAuthorityPort>(
        &self,
        port: &mut P,
        command: &WorkspacePublicationCommand,
    ) -> Result<WorkspacePublicationReceipt, BusinessError> {
        let publisher = port.fresh_publisher(command.now).await?;
        validate(&publisher, command)?;
        let pool = self
            .holdings
            .get(publisher.holding_slug())
            .ok_or_else(unavailable)?
            .clone();
        let approved: BTreeSet<String> = approved_for(
            &self.approved,
            publisher.holding_slug(),
            publisher.company_id(),
        );
        let actor_id = publisher.actor_id().to_owned();
        let company_id = publisher.company_id().to_owned();
        let workspace_id = command.workspace_id.clone();
        let candidate_version = command.candidate_version;
        let expected_pointer_version = command.expected_pointer_version;
        let now = command.now;
        let rollback = command.rollback;
        PgUnitOfWork::new(pool)
            .run_once::<WorkspacePublicationReceipt, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    Box::pin(async move {
                        let permitted = sqlx::query_scalar::<_, bool>(ACTOR_PERMISSION)
                            .bind(company_id.as_str())
                            .bind(actor_id.as_str())
                            .bind(MENU_PUBLISH_PERMISSION)
                            .fetch_one(&mut *connection)
                            .await?;
                        require_publisher_permission(permitted)?;
                        let (candidate, created_by, pointer, baseline) = {
                            let mut revisions =
                                PgWorkspaceRevision::new(&mut *connection);
                            let candidate = revisions
                                .revision(&company_id, &workspace_id, candidate_version)
                                .await?
                                .ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "WORKSPACE_PUBLICATION_NOT_FOUND",
                                        "The workspace document revision does not exist in this scope.",
                                    )
                                })?;
                            let pointer = revisions.active(&company_id, &workspace_id).await?;
                            let baseline = match &pointer {
                                Some(pointer) => Some(
                                    revisions
                                        .revision(
                                            &company_id,
                                            &workspace_id,
                                            pointer.version,
                                        )
                                        .await?
                                        .ok_or_else(stored_invalid)?,
                                ),
                                None => None,
                            };
                            (
                                candidate.document,
                                candidate.created_by,
                                pointer,
                                baseline.map(|record| record.document),
                            )
                        };
                        if candidate.company_id != company_id
                            || candidate.id != workspace_id
                            || candidate.version != candidate_version
                        {
                            return Err(PgTransactionError::Business(stored_invalid()));
                        }
                        if candidate.state != MenuDefinitionState::Published {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Conflict,
                                "WORKSPACE_PUBLICATION_NOT_PUBLISHED",
                                "Publish only a published-state workspace document revision.",
                            )));
                        }
                        if !pointer_matches(
                            pointer.as_ref().map(|pointer| pointer.pointer_version),
                            expected_pointer_version,
                        ) {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Conflict,
                                "WORKSPACE_PUBLICATION_STALE_POINTER",
                                "The active workspace document pointer changed; reload it and retry.",
                            )));
                        }
                        let baseline_document = match (&pointer, &baseline) {
                            (Some(pointer), Some(baseline))
                                if pointer.company_id == baseline.company_id
                                    && pointer.workspace_id == baseline.id
                                    && pointer.menu_id == baseline.menu_id
                                    && pointer.version == baseline.version
                                    && baseline.state == MenuDefinitionState::Published =>
                            {
                                baseline.clone()
                            }
                            (None, None) => candidate.clone(),
                            _ => return Err(PgTransactionError::Business(stored_invalid())),
                        };
                        let fields = ApprovedFields::new(approved.iter().cloned());
                        if fields.len() != approved.len() {
                            return Err(PgTransactionError::Business(invalid()));
                        }
                        let (candidate_published, draft_menu, draft_gate, baseline_published) = {
                            let mut menus = PgSupplementaryMenu::new(&mut *connection);
                            let candidate_published = menus
                                .published(&candidate.menu_id, &company_id)
                                .await?
                                .ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "WORKSPACE_PUBLICATION_MENU_NOT_FOUND",
                                        "No published supplementary menu exists for this workspace document.",
                                    )
                                })?;
                            let pending_menu = menus
                                .pending_review(&candidate.menu_id, &company_id)
                                .await?;
                            let (draft_menu, draft_gate) = match pending_menu {
                                Some((definition, gate)) => {
                                    (definition, Some(gate))
                                }
                                None => (candidate_published.clone(), None),
                            };
                            let baseline_published =
                                if baseline_document.menu_id != candidate.menu_id {
                                    menus
                                        .published(&baseline_document.menu_id, &company_id)
                                        .await?
                                        .ok_or_else(|| {
                                            BusinessError::new(
                                                FailureKind::NotFound,
                                                "WORKSPACE_PUBLICATION_MENU_NOT_FOUND",
                                                "No published supplementary menu exists for the active workspace document.",
                                            )
                                        })?
                                } else {
                                    candidate_published.clone()
                                };
                            (
                                candidate_published,
                                draft_menu,
                                draft_gate,
                                baseline_published,
                            )
                        };
                        baseline_published.validate_approved(&fields)?;
                        draft_menu.validate_approved(&fields)?;
                        candidate_published.validate_approved(&fields)?;
                        baseline_document.validate_for_version(
                            &baseline_published,
                            &fields,
                            baseline_document.version,
                        )?;
                        candidate.validate_for_version(
                            &candidate_published,
                            &fields,
                            candidate.version,
                        )?;
                        require_not_author(&actor_id, &created_by)?;
                        let (menu_approver_roles, menu_organization_approver) =
                            match draft_gate
                                .as_ref()
                                .and_then(|gate| gate.actor_id.as_deref())
                                .filter(|approver| bounded(*approver))
                            {
                                Some(approver) => {
                                    let approver = approver.to_owned();
                                    let organization_approver =
                                        sqlx::query_scalar::<_, bool>(ACTOR_PERMISSION)
                                            .bind(company_id.as_str())
                                            .bind(approver.as_str())
                                            .bind(MENU_ORGANIZATION_APPROVE_PERMISSION)
                                            .fetch_one(&mut *connection)
                                            .await?;
                                    let mut approver_roles = BTreeSet::new();
                                    if let Ok(current) =
                                        permission_impact(&candidate_published, &draft_menu)
                                    {
                                        for route in &current.assessment.routes {
                                            if route.kind.as_str() != "role" {
                                                continue;
                                            }
                                            let Some(role) = route.role.as_deref() else {
                                                continue;
                                            };
                                            if approver_roles.contains(role) {
                                                continue;
                                            }
                                            let allowed =
                                                sqlx::query_scalar::<_, bool>(ACTOR_PERMISSION)
                                                    .bind(company_id.as_str())
                                                    .bind(approver.as_str())
                                                    .bind(role)
                                                    .fetch_one(&mut *connection)
                                                    .await?;
                                            if allowed {
                                                approver_roles.insert(role.to_owned());
                                            }
                                        }
                                    }
                                    (approver_roles, organization_approver)
                                }
                                None => (BTreeSet::new(), false),
                            };
                        require_menu_gate_approval(
                            draft_gate.as_ref(),
                            &candidate_published,
                            &draft_menu,
                            &menu_approver_roles,
                            menu_organization_approver,
                        )?;
                        let assessment = assess_workspace_revision(
                            &baseline_document,
                            &candidate,
                            &baseline_published,
                            &draft_menu,
                        )?;
                        let decision = assessment.decide(
                            MenuHumanDecision::PublishApproved,
                            Some(actor_id.clone()),
                        );
                        require_impact_approval(&assessment, &decision, &actor_id)?;
                        let request = WorkspacePublishRequest {
                            company_id: company_id.clone(),
                            workspace_id: workspace_id.clone(),
                            candidate_version,
                            expected_pointer_version,
                            decision,
                            approved_fields: approved,
                            actor_id: actor_id.clone(),
                            now,
                        };
                        let candidate_hash = candidate.content_hash();
                        let (applied, active) = {
                            let mut revisions =
                                PgWorkspaceRevision::new(&mut *connection);
                            let applied = if rollback {
                                revisions.rollback(&request).await?
                            } else {
                                revisions.publish(&request).await?
                            };
                            let active = revisions
                                .active(&company_id, &workspace_id)
                                .await?
                                .ok_or_else(stored_invalid)?;
                            let verified = revisions
                                .revision(&company_id, &workspace_id, active.version)
                                .await?
                                .ok_or_else(stored_invalid)?;
                            if active.company_id != company_id
                                || active.workspace_id != workspace_id
                                || active.menu_id != candidate.menu_id
                                || active.version != candidate_version
                                || active.pointer_version
                                    != expected_pointer_version.checked_add(1).unwrap_or(-1)
                                || verified.document.company_id != company_id
                                || verified.document.id != workspace_id
                                || verified.document.version != candidate_version
                                || verified.document.content_hash() != candidate_hash
                                || applied.assessment.candidate_hash != candidate_hash
                                || applied.assessment.baseline_hash
                                    != baseline_document.content_hash()
                            {
                                return Err(PgTransactionError::Business(stored_invalid()));
                            }
                            (applied, active)
                        };
                        Ok(WorkspacePublicationReceipt {
                            company_id,
                            workspace_id,
                            menu_id: candidate.menu_id,
                            candidate_version,
                            candidate_hash,
                            baseline_version: applied.assessment.baseline_version,
                            baseline_hash: applied.assessment.baseline_hash,
                            pointer_version: active.pointer_version,
                            actor_id,
                        })
                    })
                },
            )
            .await
            .map_err(tx_business)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::supplementary_menu::{
        MenuDefinition, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_agent_server::public::workspace_revision::{
        DocumentNode, PageDocument, WorkspaceDocument,
    };

    fn publisher() -> VerifiedWorkspacePublisher {
        VerifiedWorkspacePublisher {
            actor_id: "approver-1".to_owned(),
            company_id: "company".to_owned(),
            holding_slug: "acme".to_owned(),
        }
    }

    fn publisher_facts(
        actor_id: &str,
        company_id: &str,
        assignment_company_id: &str,
        revoked: bool,
        expires_at: i64,
    ) -> WorkspacePublisherFacts {
        WorkspacePublisherFacts {
            actor_id: actor_id.to_owned(),
            company_id: company_id.to_owned(),
            assignment_company_id: assignment_company_id.to_owned(),
            holding_slug: "acme".to_owned(),
            revoked,
            expires_at,
        }
    }

    fn trusted_port(facts: WorkspacePublisherFacts) -> TrustedWorkspacePublisher {
        TrustedWorkspacePublisher { facts }
    }

    fn command() -> WorkspacePublicationCommand {
        WorkspacePublicationCommand {
            workspace_id: "workspace-shift".to_owned(),
            candidate_version: 2,
            expected_pointer_version: 1,
            now: 1_700_000_100,
            rollback: false,
        }
    }

    #[test]
    fn valid_command_passes() {
        assert!(validate(&publisher(), &command()).is_ok());
    }

    #[test]
    fn empty_actor_is_rejected() {
        let mut publisher = publisher();
        publisher.actor_id = "  ".to_owned();
        assert_eq!(
            "WORKSPACE_PUBLICATION_INPUT_INVALID",
            validate(&publisher, &command()).unwrap_err().code
        );
    }

    #[test]
    fn control_character_company_is_rejected() {
        let mut publisher = publisher();
        publisher.company_id = "comp\u{1}any".to_owned();
        assert!(validate(&publisher, &command()).is_err());
    }

    #[test]
    fn non_advancing_candidate_version_is_rejected() {
        let mut command = command();
        command.candidate_version = 0;
        assert!(validate(&publisher(), &command).is_err());
    }

    #[test]
    fn negative_expected_pointer_version_is_rejected() {
        let mut command = command();
        command.expected_pointer_version = -1;
        assert!(validate(&publisher(), &command).is_err());
    }

    #[tokio::test]
    async fn trusted_port_resolves_server_derived_publisher() {
        let mut port = trusted_port(publisher_facts(
            "approver-1",
            "company",
            "company",
            false,
            1_700_000_200,
        ));
        let resolved = port.fresh_publisher(1_700_000_100).await.unwrap();
        assert_eq!(resolved.actor_id(), "approver-1");
        assert_eq!(resolved.company_id(), "company");
        assert_eq!(resolved.holding_slug(), "acme");
        assert!(validate(&resolved, &command()).is_ok());
    }

    #[tokio::test]
    async fn spoofed_publisher_with_foreign_assignment_company_is_rejected() {
        let mut port = trusted_port(publisher_facts(
            "approver-1",
            "company",
            "other-company",
            false,
            1_700_000_200,
        ));
        let error = port.fresh_publisher(1_700_000_100).await.unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn revoked_publisher_is_rejected_on_fresh_resolution() {
        let mut port = trusted_port(publisher_facts(
            "approver-1",
            "company",
            "company",
            true,
            1_700_000_200,
        ));
        let error = port.fresh_publisher(1_700_000_100).await.unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn expired_publisher_is_rejected_on_fresh_resolution() {
        let mut port = trusted_port(publisher_facts(
            "approver-1",
            "company",
            "company",
            false,
            1_700_000_100,
        ));
        let error = port.fresh_publisher(1_700_000_100).await.unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn ungranted_publisher_is_rejected() {
        assert_eq!(require_publisher_permission(true), Ok(()));
        let error = require_publisher_permission(false).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn spoofed_publisher_who_authored_the_revision_is_rejected() {
        assert_eq!(require_not_author("approver-1", "author-2"), Ok(()));
        let error = require_not_author("approver-1", "approver-1").unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_NOT_AUTHORIZED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn pointer_cas_matches_only_the_expected_version() {
        assert!(pointer_matches(None, 0));
        assert!(!pointer_matches(None, 1));
        assert!(pointer_matches(Some(2), 2));
        assert!(!pointer_matches(Some(2), 1));
    }

    #[test]
    fn empty_approved_evidence_stays_empty() {
        let mut approved = ApprovedByScope::new();
        approved.insert(
            ("acme".to_owned(), "company".to_owned()),
            BTreeSet::new(),
        );
        let service = WorkspacePublicationService::new([], approved);
        assert!(approved_for(&service.approved, "acme", "company").is_empty());
        assert!(approved_for(&service.approved, "acme", "other").is_empty());
    }

    fn menu(collection: &str, version: i64, state: MenuDefinitionState) -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version,
            state,
            storage: MenuStorageBinding {
                collection: collection.to_owned(),
            },
            fields: vec![
                MenuField {
                    name: "note".to_owned(),
                    label: "Note".to_owned(),
                    kind: MenuFieldKind::Text,
                    required: false,
                    validation: None,
                    default: None,
                    audience: vec!["managers".to_owned()],
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.note".to_owned(),
                },
                MenuField {
                    name: "hours".to_owned(),
                    label: "Hours".to_owned(),
                    kind: MenuFieldKind::Number,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.hours".to_owned(),
                },
            ],
        }
    }

    fn node(id: &str, component: &str) -> DocumentNode {
        DocumentNode {
            id: id.to_owned(),
            component: component.to_owned(),
            field: None,
            label: None,
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    fn field_node(id: &str, field: &str) -> DocumentNode {
        let mut value = node(id, "menu_field_value");
        value.field = Some(field.to_owned());
        value.label = Some("Note".to_owned());
        value
    }

    fn document(version: i64) -> WorkspaceDocument {
        let mut section = node("node-main", "section");
        section.children = vec![field_node("node-note", "note"), node("node-intro", "text")];
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version,
            state: MenuDefinitionState::Draft,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn fresh(assessment: &WorkspaceImpactAssessment) -> WorkspaceDecision {
        assessment.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        )
    }

    #[test]
    fn nested_collection_target_reuse_is_denied() {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let unchanged =
            assess_workspace_revision(&document(1), &document(2), &published, &published)
                .unwrap();
        let reused = unchanged.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        let retargeted = menu("ext_other_records", 2, MenuDefinitionState::Draft);
        let current =
            assess_workspace_revision(&document(1), &document(2), &published, &retargeted)
                .unwrap();
        assert!(
            current
                .menu
                .as_ref()
                .unwrap()
                .assessment
                .requires_reapproval
        );
        assert!(!current.requires_reapproval);
        assert!(current.routes.is_empty());
        assert_eq!(
            require_impact_approval(&current, &reused, "approver-1").unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        assert_eq!(
            require_impact_approval(&current, &fresh(&current), "approver-1")
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_REAPPROVAL_REQUIRED"
        );
    }

    #[test]
    fn nested_binding_reuse_is_denied_and_fresh_routed_approval_passes() {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let unchanged =
            assess_workspace_revision(&document(1), &document(2), &published, &published)
                .unwrap();
        let reused = unchanged.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field = Some("hours".to_owned());
        let current =
            assess_workspace_revision(&document(1), &candidate, &published, &published).unwrap();
        assert!(current.diff.structural);
        assert!(!current.routes.is_empty());
        assert_eq!(
            require_impact_approval(&current, &reused, "approver-1").unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        assert!(require_impact_approval(&current, &fresh(&current), "approver-1").is_ok());
    }

    #[test]
    fn presentation_only_fresh_approval_passes_without_reapproval() {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let mut candidate = document(2);
        candidate.title = "Shift boards".to_owned();
        let current =
            assess_workspace_revision(&document(1), &candidate, &published, &published).unwrap();
        assert!(!impact_reapproval(&current));
        assert!(require_impact_approval(&current, &fresh(&current), "approver-1").is_ok());
    }

    #[test]
    fn structural_only_keeps_authoritative_widened_flag_and_routed_approval() {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let unchanged =
            assess_workspace_revision(&document(1), &document(2), &published, &published)
                .unwrap();
        let reused = unchanged.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].route = "ext/shift-board".to_owned();
        let current =
            assess_workspace_revision(&document(1), &candidate, &published, &published).unwrap();
        assert!(current.diff.structural);
        assert!(!current.requires_reapproval);
        assert!(!current.routes.is_empty());
        assert!(impact_reapproval(&current));
        let decision = fresh(&current);
        assert!(!decision.widened_permissions);
        assert_eq!(decision.widened_permissions, current.requires_reapproval);
        assert_eq!(
            require_impact_approval(&current, &reused, "approver-1").unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged = fresh(&current);
        forged.widened_permissions = true;
        assert_eq!(
            require_impact_approval(&current, &forged, "approver-1").unwrap_err().code,
            "WORKSPACE_PUBLICATION_STALE_APPROVAL"
        );
        assert!(require_impact_approval(&current, &decision, "approver-1").is_ok());
    }

    #[test]
    fn permission_widened_requires_the_authoritative_widened_flag() {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let mut widened_menu = published.clone();
        widened_menu.version = 2;
        widened_menu.state = MenuDefinitionState::Draft;
        widened_menu.fields[0].audience.push("auditors".to_owned());
        let current = assess_workspace_revision(
            &document(1),
            &document(2),
            &published,
            &widened_menu,
        )
        .unwrap();
        assert!(current.requires_reapproval);
        assert!(!current.diff.structural);
        assert!(!current.routes.is_empty());
        let decision = fresh(&current);
        assert!(decision.widened_permissions);
        assert!(require_impact_approval(&current, &decision, "approver-1").is_ok());
        let mut forged = fresh(&current);
        forged.widened_permissions = false;
        assert_eq!(
            require_impact_approval(&current, &forged, "approver-1").unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn stale_workspace_approver_claim_is_denied() {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let current =
            assess_workspace_revision(&document(1), &document(2), &published, &published)
                .unwrap();
        let mut forged = fresh(&current);
        forged.actor_id = Some("author-2".to_owned());
        assert_eq!(
            require_impact_approval(&current, &forged, "approver-1").unwrap_err().code,
            "WORKSPACE_PUBLICATION_STALE_APPROVAL"
        );
        let mut anonymous = fresh(&current);
        anonymous.actor_id = None;
        assert_eq!(
            require_impact_approval(&current, &anonymous, "approver-1").unwrap_err().code,
            "WORKSPACE_PUBLICATION_STALE_APPROVAL"
        );
        assert!(require_impact_approval(&current, &fresh(&current), "approver-1").is_ok());
    }

    fn widened_pair() -> (MenuDefinition, MenuDefinition) {
        let published = menu("ext_shift_records", 1, MenuDefinitionState::Published);
        let mut draft = published.clone();
        draft.version = 2;
        draft.state = MenuDefinitionState::Draft;
        draft.fields[0].audience.push("auditors".to_owned());
        (published, draft)
    }

    fn menu_gate(
        published: &MenuDefinition,
        draft: &MenuDefinition,
        actor: Option<&str>,
    ) -> MenuPublishGate {
        let assessment = permission_impact(published, draft).unwrap().assessment;
        MenuPublishGate {
            assessment,
            decision: MenuHumanDecision::PublishApproved,
            actor_id: actor.map(str::to_owned),
            has_publish_permission: true,
            version_in_use: published.version,
            outcome: MenuPublishOutcome::Allowed,
            reason: MenuPublishGateReason::ApprovedToPublish,
        }
    }

    #[test]
    fn missing_or_unapproved_menu_gate_is_denied() {
        let (published, draft) = widened_pair();
        let roles = BTreeSet::from(["auditors".to_owned()]);
        assert_eq!(
            require_menu_gate_approval(None, &published, &draft, &roles, false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_REAPPROVAL_REQUIRED"
        );
        let mut pending = menu_gate(&published, &draft, Some("approver-1"));
        pending.decision = MenuHumanDecision::Pending;
        pending.outcome = MenuPublishOutcome::RequiresReview;
        pending.reason = MenuPublishGateReason::AwaitingDecision;
        assert_eq!(
            require_menu_gate_approval(Some(&pending), &published, &draft, &roles, false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_REAPPROVAL_REQUIRED"
        );
        let mut denied = menu_gate(&published, &draft, Some("approver-1"));
        denied.decision = MenuHumanDecision::PublishDenied;
        denied.outcome = MenuPublishOutcome::Denied;
        denied.reason = MenuPublishGateReason::PublishDenied;
        assert_eq!(
            require_menu_gate_approval(Some(&denied), &published, &draft, &roles, false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_NOT_AUTHORIZED"
        );
    }

    #[test]
    fn stale_menu_approver_claim_is_denied() {
        let (published, draft) = widened_pair();
        let roles = BTreeSet::from(["auditors".to_owned()]);
        let anonymous = menu_gate(&published, &draft, None);
        assert_eq!(
            require_menu_gate_approval(Some(&anonymous), &published, &draft, &roles, false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_STALE_APPROVAL"
        );
        let mut stale = menu_gate(&published, &draft, Some("approver-1"));
        stale.assessment.published_version = 99;
        assert_eq!(
            require_menu_gate_approval(Some(&stale), &published, &draft, &roles, false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_STALE_APPROVAL"
        );
        let mut retargeted = menu_gate(&published, &draft, Some("approver-1"));
        retargeted.assessment.content_hash = "stale-hash".to_owned();
        assert_eq!(
            require_menu_gate_approval(Some(&retargeted), &published, &draft, &roles, false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_STALE_APPROVAL"
        );
    }

    #[test]
    fn menu_gate_requires_actual_approver_roles_and_allows_unrouted() {
        let (published, draft) = widened_pair();
        let gate = menu_gate(&published, &draft, Some("approver-1"));
        assert_eq!(
            require_menu_gate_approval(Some(&gate), &published, &draft, &BTreeSet::new(), false)
                .unwrap_err()
                .code,
            "WORKSPACE_PUBLICATION_NOT_AUTHORIZED"
        );
        let roles = BTreeSet::from(["auditors".to_owned()]);
        assert!(require_menu_gate_approval(Some(&gate), &published, &draft, &roles, false).is_ok());
        assert!(require_menu_gate_approval(None, &published, &published, &BTreeSet::new(), false).is_ok());
    }
}
