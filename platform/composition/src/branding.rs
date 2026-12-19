//! Native Branding composition.
//!
//! The HTTP transport supplies only a bounded body and idempotency key. Current
//! Account/Holding authority, Branding policy, serializable snapshots, receipts,
//! audit and outbox remain in this composition unit.
use crate::brand_identity::{BrandSources, brand_actor};
use crate::business_http::BusinessScopeSlugs;
use erpx_brand_server::public::branding::{
    BrandPresentationContext, PgBranding, attach_brand_media, list_brand_profiles,
    read_brand_profile_evidence, read_branding_workspace, read_storefront_app_brand,
    resolve_document_brand, resolve_record_branch, resolve_workspace_brand, update_brand_profile,
    update_storefront,
};
use erpx_brand_server::public::branding_http::{
    BrandingBrowserRequest, BrandingHttpBackend, BrandingHttpCommandRequest, BrandingHttpFuture,
    BrandingHttpReadRequest, BrandingHttpTarget, BrandingPresentationHttpRequest,
    BrandingPresentationReadKind, branding_http_router, internal_error,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, holding_mutation_request, parse_inbound_account_request,
    },
    effective_authority::{HoldingWorkAuthorizer, WorkAuthorizationRequest},
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRANDING_UNAVAILABLE",
        "Branding is unavailable.",
    )
}
fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "BRANDING_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}
fn request_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "BRANDING_REQUEST_INVALID",
        "Use one bounded Branding command.",
    )
}
fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Reproduce the retained `encodeURIComponent` calls in `workspaceBase`.
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Reproduce `workspaceBase(publicScope(actor))` from the selected scope so the
/// legacy attachment URLs stay `/api/v1{base}/attachments/{id}/content`.
fn workspace_api_base(
    holding_slug: &str,
    branch_slug: Option<&str>,
    department_slug: Option<&str>,
) -> String {
    let holding = format!("/holdings/{}", encode_uri_component(holding_slug));
    let base = match (branch_slug, department_slug) {
        (_, Some(department)) => {
            let branch = branch_slug
                .map(|branch| format!("/branches/{}", encode_uri_component(branch)))
                .unwrap_or_default();
            format!(
                "{holding}{branch}/departments/{}",
                encode_uri_component(department)
            )
        }
        (Some(branch), None) => format!("{holding}/branches/{}", encode_uri_component(branch)),
        (None, None) => holding,
    };
    format!("/api/v1{base}")
}

/// `attachmentsV2Readable()` from the Files owner feature flags: approved v2
/// media is readable when the platform is enabled, and the emergency rollback
/// keeps immutable evidence readable. The Brand owner renders the legacy
/// attachment URL only outside this state.
fn attachments_readable() -> bool {
    erpx_files_server::public::attachment_features::attachments_v2_readable()
}

#[derive(Clone)]
pub struct BrandingConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl BrandingConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }
    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

pub struct BrandingService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: BrandingConfiguration,
    clock: Arc<C>,
}

pub struct BrandingPresentationRead {
    pub holding_slug: String,
    pub holding_name: String,
    pub kind: BrandingPresentationReadKind,
    pub branch_id: Option<String>,
    pub requested_mode: Option<String>,
    pub record_kind: Option<String>,
    pub record_id: Option<String>,
}

impl<C: Clock + Send + Sync + 'static> BrandingService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: BrandingConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }
    fn access(write: bool) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: if write {
                "organization.manage".into()
            } else {
                "records.read".into()
            },
            module: Some("brand".into()),
            destination: "administration/brand".into(),
            api: true,
        }
    }
    pub async fn read(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
    ) -> Result<Value, Error> {
        self.read_selected(host, proof, move || Ok(input)).await
    }

    async fn read_selected(
        &self,
        host: &str,
        proof: DeviceProof,
        input: impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    ) -> Result<Value, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(false),
                BrandSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let actor = brand_actor(current)?;
                        let mut ports = PgBranding::new(connection, &actor, clock.now().get());
                        let workspace = read_branding_workspace(&mut ports).await?;
                        serde_json::to_value(workspace)
                            .map_err(|_| PgTransactionError::Business(unavailable()))
                    })
                },
            )
            .await
    }
    /// Retained Brand presentation read. The current Holding/Company authority,
    /// the legacy attachment readability and the workspace API base are resolved
    /// on this same unit; the owner renders the projection the switched consumers
    /// previously read from TypeScript SQL.
    pub async fn presentation(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
        read: BrandingPresentationRead,
    ) -> Result<Value, Error> {
        let BrandingPresentationRead {
            holding_slug,
            holding_name,
            kind,
            branch_id,
            requested_mode,
            record_kind,
            record_id,
        } = read;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let mut access = Self::access(false);
        if kind == BrandingPresentationReadKind::Workspace {
            // Every selected workspace uses its Holding/Branch branding in the shell.
            access.module = None;
        }
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || Ok(input),
                access,
                BrandSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let holding_slug = holding_slug.clone();
                    let holding_name = holding_name.clone();
                    let branch_id = branch_id.clone();
                    let requested_mode = requested_mode.clone();
                    let record_kind = record_kind.clone();
                    let record_id = record_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let actor = brand_actor(current)?;
                        let workspace = current.selection().workspace();
                        let context = BrandPresentationContext::new(
                            &holding_name,
                            &holding_slug,
                            &workspace_api_base(
                                &holding_slug,
                                workspace.branch_slug.as_deref(),
                                workspace.department_slug.as_deref(),
                            ),
                            attachments_readable(),
                        )?;
                        let mut ports = PgBranding::new(connection, &actor, clock.now().get());
                        let data = match kind {
                            BrandingPresentationReadKind::Workspace => serde_json::to_value(
                                resolve_workspace_brand(&mut ports, &context).await?,
                            ),
                            BrandingPresentationReadKind::Document => serde_json::to_value(
                                resolve_document_brand(
                                    &mut ports,
                                    &context,
                                    branch_id.as_deref(),
                                    requested_mode.as_deref(),
                                )
                                .await?,
                            ),
                            BrandingPresentationReadKind::Profiles => serde_json::to_value(
                                list_brand_profiles(&mut ports, &context).await?,
                            ),
                            BrandingPresentationReadKind::Storefront => serde_json::to_value(
                                read_storefront_app_brand(&mut ports, &context).await?,
                            ),
                            BrandingPresentationReadKind::Evidence => serde_json::to_value(
                                read_brand_profile_evidence(
                                    &mut ports,
                                    branch_id.as_deref().unwrap_or_default(),
                                )
                                .await?,
                            ),
                            BrandingPresentationReadKind::RecordBranch => serde_json::to_value(
                                resolve_record_branch(
                                    &mut ports,
                                    record_kind.as_deref().unwrap_or_default(),
                                    record_id.as_deref().unwrap_or_default(),
                                )
                                .await?,
                            ),
                        }
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        Ok(data)
                    })
                },
            )
            .await
    }
    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        mut input: HoldingWorkspaceRequest,
        key: String,
        body: Value,
    ) -> Result<Value, Error> {
        input.mutation = true;
        self.command_selected(
            host,
            proof,
            move || Ok(input),
            move |_| Ok((key.clone(), body.clone())),
        )
        .await
    }

    async fn command_selected(
        &self,
        host: &str,
        proof: DeviceProof,
        input: impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        command: impl Fn(&HoldingId) -> Result<(String, Value), BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
    ) -> Result<Value, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(true),
                BrandSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let (key, body) = command(current.holding_id())?;
                        let actor = brand_actor(current)?;
                        let mut ports = PgBranding::new(connection, &actor, clock.now().get());
                        if body.get("shortName").is_some()
                            || body.get("accentColor").is_some()
                            || body.get("removeLogo").is_some()
                        {
                            update_storefront(&mut ports, &body, &key).await
                        } else if body.get("attachmentId").is_some()
                            || body.get("variant").is_some()
                            || body.get("publicationId").is_some()
                        {
                            attach_brand_media(&mut ports, &body, &key).await
                        } else if body.get("scopeKind").is_some()
                            || body.get("documentMode").is_some()
                            || body.get("remove").is_some()
                        {
                            update_brand_profile(&mut ports, &body, &key).await
                        } else {
                            Err(request_invalid().into())
                        }
                    })
                },
            )
            .await
    }
}

pub struct BrandingBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BrandingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BrandingBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BrandingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }
    fn read_context(
        &self,
        headers: &HeaderMap,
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
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.configuration.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
    fn command_context(
        &self,
        headers: &HeaderMap,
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
        Ok((
            inbound.into_proof(),
            holding_mutation_request(headers, branch, department)?,
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> BrandingHttpBackend for BrandingBackend<C> {
    fn browser<'a>(&'a self, request: BrandingBrowserRequest<'a>) -> BrandingHttpFuture<'a, Value> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let input = CapturedHoldingMutation::capture(request.headers, branch, department);
            let proof = inbound.into_proof();
            let company = self.service.configuration.company.clone();
            match request.patch {
                Some(patch) => self
                    .service
                    .command_selected(
                        request.host,
                        proof,
                        move || input.resolve(),
                        move |holding| patch.command(holding.as_str()),
                    )
                    .await
                    .map_err(browser_failure),
                None => self
                    .service
                    .read_selected(request.host, proof, move || input.resolve_read(company))
                    .await
                    .map_err(browser_failure),
            }
        })
    }

    fn read<'a>(&'a self, request: BrandingHttpReadRequest<'a>) -> BrandingHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.read_context(request.headers)?;
            self.service
                .read(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }
    fn command<'a>(
        &'a self,
        request: BrandingHttpCommandRequest<'a>,
    ) -> BrandingHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            self.service
                .command(
                    request.host,
                    proof,
                    selection,
                    request.key.to_owned(),
                    request.body.clone(),
                )
                .await
                .map_err(business)
        })
    }
    fn presentation<'a>(
        &'a self,
        request: BrandingPresentationHttpRequest<'a>,
    ) -> BrandingHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.read_context(request.headers)?;
            self.service
                .presentation(
                    request.host,
                    proof,
                    selection,
                    BrandingPresentationRead {
                        holding_slug: request.holding_slug.to_owned(),
                        holding_name: request.holding_name.to_owned(),
                        kind: request.kind,
                        branch_id: request.branch_id.map(str::to_owned),
                        requested_mode: request.requested_mode.map(str::to_owned),
                        record_kind: request.record_kind.map(str::to_owned),
                        record_id: request.record_id.map(str::to_owned),
                    },
                )
                .await
                .map_err(business)
        })
    }
}

fn browser_failure(error: Error) -> BusinessError {
    let error = business(error);
    match (error.code, error.kind) {
        ("NOT_FOUND" | "INTERNAL_ERROR" | "WORK_CONTEXT_CHANGED" | "VALIDATION_FAILED", _) => error,
        (_, FailureKind::Unauthenticated) => BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        ),
        (_, FailureKind::NotFound) => {
            BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Branding not found.")
        }
        (_, FailureKind::Forbidden) => BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "This action is unavailable in your current role.",
        ),
        (_, FailureKind::Conflict) => BusinessError::new(
            FailureKind::Conflict,
            "NATIVE_BRANDING_CONFLICT",
            "Branding changed. Refresh and review again.",
        ),
        _ => internal_error(),
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<BrandingHttpTarget>) -> Result<axum::Router, BusinessError> {
    branding_http_router(targets)
}
