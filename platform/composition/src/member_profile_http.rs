//! Composition for the native Organization member-profile save command HTTP
//! route. Account session, current IAM authority, the active holding membership
//! and the serializable Holding unit are resolved here; the owner crate owns the
//! planner and SQL. No business rules live in this module.
use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_organization_server::public::member_profile::{
    MemberProfileActor, MemberProfileCommandHttpBackend, MemberProfileCommandHttpFuture,
    MemberProfileCommandHttpResponse, MemberProfileCommandHttpTarget, MemberProfileCommandRepository,
    MemberProfileWriteResult, PgMemberProfileCommand, save_member_profile,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORGANIZATION_MEMBER_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_MEMBER_UNAVAILABLE",
        "The native member profile service is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_MEMBER_REQUEST_INVALID",
        "Use one bounded member profile command.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct MemberProfileSources;

impl HoldingWorkSourcePreparation for MemberProfileSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct MemberProfileConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl MemberProfileConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
}

pub struct MemberProfileService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: MemberProfileConfiguration,
    clock: Arc<C>,
}

fn authority_json(current: &AuthorizedWorkContext) -> String {
    let selected = current.selection();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": selected.workspace().company_id.as_str(),
        "assignmentId": selected.assignment().id.as_str(),
        "revision": selected.revision(),
    })
    .to_string()
}

async fn legacy_profile_replay(
    repository: &mut PgMemberProfileCommand<'_>,
    current: &AuthorizedWorkContext,
    body: &Value,
    key: &CommandKey,
) -> Result<Option<MemberProfileWriteResult>, Error> {
    use erpx_workflow_server::public::commands::{CommandJson, command_fingerprint};

    #[derive(serde::Serialize)]
    struct Link<'a> {
        label: &'a str,
        url: &'a str,
    }
    #[derive(serde::Serialize)]
    struct Input<'a> {
        bio: &'a str,
        links: Vec<Link<'a>>,
        version: i64,
    }
    repository.lock_command(key.as_str()).await?;
    let Some(receipt) = repository.receipt(key.as_str()).await? else {
        return Ok(None);
    };
    let actor = crate::finance_journal_actor::command_actor(current)?;
    // The historical Zod object emitted all three fields and both link fields
    // in schema order before Workflow hashed JSON.stringify for its receipt.
    let input = CommandJson::from_serializable(&Input {
        bio: body["bio"].as_str().ok_or_else(invalid)?,
        links: body["links"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|link| {
                Ok(Link {
                    label: link["label"].as_str().ok_or_else(invalid)?,
                    url: link["url"].as_str().ok_or_else(invalid)?,
                })
            })
            .collect::<Result<_, BusinessError>>()?,
        version: body["version"].as_i64().ok_or_else(invalid)?,
    })?;
    let fingerprint = command_fingerprint(
        &actor,
        "member.profile.update",
        actor.user_id.as_str(),
        &input,
    )?;
    if receipt.request_hash != fingerprint {
        return Ok(None);
    }
    let result = receipt.result.ok_or_else(unavailable)?;
    serde_json::from_value(result)
        .map(Some)
        .map_err(|_| unavailable().into())
}

impl<C: Clock + Send + Sync + 'static> MemberProfileService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: MemberProfileConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.configuration.company
    }

    fn access(public: bool) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            // Historical browser replay required current Holding membership.
            // Current native receipts and fresh writes still require records.read.
            permission: if public { "iam.self" } else { "records.read" }.into(),
            module: None,
            destination: "organization".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            Ok(request)
        }
    }

    pub async fn save<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        body: Value,
        key: CommandKey,
        public: bool,
    ) -> Result<MemberProfileCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(public),
                MemberProfileSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let body = body.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let authority = authority_json(current);
                        let actor = MemberProfileActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.clone(),
                            assignment_id: selected.assignment().id.as_str().to_owned(),
                            role: selected.assignment().role.as_str().to_owned(),
                            work_context: hex::encode(Sha256::digest(authority.as_bytes())),
                            authority_json: authority,
                            expires_at: current.expires_at(),
                        };
                        let now = clock.now();
                        let mut repository = PgMemberProfileCommand::new(connection, &actor);
                        let legacy = if public {
                            legacy_profile_replay(&mut repository, current, &body, &key).await?
                        } else { None };
                        let result = match legacy {
                            Some(result) => result,
                            None => {
                                current.require_permission("records.read")?;
                                save_member_profile(&actor, &body, &key, &mut repository, now).await?
                            }
                        };
                        drop(repository);
                        Ok(MemberProfileCommandHttpResponse {
                            data: serde_json::to_value(result).map_err(|_| unavailable())?,
                            context: serde_json::json!({
                                "userId": current.user_id().as_str(),
                                "companyId": workspace.company_id.as_str(),
                            }),
                        })
                    })
                },
            )
            .await
    }
}

pub struct MemberProfileBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<MemberProfileService<C>>,
}

impl<C: Clock + Send + Sync + 'static> MemberProfileBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<MemberProfileService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        public: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        if public {
            let selection = CapturedHoldingMutation::capture(headers, branch, department).resolve()?;
            return Ok((inbound.into_proof(), selection));
        }
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> MemberProfileCommandHttpBackend for MemberProfileBackend<C> {
    fn save<'a>(
        &'a self,
        request: erpx_organization_server::public::member_profile::MemberProfileCommandHttpRequest<
            'a,
        >,
    ) -> MemberProfileCommandHttpFuture<'a> {
        Box::pin(async move {
            use erpx_organization_server::public::member_profile::MemberProfileCommandHttpKind;
            let MemberProfileCommandHttpKind::Save = request.kind else {
                return Err(invalid());
            };
            let key = request.key.cloned().ok_or_else(invalid)?;
            let (proof, selection) = self.context(request.headers, request.public)?;
            self.service
                .save(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.body.clone(),
                    key,
                    request.public,
                )
                .await
                .map_err(business)
        })
    }
}

/// Build the owner router bound to a backend; the lead mounts the result.
pub fn member_profile_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn MemberProfileCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    erpx_organization_server::public::member_profile::member_profile_command_router(vec![
        MemberProfileCommandHttpTarget {
            host: host.into(),
            holding_slug: holding_slug.into(),
            origin: origin.into(),
            backend,
        },
    ])
}
