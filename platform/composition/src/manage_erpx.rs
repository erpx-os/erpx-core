//! Native Manage ERPX onboarding assembly. Current Account/Holding authority
//! remains with the selected coordinator; owner ports supply the onboarding
//! view facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_manage_erpx_server::public::onboarding::{OnboardingActor, read_onboarding_view};
use erpx_manage_erpx_server::public::onboarding_http::{
    ManageErpxHttpBackend, ManageErpxHttpFuture, ManageErpxHttpResponse,
    ManageErpxOnboardingRequest, manage_erpx_router,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, UserId,
};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MANAGE_ERPX_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn require_scope(
    holding_id: &HoldingId,
    company_id: &CompanyId,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    if holding_id != holding || company_id != company {
        Err(scope())
    } else {
        Ok(())
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANAGE_ERPX_UNAVAILABLE",
        "The Manage ERPX workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn require_holding_origin(headers: &HeaderMap, expected: &str) -> Result<(), BusinessError> {
    if unique_request_header(headers, "origin")? == Some(expected) {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ))
    }
}

#[derive(Clone, Copy)]
struct ManageErpxSources;

impl HoldingWorkSourcePreparation for ManageErpxSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct ManageErpxConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl ManageErpxConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

#[derive(Clone, Debug)]
pub struct VerifiedAccountPrincipal {
    user_id: UserId,
    email_verified: bool,
    holding_id: HoldingId,
}

impl VerifiedAccountPrincipal {
    fn from_verified_session(
        user_id: &UserId,
        session_user_id: &str,
        email_verified: bool,
        holding_id: HoldingId,
    ) -> Result<Self, Error> {
        if user_id.as_str() != session_user_id {
            return Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "SESSION_REVOKED",
                "Sign in again to continue.",
            )
            .into());
        }
        if !email_verified {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "VERIFY_EMAIL",
                "Verify your email before opening a Company.",
            )
            .into());
        }
        Ok(Self {
            user_id: user_id.clone(),
            email_verified,
            holding_id,
        })
    }

    pub fn user_id(&self) -> &UserId {
        &self.user_id
    }

    pub fn holding_id(&self) -> &HoldingId {
        &self.holding_id
    }

    fn onboarding_actor(&self) -> OnboardingActor {
        OnboardingActor {
            user_id: self.user_id.clone(),
            email_verified: self.email_verified,
        }
    }
}

fn require_same_actor(
    principal: &VerifiedAccountPrincipal,
    expected: &UserId,
) -> Result<(), Error> {
    if principal.user_id() != expected {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "Sign in again to continue.",
        )
        .into());
    }
    Ok(())
}

pub struct ManageErpxService {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: ManageErpxConfiguration,
}

impl ManageErpxService {
    pub fn new<C: Clock + Send + Sync + 'static>(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: ManageErpxConfiguration,
        _clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "manage_erpx.access".into(),
            module: Some("manage_erpx".into()),
            destination: "manage_erpx".into(),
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
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn onboarding_view<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<ManageErpxHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                ManageErpxSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        require_scope(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                            &holding,
                            &company,
                        )?;
                        current.require_permission("manage_erpx.access")?;
                        Err(unavailable().into())
                    })
                },
            )
            .await
    }

    async fn verified_user_id<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<UserId, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                ManageErpxSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        require_scope(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                            &holding,
                            &company,
                        )?;
                        current.require_permission("manage_erpx.access")?;
                        Ok(current.user_id().clone())
                    })
                },
            )
            .await
    }
}

pub struct ManageErpxBackend {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<ManageErpxService>,
    reader: Option<Arc<ManageErpxAccountBackend>>,
}

impl ManageErpxBackend {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<ManageErpxService>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            reader: None,
        }
    }

    pub fn with_verified_account(mut self, reader: Arc<ManageErpxAccountBackend>) -> Self {
        self.reader = Some(reader);
        self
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

impl ManageErpxHttpBackend for ManageErpxBackend {
    fn onboarding_view<'a>(
        &'a self,
        request: ManageErpxOnboardingRequest<'a>,
    ) -> ManageErpxHttpFuture<'a, ManageErpxHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let Some(reader) = self.reader.clone() else {
                return self
                    .service
                    .onboarding_view(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business);
            };
            let user_id = self
                .service
                .verified_user_id(request.host, proof.clone(), move || Ok(selection))
                .await
                .map_err(business)?;
            reader
                .account_view(request.host, proof, Some(&user_id))
                .await
                .map_err(business)
        })
    }
}

pub struct ManageErpxAccountBackend {
    policy: Arc<AccountPolicy>,
    registry: Arc<
        erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry,
    >,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    enabled: bool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ManageErpxAccountBackend {
    pub fn new(
        policy: Arc<AccountPolicy>,
        registry: Arc<erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry>,
        control: erpx_platform_runtime_server::public::postgres::DatabasePool,
        enabled: bool,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            policy,
            registry,
            control,
            enabled,
            clock,
        }
    }

    async fn account_view(
        &self,
        host: &str,
        proof: DeviceProof,
        expected: Option<&UserId>,
    ) -> Result<ManageErpxHttpResponse, Error> {
        use erpx_identity_access_server::public::account_control_scope::verify_holding_account_control;
        use erpx_platform_runtime_server::public::postgres::{PgUnitOfWork, TransactionOptions};

        let control = self.control.clone();
        let policy = self.policy.clone();
        let registry = self.registry.clone();
        let host = host.to_owned();
        let enabled = self.enabled;
        let expected = expected.cloned();
        let now = self.clock.now().get();
        PgUnitOfWork::new(control)
            .run_once(TransactionOptions::default(), move |connection| {
                let policy = policy.clone();
                let registry = registry.clone();
                let host = host.clone();
                let expected = expected.clone();
                Box::pin(async move {
                    let scope = verify_holding_account_control(
                        connection,
                        &host,
                        proof,
                        (*policy).clone(),
                        registry,
                        now,
                    )
                    .await?;
                    let principal = VerifiedAccountPrincipal::from_verified_session(
                        scope.user_id(),
                        &scope.session().user.id,
                        scope.session().user.email_verified,
                        scope.holding_id().clone(),
                    )?;
                    if let Some(expected) = &expected {
                        require_same_actor(&principal, expected)?;
                    }
                    let actor = principal.onboarding_actor();
                    let view = read_onboarding_view(connection, &actor, enabled).await?;
                    Ok(ManageErpxHttpResponse {
                        data: view.value(),
                        context: serde_json::json!({
                            "userId": principal.user_id().as_str(),
                        }),
                    })
                })
            })
            .await
    }
}

impl ManageErpxHttpBackend for ManageErpxAccountBackend {
    fn onboarding_view<'a>(
        &'a self,
        request: ManageErpxOnboardingRequest<'a>,
    ) -> ManageErpxHttpFuture<'a, ManageErpxHttpResponse> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            self.account_view(request.host, inbound.into_proof(), None)
                .await
                .map_err(business)
        })
    }
}

#[allow(dead_code)]
fn _router(
    targets: Vec<erpx_manage_erpx_server::public::onboarding_http::ManageErpxHttpTarget>,
) -> Result<axum::Router, BusinessError> {
    manage_erpx_router(targets)
}

/// Composition-owned Manage ERPX onboarding command. The Account session is
/// re-verified on the Control pool before the reservation and the control
/// activation commits last, mirroring the retained retry boundary.
pub struct ManageErpxOnboardingCommandBackend {
    policy: Arc<AccountPolicy>,
    registry: Arc<
        erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry,
    >,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    holdings:
        std::collections::BTreeMap<String, erpx_platform_runtime_server::public::postgres::DatabasePool>,
    resources: Vec<erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandResource>,
    limits: erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandLimits,
    enabled: bool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ManageErpxOnboardingCommandBackend {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        policy: Arc<AccountPolicy>,
        registry: Arc<erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry>,
        control: erpx_platform_runtime_server::public::postgres::DatabasePool,
        holdings: std::collections::BTreeMap<
            String,
            erpx_platform_runtime_server::public::postgres::DatabasePool,
        >,
        resources: Vec<
            erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandResource,
        >,
        limits: erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandLimits,
        enabled: bool,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            policy,
            registry,
            control,
            holdings,
            resources,
            limits,
            enabled,
            clock,
        }
    }
}

impl erpx_manage_erpx_server::public::onboarding_command_http::ManageErpxOnboardingCommandBackend
    for ManageErpxOnboardingCommandBackend
{
    fn onboarding_command<'a>(
        &'a self,
        request: erpx_manage_erpx_server::public::onboarding_command_http::ManageErpxOnboardingCommandRequest<'a>,
    ) -> ManageErpxHttpFuture<'a, ManageErpxHttpResponse> {
        Box::pin(async move {
            use erpx_identity_access_server::public::account_control_scope::verify_holding_account_control;
            use erpx_manage_erpx_server::public::onboarding_command::{
                OnboardingCommandActor, OnboardingCommandInput, OnboardingReservation,
                PgOnboardingBootstrap, PgOnboardingControl, activate_onboarding,
                provision_onboarding, reserve_onboarding,
            };
            use erpx_platform_runtime_server::public::postgres::{PgUnitOfWork, TransactionOptions};

            let input = OnboardingCommandInput::from_json(request.body)?;
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            require_holding_origin(request.headers, inbound.expected_origin())?;
            let proof = inbound.into_proof();
            let now = self.clock.now().get();
            let control = self.control.clone();
            let policy = self.policy.clone();
            let registry = self.registry.clone();
            let host = request.host.to_owned();
            let resources = self.resources.clone();
            let limits = self.limits;
            let enabled = self.enabled;

            let (actor, reservation) = PgUnitOfWork::new(control.clone())
                .run_once(TransactionOptions::default(), move |connection| {
                    let policy = policy.clone();
                    let registry = registry.clone();
                    let host = host.clone();
                    Box::pin(async move {
                        let account = verify_holding_account_control(
                            connection,
                            &host,
                            proof,
                            (*policy).clone(),
                            registry,
                            now,
                        )
                        .await?;
                        let user = &account.session().user;
                        let principal = VerifiedAccountPrincipal::from_verified_session(
                            account.user_id(),
                            &user.id,
                            user.email_verified,
                            account.holding_id().clone(),
                        )?;
                        let actor = OnboardingCommandActor {
                            user_id: principal.user_id().clone(),
                            display_name: user.name.clone(),
                            email: user.email.clone(),
                            email_verified: user.email_verified,
                        };
                        let mut repository = PgOnboardingControl::new(connection);
                        let reservation = reserve_onboarding(
                            &actor,
                            enabled,
                            &input.company_name,
                            &input.branch_name,
                            &input.slug,
                            &resources,
                            limits,
                            now,
                            &mut repository,
                        )
                        .await?;
                        Ok((actor, reservation))
                    })
                })
                .await
                .map_err(business)?;

            let OnboardingReservation::Reserved { slot, resource } = reservation else {
                return Ok(ManageErpxHttpResponse {
                    data: erpx_manage_erpx_server::public::onboarding_command::OnboardingCommandReceipt::waitlisted().value(),
                    context: serde_json::json!({"userId": actor.user_id.as_str()}),
                });
            };
            let holding = self
                .holdings
                .get(&slot.holding_id)
                .cloned()
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "ONBOARDING_HOLDING_UNAVAILABLE",
                        "The reserved Holding database is unavailable.",
                    )
                })?;
            let receipt = PgUnitOfWork::new(holding)
                .run_once(TransactionOptions::default(), {
                    let slot = slot.clone();
                    let actor = actor.clone();
                    move |connection| {
                        Box::pin(async move {
                            let mut repository = PgOnboardingBootstrap::new(connection);
                            provision_onboarding(&actor, &slot, limits, now, &mut repository).await
                        })
                    }
                })
                .await
                .map_err(business)?;

            let control = self.control.clone();
            let activated = PgUnitOfWork::new(control)
                .run_once(TransactionOptions::default(), {
                    let slot = slot.clone();
                    let resource = resource.clone();
                    let actor = actor.clone();
                    move |connection| {
                        Box::pin(async move {
                            let mut repository = PgOnboardingControl::new(connection);
                            activate_onboarding(&actor, &slot, &resource, now, &mut repository)
                                .await
                        })
                    }
                })
                .await;
            activated.map_err(business)?;

            Ok(ManageErpxHttpResponse {
                data: receipt.value(),
                context: serde_json::json!({"userId": actor.user_id.as_str()}),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(
        session_user_id: &str,
        email_verified: bool,
    ) -> Result<VerifiedAccountPrincipal, Error> {
        VerifiedAccountPrincipal::from_verified_session(
            &UserId::new("owner").unwrap(),
            session_user_id,
            email_verified,
            HoldingId::new("h001").unwrap(),
        )
    }

    #[test]
    fn unverified_account_is_rejected_before_onboarding() {
        let error = principal("owner", false).unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref business)
                if business.kind == FailureKind::Forbidden && business.code == "VERIFY_EMAIL"
        ));
    }

    #[test]
    fn substituted_session_identity_is_rejected() {
        let error = principal("other", true).unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref business)
                if business.kind == FailureKind::Unauthenticated
                    && business.code == "SESSION_REVOKED"
        ));
    }

    #[test]
    fn verified_matching_account_builds_only_its_onboarding_actor() {
        let principal = principal("owner", true).unwrap();
        let actor = principal.onboarding_actor();
        assert_eq!(actor.user_id.as_str(), "owner");
        assert!(actor.email_verified);
        assert_eq!(principal.holding_id().as_str(), "h001");
    }

    fn origin_headers(values: &[&str]) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append("origin", HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn exact_holding_origin_is_accepted() {
        let headers = origin_headers(&["https://acme.example.test"]);
        assert!(require_holding_origin(&headers, "https://acme.example.test").is_ok());
    }

    #[test]
    fn missing_other_tenant_and_inexact_origins_are_forbidden() {
        for headers in [
            origin_headers(&[]),
            origin_headers(&["https://other.example.test"]),
            origin_headers(&[""]),
            origin_headers(&["https://acme.example.test/"]),
            origin_headers(&["https://ACME.example.test"]),
        ] {
            let error =
                require_holding_origin(&headers, "https://acme.example.test").unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "ORIGIN_FORBIDDEN");
        }
    }

    #[test]
    fn duplicate_origin_is_rejected_before_any_onboarding_work() {
        let headers = origin_headers(&[
            "https://acme.example.test",
            "https://acme.example.test",
        ]);
        let error = require_holding_origin(&headers, "https://acme.example.test").unwrap_err();
        assert_eq!(error.code, "AMBIGUOUS_REQUEST_AUTHORITY");
    }

    #[test]
    fn invalid_origin_is_rejected_before_any_onboarding_work() {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        headers.append("origin", HeaderValue::from_bytes(&[0xff]).unwrap());
        let error = require_holding_origin(&headers, "https://acme.example.test").unwrap_err();
        assert_eq!(error.code, "INVALID_REQUEST_HEADER");
    }

    #[test]
    fn scope_denies_holding_or_company_mismatch() {
        let holding = HoldingId::new("h001").unwrap();
        let company = CompanyId::new("acme-co").unwrap();
        assert!(require_scope(&holding, &company, &holding, &company).is_ok());
        for (actual_holding, actual_company) in [
            (&HoldingId::new("h002").unwrap(), &company),
            (&holding, &CompanyId::new("other-co").unwrap()),
        ] {
            let error = require_scope(actual_holding, actual_company, &holding, &company)
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "MANAGE_ERPX_SCOPE_REQUIRED");
        }
    }

    #[test]
    fn same_actor_denies_a_substituted_account() {
        let principal = principal("owner", true).unwrap();
        assert!(require_same_actor(&principal, &UserId::new("owner").unwrap()).is_ok());
        let error = require_same_actor(&principal, &UserId::new("other").unwrap()).unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref business)
                if business.kind == FailureKind::Unauthenticated
                    && business.code == "SESSION_REVOKED"
        ));
    }
}
