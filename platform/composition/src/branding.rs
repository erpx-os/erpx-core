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
use std::collections::BTreeSet;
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
    companies: Arc<BTreeSet<CompanyId>>,
}

impl BrandingConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            companies: Arc::new(BTreeSet::from([company])),
        }
    }
    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            holding,
            companies: Arc::new(companies),
        }
    }
    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }
    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        &self.companies
    }
    pub fn company(&self) -> Option<&CompanyId> {
        (self.companies.len() == 1)
            .then(|| self.companies.first())
            .flatten()
    }
    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        &self.holding == holding && self.companies.contains(company)
    }
    fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        let captured =
            CapturedHoldingMutation::capture(headers, branch.clone(), department.clone());
        if let Ok(request) = captured.resolve_rendered_read() {
            return if self.companies.contains(&request.company_id) {
                Ok(request)
            } else {
                Err(scope_required())
            };
        }
        let Some(company) = self.company() else {
            return Err(scope_required());
        };
        CapturedHoldingMutation::capture(headers, branch, department).resolve_read(company.clone())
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
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(false),
                BrandSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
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
        let configuration = self.configuration.clone();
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
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let holding_slug = holding_slug.clone();
                    let holding_name = holding_name.clone();
                    let branch_id = branch_id.clone();
                    let requested_mode = requested_mode.clone();
                    let record_kind = record_kind.clone();
                    let record_id = record_id.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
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
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(true),
                BrandSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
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
            self.service
                .configuration
                .resolve_read(headers, branch, department)?,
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
            let proof = inbound.into_proof();
            match request.patch {
                Some(patch) => {
                    let input =
                        CapturedHoldingMutation::capture(request.headers, branch, department);
                    self.service
                        .command_selected(
                            request.host,
                            proof,
                            move || input.resolve(),
                            move |holding| patch.command(holding.as_str()),
                        )
                        .await
                        .map_err(browser_failure)
                }
                None => {
                    let configuration = self.service.configuration.clone();
                    let headers = request.headers.clone();
                    self.service
                        .read_selected(request.host, proof, move || {
                            configuration.resolve_read(&headers, branch, department)
                        })
                        .await
                        .map_err(browser_failure)
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    fn many(count: usize) -> BTreeSet<CompanyId> {
        (0..count)
            .map(|i| company(&format!("local-co-{i}")))
            .collect()
    }

    fn err<T>(result: Result<T, BusinessError>) -> BusinessError {
        match result {
            Ok(_) => panic!("expected Err"),
            Err(error) => error,
        }
    }

    fn selected_headers(company: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "1"),
        ] {
            headers.insert(
                name.parse::<HeaderName>().unwrap(),
                value.parse::<HeaderValue>().unwrap(),
            );
        }
        headers
    }

    use crate::business_http::BusinessScopeSlugs;
    use erpx_identity_access_server::public::{
        HoldingOrigin, SystemAccountClock,
        account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry},
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, PoolLimits, connect_pool_lazy,
    };

    struct NoScopes;

    impl BusinessScopeSlugs for NoScopes {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((None, None))
        }
    }

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        }
    }

    fn lazy_pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn backend(companies: BTreeSet<CompanyId>) -> BrandingBackend<SystemAccountClock> {
        let policy = policy();
        let registry = Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".to_owned(),
                    write_binding: "HOLDING_H001_DB".to_owned(),
                    read_binding: "HOLDING_H001_READ_DB".to_owned(),
                    files_binding: "HOLDING_H001_FILES".to_owned(),
                }],
            )
            .unwrap(),
        );
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                lazy_pool(),
                lazy_pool(),
                HoldingId::new("h001").unwrap(),
                policy.clone(),
                Arc::new(SystemAccountClock),
                registry,
            )
            .unwrap(),
        );
        BrandingBackend::new(
            Arc::new(policy),
            Arc::new(NoScopes),
            Arc::new(BrandingService::new(
                authorizer,
                BrandingConfiguration::with_companies(HoldingId::new("h001").unwrap(), companies),
                Arc::new(SystemAccountClock),
            )),
        )
    }

    fn inbound_headers(company: Option<&str>) -> HeaderMap {
        let mut headers = company.map(selected_headers).unwrap_or_default();
        headers.insert(
            "host".parse::<HeaderName>().unwrap(),
            "acme.example.test".parse::<HeaderValue>().unwrap(),
        );
        headers
    }

    #[test]
    fn allows_selected_company_in_same_holding_only() {
        let holding = HoldingId::new("h001").unwrap();
        let other = HoldingId::new("h002").unwrap();
        let configuration = BrandingConfiguration::with_companies(holding.clone(), many(257));
        assert!(configuration.allows(&holding, &company("local-co-0")));
        assert!(configuration.allows(&holding, &company("local-co-256")));
        assert!(!configuration.allows(&holding, &company("local-co-257")));
        assert!(!configuration.allows(&other, &company("local-co-0")));
        let empty = BrandingConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert!(!empty.allows(&holding, &company("local-co-0")));
        assert_eq!(configuration.company(), None);
        let sole = BrandingConfiguration::new(holding.clone(), company("local-co-0"));
        assert_eq!(sole.company().map(CompanyId::as_str), Some("local-co-0"));
        assert_eq!(sole.companies().len(), 1);
    }

    #[test]
    fn resolve_read_uses_selected_actor_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = BrandingConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-256");
        let request = configuration.resolve_read(&headers, None, None).unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-256");
        assert!(request.expected.is_some());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_nonmember_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = BrandingConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-999");
        let error = configuration
            .resolve_read(&headers, None, None)
            .unwrap_err();
        assert_eq!(error.code, "BRANDING_SCOPE_REQUIRED");
    }

    #[test]
    fn resolve_read_without_selection_fails_closed_on_multiple_companies() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = BrandingConfiguration::with_companies(holding, many(2));
        let error = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap_err();
        assert_eq!(error.code, "BRANDING_SCOPE_REQUIRED");
    }

    #[test]
    fn resolve_read_without_selection_uses_sole_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = BrandingConfiguration::new(holding, company("local-co-0"));
        let request = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-0");
        assert!(request.expected.is_none());
    }

    #[test]
    fn resolve_read_rejects_partial_selection() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = BrandingConfiguration::new(holding, company("local-co-0"));
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company".parse::<HeaderName>().unwrap(),
            "local-co-0".parse::<HeaderValue>().unwrap(),
        );
        let error = configuration
            .resolve_read(&headers, None, None)
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[tokio::test]
    async fn backend_member_read_context_resolves_selected_company() {
        let backend = backend(many(2));
        let headers = inbound_headers(Some("local-co-1"));
        let (_, selection) = backend.read_context(&headers).unwrap();
        assert_eq!(selection.company_id.as_str(), "local-co-1");
        assert!(!selection.mutation);
        assert!(selection.expected.is_some());
    }

    #[tokio::test]
    async fn backend_member_command_context_resolves_patch_mutation() {
        let backend = backend(many(2));
        let headers = inbound_headers(Some("local-co-1"));
        let (_, selection) = backend.command_context(&headers).unwrap();
        assert_eq!(selection.company_id.as_str(), "local-co-1");
        assert!(selection.mutation);
        assert!(selection.expected.is_some());
    }

    #[tokio::test]
    async fn backend_nonmember_read_context_requires_scope() {
        let backend = backend(many(2));
        let headers = inbound_headers(Some("local-co-999"));
        let error = err(backend.read_context(&headers));
        assert_eq!(error.code, "BRANDING_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn backend_multi_company_read_context_without_selection_requires_scope() {
        let backend = backend(many(2));
        let headers = inbound_headers(None);
        let error = err(backend.read_context(&headers));
        assert_eq!(error.code, "BRANDING_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn backend_trait_read_rejects_nonmember_and_unselected_multi() {
        let backend = backend(many(2));
        for headers in [inbound_headers(Some("local-co-999")), inbound_headers(None)] {
            let error = backend
                .read(BrandingHttpReadRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    headers: &headers,
                })
                .await
                .unwrap_err();
            assert_eq!(error.code, "BRANDING_SCOPE_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[tokio::test]
    async fn backend_nonmember_command_context_resolves_selection_only() {
        let backend = backend(many(2));
        let headers = inbound_headers(Some("local-co-999"));
        let (_, selection) = backend.command_context(&headers).unwrap();
        assert_eq!(selection.company_id.as_str(), "local-co-999");
        assert!(selection.mutation);
        assert!(selection.expected.is_some());
        assert!(
            !backend
                .service
                .configuration
                .allows(&HoldingId::new("h001").unwrap(), &selection.company_id)
        );
    }

    #[tokio::test]
    async fn backend_unselected_command_context_requires_full_selection() {
        let backend = backend(many(2));
        let error = err(backend.command_context(&inbound_headers(None)));
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}
