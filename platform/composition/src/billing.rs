//! Native Billing composition HTTP mount. Current Account/Holding authority
//! remains with the selected coordinator; owner ports supply the Billing
//! workspace and cost-review command facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_billing_server::public::access_event::{AccessEvent, record_access_event};
use erpx_billing_server::public::access_event_http::{
    BillingAccessEventHttpBackend, BillingAccessEventHttpFuture, BillingAccessEventHttpRequest,
    BillingAccessEventHttpResponse, BillingOwnerWriteHttpRequest, BillingOwnerWriteHttpResponse,
};
use erpx_billing_server::public::billing_owner_write::build_owner_write;
use erpx_billing_server::public::billing_http::{
    BillingCommandHttpRequest, BillingHttpBackend, BillingHttpFuture, BillingHttpResponse,
    BillingWorkspaceHttpRequest,
};
use erpx_billing_server::public::cost::PgBillingCostCommand;
use erpx_billing_server::public::cost::{BillingCostCommand, execute_cost_command};
use erpx_billing_server::public::invoice::{
    BillingInvoiceCommand, PgBillingInvoiceRepository, execute_invoice_command,
};
use erpx_billing_server::public::invoice_http::{
    BillingInvoiceHttpBackend, BillingInvoiceHttpFuture, BillingInvoiceHttpRequest,
    BillingInvoiceHttpResponse, BillingInvoiceHttpTarget,
};
use erpx_billing_server::public::retry_job::{RetryJob, execute_retry_job};
use erpx_billing_server::public::payment_command::{
    PaymentCommand, execute_payment_command_with_stripe_ports,
};
use erpx_billing_server::public::payment_command_http::{
    BillingPaymentCommandHttpBackend, BillingPaymentCommandHttpFuture,
    BillingPaymentCommandHttpRequest, BillingPaymentCommandHttpResponse,
};
use erpx_billing_server::public::retry_job_http::{
    BillingRetryJobHttpBackend, BillingRetryJobHttpFuture, BillingRetryJobHttpRequest,
    BillingRetryJobHttpResponse,
};
use erpx_billing_server::public::target_evidence_command::{
    BillingTargetEvidenceCommand, execute_target_evidence,
};
use erpx_billing_server::public::target_evidence_http::{
    BillingTargetEvidenceHttpBackend, BillingTargetEvidenceHttpFuture,
    BillingTargetEvidenceHttpRequest, BillingTargetEvidenceHttpResponse,
};
use erpx_billing_server::public::target_provider_command::{
    BillingTargetProviderCommand, execute_target_provider,
};
use erpx_billing_server::public::target_provider_http::{
    BillingTargetProviderHttpBackend, BillingTargetProviderHttpFuture,
    BillingTargetProviderHttpRequest, BillingTargetProviderHttpResponse,
};
use erpx_billing_server::public::target_rate_command::{RateTarget, execute_rate_target};
use erpx_billing_server::public::target_rate_http::{
    BillingRateTargetHttpBackend, BillingRateTargetHttpFuture, BillingRateTargetHttpRequest,
    BillingRateTargetHttpResponse,
};
use erpx_billing_server::public::target_rollout_http::{
    BillingTargetRolloutHttpBackend, BillingTargetRolloutHttpFuture,
    BillingTargetRolloutHttpRequest, BillingTargetRolloutHttpResponse,
};
use erpx_billing_server::public::holding_target_http::{
    BillingHoldingTargetHttpBackend, BillingHoldingTargetHttpFuture,
    BillingHoldingTargetHttpRequest, BillingHoldingTargetHttpResponse,
};
use erpx_billing_server::public::target::read_target_billing_period;
use erpx_billing_server::public::admin_command::{
    BillingAdminCommandRepository, PgBillingAdminCommand, execute_assign_target,
    execute_revise_plan,
};
use erpx_billing_server::public::admin_command_http::{
    BillingAdminCommand, BillingAdminCommandHttpBackend, BillingAdminCommandHttpFuture,
    BillingAdminCommandHttpRequest, BillingAdminCommandHttpResponse,
};
use erpx_billing_server::public::enrollment_command::{
    EnrollmentCommand, PgBillingEnrollmentCommand, execute_enrollment_command,
};
use erpx_billing_server::public::enrollment_command_http::{
    BillingEnrollmentCommand, BillingEnrollmentCommandHttpBackend,
    BillingEnrollmentCommandHttpFuture, BillingEnrollmentCommandHttpRequest,
    BillingEnrollmentCommandHttpResponse,
};
use erpx_billing_server::public::approve_target::{
    ApproveTarget, execute_approve_target_with_customer_port,
};
use erpx_billing_server::public::enroll::{Enroll, execute_enroll_with_stripe_ports};
use erpx_billing_server::public::enroll_http::{
    BillingEnrollHttpBackend, BillingEnrollHttpFuture, BillingEnrollHttpRequest,
    BillingEnrollHttpResponse,
};
use erpx_billing_server::public::target_approve_http::{
    BillingApproveTargetHttpBackend, BillingApproveTargetHttpFuture,
    BillingApproveTargetHttpRequest, BillingApproveTargetHttpResponse,
};
use erpx_billing_server::public::workspace::PgBillingWorkspace;
use erpx_billing_server::public::workspace::{BillingActor, BillingWorkspace, billing_workspace};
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
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, RwLock},
};

type Error = PgTransactionError<BusinessError>;

type ForecastBackendFactory =
    dyn Fn() -> Arc<dyn erpx_billing_server::public::forecast_http::BillingForecastHttpBackend>
    + Send
    + Sync;
static FORECAST_BACKEND_FACTORIES: OnceLock<RwLock<BTreeMap<String, Arc<ForecastBackendFactory>>>> =
    OnceLock::new();

/// The already assembled Billing backend registers a factory per Holding. The
/// isolated R3 composition slice resolves it by Holding ID and never owns the
/// Account policy, scope headers or `BillingService` itself.
pub(crate) fn register_forecast_backend_factory<F>(holding: &str, factory: F)
where
    F: Fn() -> Arc<dyn erpx_billing_server::public::forecast_http::BillingForecastHttpBackend>
        + Send
        + Sync
        + 'static,
{
    let mut factories = FORECAST_BACKEND_FACTORIES
        .get_or_init(|| RwLock::new(BTreeMap::new()))
        .write()
        .unwrap_or_else(|error| error.into_inner());
    factories.insert(holding.to_owned(), Arc::new(factory));
}

pub(crate) fn forecast_backend(
    holding: &str,
) -> Option<Arc<dyn erpx_billing_server::public::forecast_http::BillingForecastHttpBackend>> {
    FORECAST_BACKEND_FACTORIES
        .get()
        .and_then(|factories| factories.read().ok())
        .and_then(|factories| factories.get(holding).map(|factory| factory()))
}

/// Exact wrapper authority for the holding-scoped forecast read. The retained
/// TypeScript route rejects a branch/department selection and every role other
/// than `holding_owner` before it calls the native forecast.
pub(crate) fn forecast_holding_scope(
    role: &str,
    scope_kind: WorkScopeKind,
    branch_scoped: bool,
    department_scoped: bool,
) -> Result<(), BusinessError> {
    if role == "holding_owner"
        && scope_kind == WorkScopeKind::Holding
        && !branch_scoped
        && !department_scoped
    {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "Only the Holding owner can view this forecast.",
        ))
    }
}

/// `requireCompanyAuthority(actor, ["holding_owner"])` resolves to the
/// `manage_erpx.access` customer permission on the selected Holding-scoped
/// assignment. The sealed effective-authority context already revalidated the
/// assignment, company and session; no owner SQL is repeated here.
pub(crate) fn forecast_company_authority(manage_erpx: bool) -> Result<(), BusinessError> {
    if manage_erpx {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_AUTHORITY_REQUIRED",
            "A company-authorized HR administrator or owner is required.",
        ))
    }
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "BILLING_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_UNAVAILABLE",
        "The Billing workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// The trusted Beta storage cap is deployment configuration, never request
/// input. The TypeScript oracle reads the same variable for rollout readiness,
/// so the native approval evaluates the exact same allowance.
fn beta_storage_limit() -> Result<i64, BusinessError> {
    parse_beta_storage_limit(std::env::var("BETA_STORAGE_BYTES").ok().as_deref())
}

fn parse_beta_storage_limit(raw: Option<&str>) -> Result<i64, BusinessError> {
    const DEFAULT_STORAGE_BYTES: i64 = 1_073_741_824;
    const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
    let Some(raw) = raw else {
        return Ok(DEFAULT_STORAGE_BYTES);
    };
    let value = raw.trim().parse::<i64>().map_err(|_| unavailable())?;
    if value <= 0 || value > MAX_SAFE_INTEGER {
        return Err(unavailable());
    }
    Ok(value)
}

#[derive(Clone, Copy)]
struct BillingSources;

impl HoldingWorkSourcePreparation for BillingSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct BillingConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl BillingConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

async fn billing_actor(
    current: &AuthorizedWorkContext,
    connection: &mut PgConnection,
    now: TimestampMillis,
) -> Result<BillingActor, BusinessError> {
    let platform_assignment = sqlx::query(
        "SELECT id, role FROM platform_assignments \
         WHERE user_id=$1 AND revoked_at IS NULL AND valid_from <= $2 AND valid_until > $2 \
         ORDER BY valid_from DESC, id LIMIT 1",
    )
    .bind(current.user_id().as_str())
    .bind(now.get())
    .fetch_optional(connection)
    .await
    .map_err(|_| unavailable())?;

    if let Some(row) = platform_assignment {
        let assignment_id: String = row.try_get("id").map_err(|_| unavailable())?;
        let role: String = row.try_get("role").map_err(|_| unavailable())?;
        Ok(BillingActor {
            user_id: current.user_id().clone(),
            assignment_id: AssignmentId::new(assignment_id).map_err(|_| unavailable())?,
            holding_id: None,
            platform: true,
            role,
            expires_at: Some(current.expires_at()),
        })
    } else {
        let selected = current.selection();
        let assignment = selected.assignment();
        Ok(BillingActor {
            user_id: current.user_id().clone(),
            assignment_id: assignment.id.clone(),
            holding_id: Some(current.holding_id().clone()),
            platform: false,
            role: assignment.role.clone(),
            expires_at: Some(current.expires_at()),
        })
    }
}

/// Exact owner context projection for the Billing HTTP routers.
///
/// The retained Next transport validates `{userId, holdingId, platform, role,
/// assignmentId, expiresAt}` (camelCase) and nothing else. The richer workspace
/// context stays local to composition; non-billing consumers are unaffected.
/// The already-computed actor carries the retained authority values, so the
/// projection adds no new DB read.
fn actor_context(actor: &BillingActor, target: &HoldingId) -> Result<Value, BusinessError> {
    serde_json::to_value(actor.context(target)).map_err(|_| unavailable())
}

/// Retained Stripe return URL for one payment link command:
/// `{origin}/holdings/{slug}/settings?section=usage`, where the origin
/// is the deployment public origin when configured (the retained
/// `BETTER_AUTH_URL` base) and otherwise the validated request host.
fn payment_return_url(host: &str, slug: &str) -> String {
    let base = std::env::var("ERPX_PUBLIC_ORIGIN")
        .ok()
        .map(|value| value.trim_end_matches('/').to_owned())
        .filter(|value| {
            (value.starts_with("https://") && !value[8..].contains('/'))
                || (value.starts_with("http://") && !value[7..].contains('/'))
        })
        .unwrap_or_else(|| format!("https://{host}"));
    format!("{base}/holdings/{slug}/settings?section=usage")
}

pub struct BillingService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: BillingConfiguration,
    clock: Arc<C>,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
}

impl<C: Clock + Send + Sync + 'static> BillingService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: BillingConfiguration,
        clock: Arc<C>,
        control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            control,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    pub(crate) fn holding(&self) -> &HoldingId {
        &self.configuration.holding
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("billing".into()),
            destination: "billing".into(),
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

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<BillingHttpResponse, Error>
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
                Self::access(),
                BillingSources,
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
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut repository = PgBillingWorkspace::new(connection);
                        let data =
                            billing_workspace(&actor, &holding, &mut repository, now).await?;
                        Ok(BillingHttpResponse {
                            data: serde_json::to_value(data).map_err(|_| unavailable())?,
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// The browser session is bound to ERPX's Holding. The customer Holding
    /// identifies a Billing record in Control, outside the session audience.
    async fn platform_workspace(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        assignment_id: AssignmentId,
        customer: HoldingId,
    ) -> Result<BillingHttpResponse, Error> {
        if self.configuration.holding.as_str() != "h003"
            || selection.branch_slug.is_some()
            || selection.department_slug.is_some()
        {
            return Err(scope().into());
        }
        let clock = self.clock.clone();
        let control = self.control.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                WorkAuthorizationRequest {
                    permission: "manage_erpx.access".into(),
                    module: None,
                    destination: "erpx-management/billing".into(),
                    api: true,
                },
                BillingSources,
                move |_connection, current| {
                    let clock = clock.clone();
                    let control = control.clone();
                    let assignment_id = assignment_id.clone();
                    let customer = customer.clone();
                    Box::pin(async move {
                        if current.selection().assignment().scope_kind != WorkScopeKind::Holding {
                            return Err(scope().into());
                        }
                        let user_id = current.user_id().clone();
                        let session_id = current.session_id().clone();
                        let expires_at = current.expires_at();
                        PgUnitOfWork::new(control)
                            .run_once(TransactionOptions::default(), move |connection| {
                                Box::pin(async move {
                                    let now = clock.now();
                                    let (role, assignment_expiry) = sqlx::query_as::<_, (String, i64)>(
                                        "SELECT role, valid_until FROM platform_assignments
                                         WHERE id = $1 AND user_id = $2
                                           AND iam_assignment_active(id, $3)
                                           AND iam_principal_active(user_id, 'platform', $3)
                                           AND NOT EXISTS (
                                             SELECT 1 FROM iam_revoked_sessions
                                             WHERE session_id = $4 AND company_id = 'platform'
                                               AND user_id = $2
                                           )",
                                    )
                                    .bind(assignment_id.as_str())
                                    .bind(user_id.as_str())
                                    .bind(now.get())
                                    .bind(session_id.as_str())
                                    .fetch_optional(&mut *connection)
                                    .await?
                                    .ok_or_else(scope)?;
                                    let actor = BillingActor {
                                        user_id,
                                        assignment_id,
                                        holding_id: None,
                                        platform: true,
                                        role,
                                        expires_at: Some(expires_at.min(assignment_expiry)),
                                    };
                                    actor.require_read(&customer, now)?;
                                    let registered = sqlx::query_scalar::<_, bool>(
                                        "SELECT EXISTS(SELECT 1 FROM holding_bindings
                                         WHERE holding_id = $1 AND status = 'active')",
                                    )
                                    .bind(customer.as_str())
                                    .fetch_one(&mut *connection)
                                    .await?;
                                    if !registered {
                                        return Err(not_found().into());
                                    }
                                    let mut repository = PgBillingWorkspace::new(connection);
                                    let data = billing_workspace(&actor, &customer, &mut repository, now).await?;
                                    Ok(BillingHttpResponse {
                                        data: serde_json::to_value(data).map_err(|_| unavailable())?,
                                        context: actor_context(&actor, &customer)?,
                                    })
                                })
                            })
                            .await
                    })
                },
            )
            .await
    }

    pub async fn command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingCostCommand,
    ) -> Result<BillingHttpResponse, Error>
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
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut repository = PgBillingCostCommand::new(connection);
                        let _receipt =
                            execute_cost_command(&actor, &holding, &command, &mut repository, now)
                                .await
                                .map_err(|error| match error {
                                    PgTransactionError::Business(error) => error,
                                    PgTransactionError::Persistence(_) => unavailable(),
                                })?;
                        Ok(BillingHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    pub async fn target_rollout<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingTargetEvidenceCommand,
    ) -> Result<BillingHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(command, BillingTargetEvidenceCommand::Rollout(_)) {
            return Err(BusinessError::invalid(
                "BILLING_REQUEST_INVALID",
                "Use one bounded Billing rollout request.",
            )
            .into());
        }
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        execute_target_evidence(
                            connection,
                            &actor,
                            &holding,
                            &command,
                            now,
                            beta_storage_limit()?,
                        )
                        .await?;
                        Ok(BillingHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    pub async fn target_evidence<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingTargetEvidenceCommand,
    ) -> Result<BillingHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if matches!(command, BillingTargetEvidenceCommand::Rollout(_)) {
            return Err(BusinessError::invalid(
                "BILLING_REQUEST_INVALID",
                "Use the dedicated rollout approval route.",
            )
            .into());
        }
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        execute_target_evidence(
                            connection,
                            &actor,
                            &holding,
                            &command,
                            now,
                            beta_storage_limit()?,
                        )
                        .await?;
                        Ok(BillingHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    pub async fn rate_target<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: RateTarget,
    ) -> Result<BillingHttpResponse, Error>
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
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        execute_rate_target(connection, &actor, &holding, &command, now).await?;
                        Ok(BillingHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    pub async fn target_provider<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingTargetProviderCommand,
    ) -> Result<BillingHttpResponse, Error>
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
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        execute_target_provider(connection, &actor, &holding, &command, now)
                            .await?;
                        Ok(BillingHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    pub async fn retry_job<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: RetryJob,
    ) -> Result<BillingHttpResponse, Error>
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
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        execute_retry_job(connection, &actor, &holding, &command, now).await?;
                        Ok(BillingHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// Append one Billing evidence-access audit event through the native owner
    /// command. IAM/scope/session checks stay here; the owner crate owns the SQL.
    pub async fn access_event<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: AccessEvent,
    ) -> Result<BillingAccessEventHttpResponse, Error>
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
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        record_access_event(connection, &actor, &holding, &command, now).await?;
                        Ok(BillingAccessEventHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: serde_json::to_value(actor.context(&holding))
                                .map_err(|_| unavailable())?,
                        })
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> BillingService<C> {
    /// Native Billing platform-admin commands (`revise-plan`, `assign-target`)
    /// through the owner repository on the authorized Holding connection.
    pub async fn admin_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingAdminCommand,
    ) -> Result<BillingAdminCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command = Arc::new(command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut repository = PgBillingAdminCommand::new(connection);
                        match &*command {
                            BillingAdminCommand::RevisePlan(revise) => {
                                execute_revise_plan(&actor, &holding, revise, &mut repository, now)
                                    .await?;
                            }
                            BillingAdminCommand::AssignTarget(assign) => {
                                execute_assign_target(
                                    &actor,
                                    &holding,
                                    assign,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                            }
                        }
                        Ok(BillingAdminCommandHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// Native Billing Hosted enrollment commands (`change-plan`,
    /// `cancel-hosted`, `withdraw`) through the owner repository.
    pub async fn enrollment_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingEnrollmentCommand,
    ) -> Result<BillingEnrollmentCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command = Arc::new(EnrollmentCommand::from(command));
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut repository = PgBillingEnrollmentCommand::new(connection);
                        execute_enrollment_command(
                            &actor,
                            &holding,
                            &command,
                            &mut repository,
                            now,
                        )
                        .await?;
                        Ok(BillingEnrollmentCommandHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// Native Billing first Hosted enrollment (`enroll`): Holding-owner
    /// gate inside the owner use case; Stripe customer mint and legacy
    /// subscription history go through the real composition ports.
    pub async fn enroll<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: Enroll,
    ) -> Result<BillingEnrollHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command = Arc::new(command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut customer_port =
                            crate::billing_stripe::CompositionStripeCustomer::from_env()?;
                        let mut subscriptions_port =
                            crate::billing_stripe::CompositionStripeSubscriptions::from_env()?;
                        execute_enroll_with_stripe_ports(
                            connection,
                            &actor,
                            &holding,
                            &command,
                            &mut customer_port,
                            &mut subscriptions_port,
                            now,
                        )
                        .await?;
                        Ok(BillingEnrollHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// Native Billing `approve-target`: platform-admin gate inside the
    /// owner use case; the Stripe customer mint (when the target account
    /// has none) goes through the real composition port.
    pub async fn approve_target<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ApproveTarget,
    ) -> Result<BillingApproveTargetHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command = Arc::new(command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut customer_port =
                            crate::billing_stripe::CompositionStripeCustomer::from_env()?;
                        execute_approve_target_with_customer_port(
                            connection,
                            &actor,
                            &holding,
                            &command,
                            &mut customer_port,
                            now,
                        )
                        .await?;
                        Ok(BillingApproveTargetHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// Native Billing payment commands (`portal` / `setup` /
    /// `resolve-legacy` / `payment-mode`) on the Holding surface:
    /// Holding-owner gate inside the owner use case
    /// (`require_payment_command`); the Stripe customer mint (when the
    /// account has none) and the payment operations go through the
    /// real composition ports. The receipt `result_json` is the exact
    /// `{ok:true}` / `{ok:true,url}` payload the owner HTTP router
    /// re-validates before responding.
    pub async fn payment_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: PaymentCommand,
        return_url: String,
    ) -> Result<BillingPaymentCommandHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let command = Arc::new(command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    let return_url = return_url.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut customer_port =
                            crate::billing_stripe::CompositionStripeCustomer::from_env()?;
                        let mut payment_port =
                            crate::billing_stripe::CompositionStripePayment::from_env()?;
                        let receipt = execute_payment_command_with_stripe_ports(
                            connection,
                            &actor,
                            &holding,
                            &command,
                            &return_url,
                            &mut customer_port,
                            &mut payment_port,
                            now,
                        )
                        .await?;
                        let data: serde_json::Value = serde_json::from_str(&receipt.result_json)
                            .map_err(|_| unavailable())?;
                        Ok(BillingPaymentCommandHttpResponse {
                            data,
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }

    /// Platform dispatch of the same four commands: the browser session
    /// is bound to ERPX's Holding (`h003`) and the customer Holding is
    /// selected by `?holdingId=` exactly as in `platform_workspace`.
    /// The platform-assignment validation SQL and actor construction
    /// are that method's, verbatim; the owner `require_payment_command`
    /// gate (platform administrator only) runs inside the use case.
    async fn platform_payment_command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        assignment_id: AssignmentId,
        customer: HoldingId,
        command: PaymentCommand,
    ) -> Result<BillingPaymentCommandHttpResponse, Error> {
        if self.configuration.holding.as_str() != "h003"
            || selection.branch_slug.is_some()
            || selection.department_slug.is_some()
        {
            return Err(scope().into());
        }
        let clock = self.clock.clone();
        let control = self.control.clone();
        let return_host = host.to_owned();
        let command = Arc::new(command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                WorkAuthorizationRequest {
                    permission: "manage_erpx.access".into(),
                    module: None,
                    destination: "erpx-management/billing".into(),
                    api: true,
                },
                BillingSources,
                move |_connection, current| {
                    let clock = clock.clone();
                    let control = control.clone();
                    let assignment_id = assignment_id.clone();
                    let customer = customer.clone();
                    let command = command.clone();
                    let return_host = return_host.clone();
                    Box::pin(async move {
                        if current.selection().assignment().scope_kind != WorkScopeKind::Holding {
                            return Err(scope().into());
                        }
                        let user_id = current.user_id().clone();
                        let session_id = current.session_id().clone();
                        let expires_at = current.expires_at();
                        PgUnitOfWork::new(control)
                            .run_once(TransactionOptions::default(), move |connection| {
                                let command = command.clone();
                                let return_host = return_host.clone();
                                Box::pin(async move {
                                    let now = clock.now();
                                    let (role, assignment_expiry) =
                                        sqlx::query_as::<_, (String, i64)>(
                                            "SELECT role, valid_until FROM platform_assignments
                                         WHERE id = $1 AND user_id = $2
                                           AND iam_assignment_active(id, $3)
                                           AND iam_principal_active(user_id, 'platform', $3)
                                           AND NOT EXISTS (
                                             SELECT 1 FROM iam_revoked_sessions
                                             WHERE session_id = $4 AND company_id = 'platform'
                                               AND user_id = $2
                                           )",
                                        )
                                        .bind(assignment_id.as_str())
                                        .bind(user_id.as_str())
                                        .bind(now.get())
                                        .bind(session_id.as_str())
                                        .fetch_optional(&mut *connection)
                                        .await?
                                        .ok_or_else(scope)?;
                                    let actor = BillingActor {
                                        user_id,
                                        assignment_id,
                                        holding_id: None,
                                        platform: true,
                                        role,
                                        expires_at: Some(expires_at.min(assignment_expiry)),
                                    };
                                    let slug: String = sqlx::query_scalar(
                                        "SELECT slug FROM holding_bindings
                                         WHERE holding_id = $1 AND status = 'active'",
                                    )
                                    .bind(customer.as_str())
                                    .fetch_optional(&mut *connection)
                                    .await?
                                    .ok_or_else(not_found)?;
                                    let return_url = payment_return_url(&return_host, &slug);
                                    let mut customer_port =
                                        crate::billing_stripe::CompositionStripeCustomer::from_env(
                                        )?;
                                    let mut payment_port =
                                        crate::billing_stripe::CompositionStripePayment::from_env(
                                        )?;
                                    let receipt = execute_payment_command_with_stripe_ports(
                                        connection,
                                        &actor,
                                        &customer,
                                        &command,
                                        &return_url,
                                        &mut customer_port,
                                        &mut payment_port,
                                        now,
                                    )
                                    .await?;
                                    let data: serde_json::Value =
                                        serde_json::from_str(&receipt.result_json)
                                            .map_err(|_| unavailable())?;
                                    Ok(BillingPaymentCommandHttpResponse {
                                        data,
                                        context: actor_context(&actor, &customer)?,
                                    })
                                })
                            })
                            .await
                    })
                },
            )
            .await
    }

    /// Native Billing seat-forecast baseline read on the Control database.
    pub async fn forecast(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        platform: bool,
    ) -> Result<erpx_billing_server::public::forecast_http::BillingForecastHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                BillingSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        if !platform {
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            let assignment = selected.assignment();
                            forecast_holding_scope(
                                assignment.role.as_str(),
                                assignment.scope_kind,
                                workspace.branch_id.is_some(),
                                workspace.department_id.is_some(),
                            )?;
                            forecast_company_authority(
                                current.has_permission("manage_erpx.access"),
                            )?;
                        }
                        let mut connection = control.raw().acquire().await.map_err(|_| {
                            PgTransactionError::Business(unavailable())
                        })?;
                        let baseline = erpx_billing_server::public::forecast_read::read_seat_forecast_baseline(
                            &mut connection,
                            &holding,
                            clock.now().get(),
                        )
                        .await?;
                        let data = serde_json::to_value(baseline).map_err(|_| unavailable())?;
                        Ok(
                            erpx_billing_server::public::forecast_http::BillingForecastHttpResponse {
                                data,
                                context: serde_json::json!({
                                    "userId": current.user_id().as_str(),
                                    "holdingId": holding.as_str(),
                                    "companyId": company.as_str(),
                                }),
                            },
                        )
                    })
                },
            )
            .await
    }

    pub async fn target_period(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        month: String,
    ) -> Result<BillingHoldingTargetHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(move || Ok(selection)),
                Self::access(),
                BillingSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let month = month.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        forecast_holding_scope(
                            assignment.role.as_str(),
                            assignment.scope_kind,
                            workspace.branch_id.is_some(),
                            workspace.department_id.is_some(),
                        )?;
                        forecast_company_authority(
                            current.has_permission("manage_erpx.access"),
                        )?;
                        let mut connection = control.raw().acquire().await.map_err(|_| {
                            PgTransactionError::Business(unavailable())
                        })?;
                        let view = read_target_billing_period(
                            &mut connection,
                            &holding,
                            &month,
                            clock.now(),
                        )
                        .await?;
                        Ok(BillingHoldingTargetHttpResponse {
                            view,
                            context: serde_json::json!({
                                "userId": current.user_id().as_str(),
                                "holdingId": holding.as_str(),
                                "companyId": company.as_str(),
                            }),
                        })
                    })
                },
            )
            .await
    }

    pub async fn invoice<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: BillingInvoiceCommand,
    ) -> Result<BillingInvoiceHttpResponse, Error>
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
                Self::access(),
                BillingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let actor = billing_actor(current, connection, now).await?;
                        let mut repository = PgBillingInvoiceRepository::new(connection);
                        let _receipt = execute_invoice_command(
                            &actor,
                            &holding,
                            &command,
                            &mut repository,
                            now,
                        )
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => unavailable(),
                        })?;
                        Ok(BillingInvoiceHttpResponse {
                            data: serde_json::json!({"ok": true}),
                            context: actor_context(&actor, &holding)?,
                        })
                    })
                },
            )
            .await
    }
}

pub struct BillingBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        let holding = service.holding().as_str().to_owned();
        let factory_policy = policy.clone();
        let factory_scopes = scopes.clone();
        let factory_service = service.clone();
        register_forecast_backend_factory(&holding, move || {
            Arc::new(BillingForecastBackend::new(
                factory_policy.clone(),
                factory_scopes.clone(),
                factory_service.clone(),
            )) as Arc<
                dyn erpx_billing_server::public::forecast_http::BillingForecastHttpBackend,
            >
        });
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

impl<C: Clock + Send + Sync + 'static> BillingInvoiceHttpBackend for BillingBackend<C> {
    fn command<'a>(
        &'a self,
        request: BillingInvoiceHttpRequest<'a>,
    ) -> BillingInvoiceHttpFuture<'a, BillingInvoiceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .invoice(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingHttpBackend for BillingBackend<C> {
    fn workspace<'a>(
        &'a self,
        request: BillingWorkspaceHttpRequest<'a>,
    ) -> BillingHttpFuture<'a, BillingHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            if let Some(customer) = request.platform_customer {
                let mut values = request.headers.get_all("x-erpx-platform-assignment").iter();
                let assignment = values
                    .next()
                    .and_then(|value| value.to_str().ok())
                    .filter(|_| values.next().is_none())
                    .ok_or_else(scope)?;
                let assignment = AssignmentId::new(assignment).map_err(|_| scope())?;
                return self.service
                    .platform_workspace(request.host, proof, selection, assignment, customer)
                    .await
                    .map_err(business);
            }
            self.service
                .workspace(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: BillingCommandHttpRequest<'a>,
    ) -> BillingHttpFuture<'a, BillingHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let command = request.command;
            self.service
                .command(request.host, proof, move || Ok(selection), command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingTargetRolloutHttpBackend for BillingBackend<C> {
    fn approve<'a>(
        &'a self,
        request: BillingTargetRolloutHttpRequest<'a>,
    ) -> BillingTargetRolloutHttpFuture<'a, BillingTargetRolloutHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .target_rollout(request.host, proof, move || Ok(selection), request.command)
                .await
                .map(|response| BillingTargetRolloutHttpResponse {
                    data: response.data,
                    context: response.context,
                })
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingTargetProviderHttpBackend for BillingBackend<C> {
    fn execute<'a>(
        &'a self,
        request: BillingTargetProviderHttpRequest<'a>,
    ) -> BillingTargetProviderHttpFuture<'a, BillingTargetProviderHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .target_provider(request.host, proof, move || Ok(selection), request.command)
                .await
                .map(|response| BillingTargetProviderHttpResponse {
                    data: response.data,
                    context: response.context,
                })
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingRetryJobHttpBackend for BillingBackend<C> {
    fn retry<'a>(
        &'a self,
        request: BillingRetryJobHttpRequest<'a>,
    ) -> BillingRetryJobHttpFuture<'a, BillingRetryJobHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .retry_job(request.host, proof, move || Ok(selection), request.command)
                .await
                .map(|response| BillingRetryJobHttpResponse {
                    data: response.data,
                    context: response.context,
                })
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingAccessEventHttpBackend for BillingBackend<C> {
    fn append<'a>(
        &'a self,
        request: BillingAccessEventHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingAccessEventHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .access_event(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }

    /// One owner-wide write. Browser calls carry the current session; worker
    /// and job calls carry `x-erpx-owner-write-system` and are bound by the
    /// exact registered Holding target and bounded Idempotency-Key instead.
    fn owner_write<'a>(
        &'a self,
        request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingOwnerWriteHttpResponse> {
        Box::pin(async move {
            if request
                .headers
                .get("x-erpx-owner-write-system")
                .is_none()
            {
                let _ = self.context(request.headers)?;
            }
            let holding = HoldingId::new(request.holding_slug).map_err(|_| unavailable())?;
            let statement = build_owner_write(&holding, request.command)?;
            let data = serde_json::to_value(&statement).map_err(|_| unavailable())?;
            Ok(BillingOwnerWriteHttpResponse {
                data,
                context: serde_json::json!({
                    "holdingId": holding.as_str(),
                    "system": request.headers.get("x-erpx-owner-write-system").is_some(),
                }),
            })
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingTargetEvidenceHttpBackend for BillingBackend<C> {
    fn execute<'a>(
        &'a self,
        request: BillingTargetEvidenceHttpRequest<'a>,
    ) -> BillingTargetEvidenceHttpFuture<'a, BillingTargetEvidenceHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .target_evidence(request.host, proof, move || Ok(selection), request.command)
                .await
                .map(|response| BillingTargetEvidenceHttpResponse {
                    data: response.data,
                    context: response.context,
                })
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingRateTargetHttpBackend for BillingBackend<C> {
    fn rate<'a>(
        &'a self,
        request: BillingRateTargetHttpRequest<'a>,
    ) -> BillingRateTargetHttpFuture<'a, BillingRateTargetHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .rate_target(request.host, proof, move || Ok(selection), request.command)
                .await
                .map(|response| BillingRateTargetHttpResponse {
                    data: response.data,
                    context: response.context,
                })
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusted_storage_limit_defaults_and_rejects_invalid_deployment_values() {
        assert_eq!(parse_beta_storage_limit(None).unwrap(), 1_073_741_824);
        assert_eq!(
            parse_beta_storage_limit(Some(" 20000000000 ")).unwrap(),
            20_000_000_000
        );
        for invalid in ["", "0", "-1", "abc", "1.5", "9007199254740992"] {
            let error = parse_beta_storage_limit(Some(invalid))
                .err()
                .expect("invalid trusted storage caps fail closed");
            assert_eq!(error.code, "BILLING_UNAVAILABLE");
        }
    }
}

pub struct BillingForecastBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingForecastBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        Self { policy, scopes, service }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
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

impl<C: Clock + Send + Sync + 'static>
    erpx_billing_server::public::forecast_http::BillingForecastHttpBackend
    for BillingForecastBackend<C>
{
    fn forecast<'a>(
        &'a self,
        request: erpx_billing_server::public::forecast_http::BillingForecastHttpRequest<'a>,
    ) -> erpx_billing_server::public::forecast_http::BillingForecastHttpFuture<
        'a,
        erpx_billing_server::public::forecast_http::BillingForecastHttpResponse,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .forecast(
                    request.host,
                    proof,
                    selection,
                    request.platform_customer.is_some(),
                )
                .await
                .map_err(business)
        })
    }
}

pub struct BillingTargetBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingTargetBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        Self { policy, scopes, service }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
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

pub struct BillingAdminBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingAdminBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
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

impl<C: Clock + Send + Sync + 'static> BillingAdminCommandHttpBackend
    for BillingAdminBackend<C>
{
    fn command<'a>(
        &'a self,
        request: BillingAdminCommandHttpRequest<'a>,
    ) -> BillingAdminCommandHttpFuture<'a, BillingAdminCommandHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .admin_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

pub struct BillingEnrollmentBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingEnrollmentBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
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

impl<C: Clock + Send + Sync + 'static> BillingEnrollmentCommandHttpBackend
    for BillingEnrollmentBackend<C>
{
    fn command<'a>(
        &'a self,
        request: BillingEnrollmentCommandHttpRequest<'a>,
    ) -> BillingEnrollmentCommandHttpFuture<'a, BillingEnrollmentCommandHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .enrollment_command(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

pub struct BillingEnrollBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingEnrollBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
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

impl<C: Clock + Send + Sync + 'static> BillingEnrollHttpBackend for BillingEnrollBackend<C> {
    fn enroll<'a>(
        &'a self,
        request: BillingEnrollHttpRequest<'a>,
    ) -> BillingEnrollHttpFuture<'a, BillingEnrollHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .enroll(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

pub struct BillingApproveTargetBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingApproveTargetBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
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

impl<C: Clock + Send + Sync + 'static> BillingApproveTargetHttpBackend
    for BillingApproveTargetBackend<C>
{
    fn approve<'a>(
        &'a self,
        request: BillingApproveTargetHttpRequest<'a>,
    ) -> BillingApproveTargetHttpFuture<'a, BillingApproveTargetHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .approve_target(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

pub struct BillingPaymentBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<BillingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> BillingPaymentBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<BillingService<C>>,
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

impl<C: Clock + Send + Sync + 'static> BillingPaymentCommandHttpBackend
    for BillingPaymentBackend<C>
{
    fn command<'a>(
        &'a self,
        request: BillingPaymentCommandHttpRequest<'a>,
    ) -> BillingPaymentCommandHttpFuture<'a, BillingPaymentCommandHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let command: PaymentCommand = request.command.into();
            if let Some(customer) = request.platform_customer {
                let mut values = request.headers.get_all("x-erpx-platform-assignment").iter();
                let assignment = values
                    .next()
                    .and_then(|value| value.to_str().ok())
                    .filter(|_| values.next().is_none())
                    .ok_or_else(scope)?;
                let assignment = AssignmentId::new(assignment).map_err(|_| scope())?;
                return self
                    .service
                    .platform_payment_command(
                        request.host,
                        proof,
                        selection,
                        assignment,
                        customer,
                        command,
                    )
                    .await
                    .map_err(business);
            }
            let return_url = payment_return_url(request.host, request.holding_slug);
            self.service
                .payment_command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    command,
                    return_url,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingHoldingTargetHttpBackend
    for BillingTargetBackend<C>
{
    fn target<'a>(
        &'a self,
        request: BillingHoldingTargetHttpRequest<'a>,
    ) -> BillingHoldingTargetHttpFuture<'a, BillingHoldingTargetHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .target_period(request.host, proof, selection, request.month.to_owned())
                .await
                .map_err(business)
        })
    }
}
