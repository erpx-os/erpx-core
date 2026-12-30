//! Native Ecommerce composition HTTP mount. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! storefront catalog, channel draft and review facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_ecommerce_server::public::catalog::{
    EcommerceActor, PgEcommerceCatalogRead, StorefrontCatalog, storefront_catalog,
};
use erpx_ecommerce_server::public::channel::{CreateChannel, PgEcommerceCommand, create_channel};
use erpx_ecommerce_server::public::ecommerce_http::{
    EcommerceCatalogHttpRequest, EcommerceChannelHttpRequest, EcommerceHttpBackend,
    EcommerceHttpFuture, EcommerceHttpResponse, EcommerceReviewHttpRequest,
};
use erpx_ecommerce_server::public::review::{
    ReviewAction, ReviewCommand, ReviewKind, review_ecommerce_record,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ECOMMERCE_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_UNAVAILABLE",
        "The Ecommerce workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct EcommerceSources;

impl HoldingWorkSourcePreparation for EcommerceSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct EcommerceConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl EcommerceConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }

    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }
}

pub(crate) fn ecommerce_actor(current: &AuthorizedWorkContext) -> Result<EcommerceActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(EcommerceActor {
        user_id: current.user_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

pub(crate) fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct CreateChannelInput {
    pub name: String,
    pub channel_type: String,
    pub configuration: Value,
    pub key: String,
}

pub struct ReviewInput {
    pub key: String,
    pub kind: ReviewKind,
    pub id: String,
    pub action: ReviewAction,
    pub expected_version: i64,
    pub reason: String,
}

pub struct EcommerceService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: EcommerceConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> EcommerceService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: EcommerceConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("ecommerce".into()),
            destination: "ecommerce".into(),
            api: true,
        }
    }

    fn read_input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    fn command_input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        }
    }

    pub async fn catalog<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<EcommerceHttpResponse, Error>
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
                self.read_input(input),
                Self::access(),
                EcommerceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgEcommerceCatalogRead::new(connection);
                        let catalog: StorefrontCatalog =
                            storefront_catalog(&actor, &mut repository, now)
                                .await
                                .map_err(business)?;
                        let data = serde_json::to_value(catalog).unwrap_or(Value::Null);
                        Ok(EcommerceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn create_channel<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        channel: CreateChannelInput,
    ) -> Result<EcommerceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let CreateChannelInput {
            name,
            channel_type,
            configuration,
            key,
        } = channel;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::access(),
                EcommerceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let name = name.clone();
                    let channel_type = channel_type.clone();
                    let configuration = configuration.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        actor.require_write(now)?;
                        let command_key = CommandKey::new(key.clone())?;
                        let command = CreateChannel {
                            key: command_key,
                            name,
                            channel_type,
                            configuration,
                        };
                        let mut repository = PgEcommerceCommand::new(connection);
                        let receipt = create_channel(&actor, &command, &mut repository, now)
                            .await
                            .map_err(business)?;
                        let data = receipt.to_wire();
                        Ok(EcommerceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn review<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        review: ReviewInput,
    ) -> Result<EcommerceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let ReviewInput {
            key,
            kind,
            id,
            action,
            expected_version,
            reason,
        } = review;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::access(),
                EcommerceSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let kind = kind;
                    let id = id.clone();
                    let action = action;
                    let expected_version = expected_version;
                    let reason = reason.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        actor.require_write(now)?;
                        actor.require_company_review()?;
                        let command_key = CommandKey::new(key.clone())?;
                        let record_id = RecordId::new(id.clone())?;
                        let command = ReviewCommand {
                            key: command_key,
                            kind,
                            id: record_id,
                            action,
                            expected_version,
                            reason,
                        };
                        let mut repository = PgEcommerceCommand::new(connection);
                        let receipt =
                            review_ecommerce_record(&actor, &command, &mut repository, now)
                                .await
                                .map_err(business)?;
                        let data = receipt.to_wire();
                        Ok(EcommerceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct EcommerceBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<EcommerceService<C>>,
}

impl<C: Clock + Send + Sync + 'static> EcommerceBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<EcommerceService<C>>,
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
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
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

fn authentication_probed<'c>(
    _: &'c mut PgConnection,
    _: &'c AuthorizedWorkContext,
) -> PgWorkFuture<'c, (), BusinessError> {
    Box::pin(async { Ok(()) })
}

impl<C: Clock + Send + Sync + 'static> EcommerceHttpBackend for EcommerceBackend<C> {
    fn catalog<'a>(
        &'a self,
        request: EcommerceCatalogHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .catalog(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }

    fn create_channel<'a>(
        &'a self,
        request: EcommerceChannelHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let name = request.name.to_owned();
            let channel_type = request.channel_type.to_owned();
            let configuration = request.configuration.clone();
            let key = request.key.to_owned();
            self.service
                .create_channel(
                    request.host,
                    proof,
                    move || Ok(selection),
                    CreateChannelInput {
                        name,
                        channel_type,
                        configuration,
                        key,
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn review<'a>(
        &'a self,
        request: EcommerceReviewHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let key = request.key.to_owned();
            let kind = request.kind;
            let id = request.id.to_owned();
            let action = request.action;
            let expected_version = request.expected_version;
            let reason = request.reason.to_owned();
            self.service
                .review(
                    request.host,
                    proof,
                    move || Ok(selection),
                    ReviewInput {
                        key,
                        kind,
                        id,
                        action,
                        expected_version,
                        reason,
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn authenticate<'a>(
        &'a self,
        request: EcommerceCatalogHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, ()> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            const PROBED: &'static str = "ECOMMERCE_AUTHENTICATION_PROBED";
            let probed = self
                .service
                .authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || {
                        Err::<HoldingWorkspaceRequest, BusinessError>(BusinessError::new(
                            FailureKind::Conflict,
                            PROBED,
                            "Authentication verified.",
                        ))
                    },
                    EcommerceService::<C>::access(),
                    EcommerceSources,
                    authentication_probed,
                )
                .await;
            match probed {
                Ok(()) => Ok(()),
                Err(PgTransactionError::Business(error)) if error.code == PROBED => Ok(()),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

// Retain the router constructor in feature-specific builds.
#[allow(dead_code)]
fn _router(
    targets: Vec<erpx_ecommerce_server::public::ecommerce_http::EcommerceHttpTarget>,
) -> Result<axum::Router, BusinessError> {
    erpx_ecommerce_server::public::ecommerce_http::ecommerce_router(targets)
}
