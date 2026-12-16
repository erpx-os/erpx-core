//! Real session-backed actor resolution for the document-page derivative
//! command (`SessionDocumentDerivativeActorResolver`).
//!
//! Composition binds this resolver with [`HoldingDerivativeIdentityPort`],
//! which runs the retained Identity selection through
//! `HoldingWorkAuthorizer::execute`: the canonical inbound parser
//! (`parse_inbound_account_request`) turns the exact Host/Cookie headers
//! into a `DeviceProof`, and the authorizer verifies the current session,
//! selected assignment and role inside its own transaction. The resolver
//! only extracts the sealed `AuthorizedWorkContext` facts and maps them to
//! the workflow `CommandActor`; it never fabricates authority or IAM —
//! `WorkAuthority` is the verified session/selection image and `iam` is
//! the Identity `CommandIamMetadata` snapshot. Any missing session fact
//! (cookie, company, slug, expired selection, zero revision) fails closed
//! before an actor exists.
use crate::adapters::document_derivative_backend::{
    DocumentDerivativeActorContext, DocumentDerivativeActorResolver,
};
use crate::adapters::document_derivative_http::DerivativeHttpFuture;
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, CommandIamMetadata, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::{HoldingWorkspaceRequest, WorkScopeKind};
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue, header};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandField, CommandJson, WorkAuthority,
};
use sqlx::PgConnection;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DOCUMENT_ACTOR_UNAVAILABLE",
        "The native document writer is unavailable.",
    )
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to prepare document pages.",
    )
}

fn context_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DOCUMENT_ACTOR_CONTEXT_MISMATCH",
        "The document actor does not match the request context.",
    )
}

/// Owned Identity facts verified inside the authorizer unit. This is the
/// only input to `CommandActor` construction; nothing here is derived
/// from request headers.
#[derive(Clone, Debug)]
pub struct DerivativeIdentityFacts {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub scope_kind: WorkScopeKind,
    pub scope_node_id: Option<String>,
    pub iam: CommandIamMetadata,
}

fn facts_from_context(actor: &AuthorizedWorkContext) -> DerivativeIdentityFacts {
    let selection = actor.selection();
    let assignment = selection.assignment();
    let workspace = selection.workspace();
    DerivativeIdentityFacts {
        user_id: actor.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        session_id: actor.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
        scope_kind: assignment.scope_kind,
        scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        iam: actor.command_iam_metadata().clone(),
    }
}

fn iam_json(metadata: &CommandIamMetadata) -> Result<CommandJson, BusinessError> {
    let opt = |value: Option<i64>| serde_json::json!(value);
    CommandJson::from_serializable(&serde_json::json!({
        "personUserIds": metadata.person_user_ids.iter().map(|id| id.as_str()).collect::<Vec<_>>(),
        "emergencyUntil": opt(metadata.emergency_until),
        "roleRevision": metadata.role_revision,
        "identityVersion": metadata.identity_version,
        "permissions": metadata.permissions,
        "hrAppointmentVersion": opt(metadata.hr_appointment_version),
        "grantablePermissions": metadata.grantable_permissions,
        "principalId": metadata.principal_id,
        "personId": metadata.person_id.as_ref().map(|id| id.as_str()),
        "freshUntil": opt(metadata.fresh_until),
    }))
    .map_err(|_| unavailable())
}

fn scope_kind_name(kind: WorkScopeKind) -> &'static str {
    match kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    }
}

/// Map verified Identity facts to the workflow command actor. Fails
/// closed on any empty/zero fact instead of inventing a default.
pub fn command_actor_from_facts(
    facts: &DerivativeIdentityFacts,
) -> Result<CommandActor, BusinessError> {
    if facts.user_id.is_empty()
        || facts.assignment_id.is_empty()
        || facts.company_id.is_empty()
        || facts.session_id.is_empty()
        || facts.revision < 1
        || facts.assignment_version < 1
    {
        return Err(unavailable());
    }
    let actor = CommandActor {
        user_id: UserId::new(facts.user_id.clone())?,
        assignment_id: AssignmentId::new(facts.assignment_id.clone())?,
        role: facts.role.clone(),
        company_id: CompanyId::new(facts.company_id.clone())?,
        branch_id: facts
            .branch_id
            .clone()
            .map_or(CommandField::Null, CommandField::Value),
        department_id: facts
            .department_id
            .clone()
            .map_or(CommandField::Null, CommandField::Value),
        authority: CommandField::Value(WorkAuthority {
            session_id: facts.session_id.clone(),
            revision: facts.revision,
            assignment_version: facts.assignment_version,
        }),
        iam: CommandField::Value(iam_json(&facts.iam)?),
        assignment_scope_kind: scope_kind_name(facts.scope_kind).to_owned(),
        assignment_scope_node_id: facts.scope_node_id.clone(),
    };
    actor.validate().map_err(|_| unavailable())?;
    Ok(actor)
}

/// Identity selection request built only from validated bridge facts.
pub struct DerivativeIdentityRequest<'a> {
    pub host: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub cookie: &'a str,
}

/// The Identity port composition binds to the resolver. The production
/// implementation is [`HoldingDerivativeIdentityPort`]; tests may use a
/// fake returning fixed facts.
pub trait DerivativeIdentityPort: Send + Sync {
    fn resolve_facts<'a>(
        &'a self,
        request: DerivativeIdentityRequest<'a>,
    ) -> DerivativeHttpFuture<'a, DerivativeIdentityFacts>;
}

/// Session-backed resolver: validates the bridge context, delegates the
/// session proof to the Identity port, binder-checks the verified facts
/// against the context claims, then maps facts to `CommandActor`.
pub struct SessionDocumentDerivativeActorResolver<P: DerivativeIdentityPort> {
    port: Arc<P>,
    holding_slug: String,
}

impl<P: DerivativeIdentityPort> SessionDocumentDerivativeActorResolver<P> {
    pub fn new(port: Arc<P>, holding_slug: impl Into<String>) -> Self {
        Self {
            port,
            holding_slug: holding_slug.into(),
        }
    }
}

impl<P: DerivativeIdentityPort> DocumentDerivativeActorResolver
    for SessionDocumentDerivativeActorResolver<P>
{
    fn resolve<'a>(
        &'a self,
        context: DocumentDerivativeActorContext<'a>,
    ) -> DerivativeHttpFuture<'a, CommandActor> {
        Box::pin(async move {
            if context.holding_slug != self.holding_slug {
                return Err(unavailable());
            }
            let cookie = context
                .cookie
                .filter(|value| !value.is_empty() && value.len() <= 8192)
                .ok_or_else(sign_in_required)?;
            let company_id = context.company_id.filter(|value| !value.is_empty());
            let Some(company_id) = company_id else {
                return Err(unavailable());
            };
            let facts = self
                .port
                .resolve_facts(DerivativeIdentityRequest {
                    host: context.host,
                    company_id,
                    branch_id: context.branch_id,
                    department_id: context.department_id,
                    cookie,
                })
                .await?;
            let mismatch = |expected: Option<&str>, actual: &str| {
                expected.is_some_and(|value| value != actual)
            };
            if facts.company_id != company_id
                || mismatch(context.user_id, &facts.user_id)
                || mismatch(context.assignment_id, &facts.assignment_id)
            {
                return Err(context_mismatch());
            }
            command_actor_from_facts(&facts)
        })
    }
}

/// Production Identity port over `HoldingWorkAuthorizer`. The branch and
/// department bridge header values are passed as workspace slugs (the
/// retained Identity request shape); a value that is not the selected
/// workspace slug fails closed inside the authorizer unit.
pub struct HoldingDerivativeIdentityPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: AccountPolicy,
}

impl HoldingDerivativeIdentityPort {
    pub fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: AccountPolicy) -> Self {
        Self { authorizer, policy }
    }
}

impl DerivativeIdentityPort for HoldingDerivativeIdentityPort {
    fn resolve_facts<'a>(
        &'a self,
        request: DerivativeIdentityRequest<'a>,
    ) -> DerivativeHttpFuture<'a, DerivativeIdentityFacts> {
        Box::pin(async move {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::HOST,
                HeaderValue::from_str(request.host).map_err(|_| unavailable())?,
            );
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(request.cookie).map_err(|_| sign_in_required())?,
            );
            let parsed = parse_inbound_account_request(&self.policy, &headers)?;
            if !matches!(parsed.audience(), RequestAudience::Holding { .. }) {
                return Err(sign_in_required());
            }
            let proof = parsed.into_proof();
            let workspace = HoldingWorkspaceRequest {
                company_id: CompanyId::new(request.company_id.to_owned())?,
                branch_slug: request.branch_id.map(str::to_owned),
                department_slug: request.department_id.map(str::to_owned),
                expected: None,
                mutation: false,
            };
            let access = WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::SelectedAssignment,
                module: None,
                destination:
                    "/api/v1/holdings/{holding_slug}/attachments/{attachment_id}/derivatives"
                        .to_owned(),
                api: true,
            };
            self.authorizer
                .execute(
                    request.host,
                    proof,
                    workspace,
                    access,
                    |_connection: &mut PgConnection, actor: &AuthorizedWorkContext| {
                        let facts = facts_from_context(actor);
                        Box::pin(async move { Ok(facts) })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(e) => e,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata() -> CommandIamMetadata {
        CommandIamMetadata {
            person_user_ids: vec![UserId::new("user-1").unwrap()],
            emergency_until: None,
            role_revision: 4,
            identity_version: 7,
            permissions: vec!["expense.pay".to_owned()],
            hr_appointment_version: None,
            grantable_permissions: vec![],
            principal_id: "local:user-1".to_owned(),
            person_id: None,
            fresh_until: None,
        }
    }

    fn facts() -> DerivativeIdentityFacts {
        DerivativeIdentityFacts {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "employee".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: None,
            department_id: None,
            session_id: "session-1".to_owned(),
            revision: 3,
            assignment_version: 2,
            scope_kind: WorkScopeKind::Holding,
            scope_node_id: None,
            iam: metadata(),
        }
    }

    struct FixedPort(DerivativeIdentityFacts);
    impl DerivativeIdentityPort for FixedPort {
        fn resolve_facts<'a>(
            &'a self,
            _request: DerivativeIdentityRequest<'a>,
        ) -> DerivativeHttpFuture<'a, DerivativeIdentityFacts> {
            let facts = self.0.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn context<'a>() -> DocumentDerivativeActorContext<'a> {
        DocumentDerivativeActorContext {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: Some("co-1"),
            user_id: Some("user-1"),
            assignment_id: Some("assignment-1"),
            branch_id: None,
            department_id: None,
            cookie: Some("__Host-erpx-product=session-1"),
        }
    }

    #[test]
    fn command_actor_carries_only_verified_facts() {
        let actor = command_actor_from_facts(&facts()).unwrap();
        assert_eq!(actor.user_id.as_str(), "user-1");
        assert_eq!(actor.company_id.as_str(), "co-1");
        assert_eq!(actor.assignment_id.as_str(), "assignment-1");
        assert_eq!(actor.role, "employee");
        assert_eq!(actor.branch_id, CommandField::Null);
        assert_eq!(actor.assignment_scope_kind, "holding");
        match &actor.authority {
            CommandField::Value(authority) => {
                assert_eq!(authority.session_id, "session-1");
                assert_eq!(authority.revision, 3);
                assert_eq!(authority.assignment_version, 2);
            }
            other => panic!("expected verified authority, got {other:?}"),
        }
        let CommandField::Value(iam) = &actor.iam else {
            panic!("expected verified iam")
        };
        let permissions = iam.property("permissions").unwrap().unwrap();
        assert!(
            permissions
                .array_elements()
                .unwrap()
                .unwrap()
                .iter()
                .any(|item| item.string_utf8_storage().ok().flatten().as_deref()
                    == Some("expense.pay"))
        );
        let role_revision = iam.property("roleRevision").unwrap().unwrap();
        assert_eq!(role_revision.as_str(), "4");
    }

    #[test]
    fn missing_or_zero_facts_fail_closed() {
        for mutate in [
            |f: &mut DerivativeIdentityFacts| f.session_id.clear(),
            |f: &mut DerivativeIdentityFacts| f.revision = 0,
            |f: &mut DerivativeIdentityFacts| f.assignment_version = 0,
            |f: &mut DerivativeIdentityFacts| f.user_id.clear(),
            |f: &mut DerivativeIdentityFacts| f.role.clear(),
        ] {
            let mut broken = facts();
            mutate(&mut broken);
            let error = command_actor_from_facts(&broken).unwrap_err();
            assert_eq!(error.code, "DOCUMENT_ACTOR_UNAVAILABLE");
        }
    }

    #[tokio::test]
    async fn resolver_requires_cookie_company_and_slug() {
        let resolver =
            SessionDocumentDerivativeActorResolver::new(Arc::new(FixedPort(facts())), "acme");
        let mut missing_cookie = context();
        missing_cookie.cookie = None;
        assert_eq!(
            resolver.resolve(missing_cookie).await.unwrap_err().code,
            "SIGN_IN_REQUIRED"
        );
        let mut missing_company = context();
        missing_company.company_id = None;
        assert_eq!(
            resolver.resolve(missing_company).await.unwrap_err().code,
            "DOCUMENT_ACTOR_UNAVAILABLE"
        );
        let mut wrong_slug = context();
        wrong_slug.holding_slug = "other";
        assert_eq!(
            resolver.resolve(wrong_slug).await.unwrap_err().code,
            "DOCUMENT_ACTOR_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn resolver_maps_port_facts_and_rejects_context_mismatch() {
        let resolver =
            SessionDocumentDerivativeActorResolver::new(Arc::new(FixedPort(facts())), "acme");
        let actor = resolver.resolve(context()).await.unwrap();
        assert_eq!(actor.user_id.as_str(), "user-1");
        let mut forged = context();
        forged.user_id = Some("someone-else");
        let error = resolver.resolve(forged).await.unwrap_err();
        assert_eq!(error.code, "DOCUMENT_ACTOR_CONTEXT_MISMATCH");
    }

    #[test]
    fn scoped_facts_map_to_branch_scope_fields() {
        let mut scoped = facts();
        scoped.branch_id = Some("branch-1".to_owned());
        scoped.scope_kind = WorkScopeKind::Branch;
        scoped.scope_node_id = Some("branch-1".to_owned());
        let actor = command_actor_from_facts(&scoped).unwrap();
        assert_eq!(actor.branch_id, CommandField::Value("branch-1".to_owned()));
        assert_eq!(actor.assignment_scope_kind, "branch");
        assert_eq!(actor.assignment_scope_node_id.as_deref(), Some("branch-1"));
    }
}
