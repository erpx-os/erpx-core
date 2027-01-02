//! Native Billing composition HTTP mount. Current Account/Holding authority
//! remains with the selected coordinator; owner ports supply the Billing
//! workspace and cost-review command facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_billing_server::public::access_event::{AccessEvent, record_access_event};
use erpx_billing_server::public::access_event_http::{
    BillingAccessEventHttpBackend, BillingAccessEventHttpFuture, BillingAccessEventHttpRequest,
    BillingAccessEventHttpResponse, BillingOwnerWriteHttpRequest, BillingOwnerWriteHttpResponse,
};
use erpx_billing_server::public::admin_command::{
    PgBillingAdminCommand, execute_assign_target,
    execute_revise_plan,
};
use erpx_billing_server::public::admin_command_http::{
    BillingAdminCommand, BillingAdminCommandHttpBackend, BillingAdminCommandHttpFuture,
    BillingAdminCommandHttpRequest, BillingAdminCommandHttpResponse,
};
use erpx_billing_server::public::approve_target::{ApproveTarget, execute_approve_target_with};
use erpx_billing_server::public::billing_http::{
    BillingCommandHttpRequest, BillingHttpBackend, BillingHttpFuture, BillingHttpResponse,
    BillingWorkspaceHttpRequest,
};
use erpx_billing_server::public::billing_owner_write::{
    BillingOwnerWriteInput, build_owner_write,
};
use erpx_billing_server::public::owner_write_execute::PgBillingOwnerWriteExecutor;
use erpx_billing_server::public::cost::PgBillingCostCommand;
use erpx_billing_server::public::cost::{
    BillingCostCommand, CommandReceipt, execute_cost_command,
};
use erpx_billing_server::public::enroll::{Enroll, execute_enroll_with_stripe_ports};
use erpx_billing_server::public::enroll_http::{
    BillingEnrollHttpBackend, BillingEnrollHttpFuture, BillingEnrollHttpRequest,
    BillingEnrollHttpResponse,
};
use erpx_billing_server::public::enrollment_command::{
    EnrollmentCommand, PgBillingEnrollmentCommand, execute_enrollment_command,
};
use erpx_billing_server::public::enrollment_command_http::{
    BillingEnrollmentCommand, BillingEnrollmentCommandHttpBackend,
    BillingEnrollmentCommandHttpFuture, BillingEnrollmentCommandHttpRequest,
    BillingEnrollmentCommandHttpResponse,
};
use erpx_billing_server::public::holding_target_http::{
    BillingHoldingTargetHttpBackend, BillingHoldingTargetHttpFuture,
    BillingHoldingTargetHttpRequest, BillingHoldingTargetHttpResponse,
};
use erpx_billing_server::public::invoice::{
    BillingInvoiceCommand, PgBillingInvoiceRepository, execute_invoice_command,
};
use erpx_billing_server::public::invoice_http::{
    BillingInvoiceHttpBackend, BillingInvoiceHttpFuture, BillingInvoiceHttpRequest,
    BillingInvoiceHttpResponse,
};
use erpx_billing_server::public::retry_job::{RetryJob, execute_retry_job};
use erpx_billing_server::public::retry_job_http::{
    BillingRetryJobHttpBackend, BillingRetryJobHttpFuture, BillingRetryJobHttpRequest,
    BillingRetryJobHttpResponse,
};
use erpx_billing_server::public::target::{PgTargetBillingRepository, read_target_billing_period};
use erpx_billing_server::public::target_approve_http::{
    BillingApproveTargetHttpBackend, BillingApproveTargetHttpFuture,
    BillingApproveTargetHttpRequest, BillingApproveTargetHttpResponse,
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
use erpx_billing_server::public::target_rate_command::{RateTarget, execute_rate_target_with};
use erpx_billing_server::public::target_rate_http::{
    BillingRateTargetHttpBackend, BillingRateTargetHttpFuture, BillingRateTargetHttpRequest,
    BillingRateTargetHttpResponse,
};
use erpx_billing_server::public::target_rollout_http::{
    BillingTargetRolloutHttpBackend, BillingTargetRolloutHttpFuture,
    BillingTargetRolloutHttpRequest, BillingTargetRolloutHttpResponse,
};
use erpx_billing_server::public::workspace::PgBillingWorkspace;
use erpx_billing_server::public::workspace::{BillingActor, billing_workspace};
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
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis, UserId,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, RwLock},
};

type Error = PgTransactionError<BusinessError>;

type ForecastBackendFactory = dyn Fn() -> Arc<dyn erpx_billing_server::public::forecast_http::BillingForecastHttpBackend>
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

#[cfg(feature = "private-field-api")]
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

fn forecast_target(
    configuration: &HoldingId,
    platform_customer: &Option<HoldingId>,
) -> Result<HoldingId, BusinessError> {
    match platform_customer {
        Some(customer) if configuration.as_str() == "h003" && customer.as_str() != "h003" => {
            Ok(customer.clone())
        }
        Some(_) => Err(scope()),
        None => Ok(configuration.clone()),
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

fn verify_cost_receipt(receipt: &CommandReceipt) -> Result<(), BusinessError> {
    if receipt.digest.chars().count() != 64
        || !receipt.digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(unavailable());
    }
    let parsed: Value = serde_json::from_str(&receipt.result_json).map_err(|_| unavailable())?;
    if parsed.as_object().is_some_and(|object| {
        object.len() == 1 && object.get("ok").and_then(Value::as_bool) == Some(true)
    }) {
        Ok(())
    } else {
        Err(unavailable())
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn read_options() -> TransactionOptions {
    TransactionOptions::default()
}

fn owner_write_system(headers: &HeaderMap) -> bool {
    let mut values = headers.get_all("x-erpx-owner-write-system").iter();
    let shown = values.next().and_then(|value| value.to_str().ok());
    if values.next().is_some() {
        return false;
    }
    owner_write_proof(
        shown,
        std::env::var("ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET")
            .ok()
            .as_deref(),
    )
}

fn owner_write_proof(shown: Option<&str>, secret: Option<&str>) -> bool {
    let (Some(shown), Some(secret)) = (shown, secret) else {
        return false;
    };
    if secret.is_empty() || shown.len() != secret.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in shown.bytes().zip(secret.bytes()) {
        diff |= left ^ right;
    }
    diff == 0
}

fn owner_write_write(sql: &str) -> bool {
    let head = sql.trim_start();
    !head
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        && !head
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
}

fn owner_write_entitled(
    actor: &BillingActor,
    holding: &HoldingId,
    now: TimestampMillis,
    write: bool,
) -> Result<(), BusinessError> {
    if actor.expires_at.is_some_and(|expires| now.get() >= expires) {
        return Err(scope());
    }
    if actor.platform {
        return if actor.role == "platform_admin" || (!write && actor.role == "platform_auditor") {
            Ok(())
        } else {
            Err(scope())
        };
    }
    if holding.as_str() == "h003"
        || actor.role != "holding_owner"
        || actor.holding_id.as_ref() != Some(holding)
    {
        return Err(scope());
    }
    Ok(())
}

fn owner_write_context(holding: &HoldingId, system: bool) -> Value {
    serde_json::json!({
        "holdingId": holding.as_str(),
        "system": system,
    })
}

fn owner_write_target(slug: &str, configured: &HoldingId) -> Result<HoldingId, BusinessError> {
    HoldingId::new(slug).map_err(|_| unavailable())?;
    Ok(configured.clone())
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

fn holding_actor(current: &AuthorizedWorkContext) -> BillingActor {
    let selected = current.selection();
    let assignment = selected.assignment();
    BillingActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        holding_id: Some(current.holding_id().clone()),
        platform: false,
        role: assignment.role.clone(),
        expires_at: Some(current.expires_at()),
    }
}

async fn platform_actor(
    connection: &mut PgConnection,
    user_id: &UserId,
    session_id: &RecordId,
    session_expires_at: i64,
    now: TimestampMillis,
    assignment_id: Option<&AssignmentId>,
) -> Result<Option<BillingActor>, BusinessError> {
    let row = match assignment_id {
        Some(assignment_id) => sqlx::query(
            "SELECT id, role, valid_until FROM platform_assignments \
                 WHERE id = $1 AND user_id = $2 \
                   AND iam_assignment_active(id, $3) \
                   AND iam_principal_active(user_id, 'platform', $3) \
                   AND NOT EXISTS ( \
                     SELECT 1 FROM iam_revoked_sessions \
                     WHERE session_id = $4 AND company_id = 'platform' \
                       AND user_id = $2 \
                   )",
        )
        .bind(assignment_id.as_str())
        .bind(user_id.as_str())
        .bind(now.get())
        .bind(session_id.as_str())
        .fetch_optional(connection)
        .await
        .map_err(|_| unavailable())?,
        None => sqlx::query(
            "SELECT id, role, valid_until FROM platform_assignments \
                 WHERE user_id = $1 AND revoked_at IS NULL \
                   AND valid_from <= $2 AND valid_until > $2 \
                   AND iam_assignment_active(id, $2) \
                   AND iam_principal_active(user_id, 'platform', $2) \
                   AND NOT EXISTS ( \
                     SELECT 1 FROM iam_revoked_sessions \
                     WHERE session_id = $3 AND company_id = 'platform' \
                       AND user_id = $1 \
                   ) \
                 ORDER BY valid_from DESC, id LIMIT 1",
        )
        .bind(user_id.as_str())
        .bind(now.get())
        .bind(session_id.as_str())
        .fetch_optional(connection)
        .await
        .map_err(|_| unavailable())?,
    };
    let Some(row) = row else {
        return Ok(None);
    };
    let assignment_id: String = row.try_get("id").map_err(|_| unavailable())?;
    let role: String = row.try_get("role").map_err(|_| unavailable())?;
    let valid_until: i64 = row.try_get("valid_until").map_err(|_| unavailable())?;
    Ok(Some(BillingActor {
        user_id: user_id.clone(),
        assignment_id: AssignmentId::new(assignment_id).map_err(|_| unavailable())?,
        holding_id: None,
        platform: true,
        role,
        expires_at: Some(session_expires_at.min(valid_until)),
    }))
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

fn approve_entitled(actor: &BillingActor) -> bool {
    actor.platform && actor.role == "platform_admin"
}

fn rate_entitled(actor: &BillingActor, holding: &HoldingId) -> bool {
    !actor.platform && actor.role == "holding_owner" && actor.holding_id.as_ref() == Some(holding)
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
        let control = self.control.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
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
                        let now = clock.now();
                        let user_id = current.user_id().clone();
                        let session_id = current.session_id().clone();
                        let session_expires_at = current.expires_at();
                        let fallback = holding_actor(current);
                        PgUnitOfWork::new(control)
                            .run_once(TransactionOptions::default(), move |connection| {
                                let holding = holding.clone();
                                Box::pin(async move {
                                    let actor = match platform_actor(
                                        connection,
                                        &user_id,
                                        &session_id,
                                        session_expires_at,
                                        now,
                                        None,
                                    )
                                    .await?
                                    {
                                        Some(actor) => actor,
                                        None => fallback,
                                    };
                                    let mut repository = PgBillingWorkspace::new(connection);
                                    let data =
                                        billing_workspace(&actor, &holding, &mut repository, now)
                                            .await?;
                                    Ok(BillingHttpResponse {
                                        data: serde_json::to_value(data)
                                            .map_err(|_| unavailable())?,
                                        context: actor_context(&actor, &holding)?,
                                    })
                                })
                            })
                            .await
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
                                    let data =
                                        billing_workspace(&actor, &customer, &mut repository, now)
                                            .await?;
                                    Ok(BillingHttpResponse {
                                        data: serde_json::to_value(data)
                                            .map_err(|_| unavailable())?,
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
                        let receipt =
                            execute_cost_command(&actor, &holding, &command, &mut repository, now)
                                .await
                                .map_err(|error| match error {
                                    PgTransactionError::Business(error) => error,
                                    PgTransactionError::Persistence(_) => unavailable(),
                                })?;
                        verify_cost_receipt(&receipt)?;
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
                        let proof = PgTargetBillingRepository::license_proof(
                            actor.user_id.clone(),
                            actor.assignment_id.clone(),
                            holding.clone(),
                            rate_entitled(&actor, &holding),
                        );
                        let mut repository =
                            PgTargetBillingRepository::new_with_license_proof(connection, proof);
                        let receipt = execute_rate_target_with(
                            &actor,
                            &holding,
                            &command,
                            &mut repository,
                            now,
                        )
                        .await?;
                        verify_cost_receipt(&receipt)?;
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
        let control = self.control.clone();
        let command = Arc::new(command);
        let run_holding = holding.clone();
        let authorized = self
            .authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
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
                        let now = clock.now();
                        let user_id = current.user_id().clone();
                        let session_id = current.session_id().clone();
                        let session_expires_at = current.expires_at();
                        let fallback = holding_actor(current);
                        let nested_session_id = session_id.clone();
                        let actor = PgUnitOfWork::new(control)
                            .run_once(TransactionOptions::default(), move |connection| {
                                Box::pin(async move {
                                    match platform_actor(
                                        connection,
                                        &user_id,
                                        &nested_session_id,
                                        session_expires_at,
                                        now,
                                        None,
                                    )
                                    .await?
                                    {
                                        Some(actor) => Ok(actor),
                                        None => Ok(fallback),
                                    }
                                })
                            })
                            .await?;
                        Ok((actor, session_id, session_expires_at))
                    })
                },
            )
            .await?;
        let (actor, session_id, session_expires_at) = authorized;
        let clock = self.clock.clone();
        PgUnitOfWork::new(self.control.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                let holding = run_holding.clone();
                Box::pin(async move {
                    let now = clock.now();
                    let actor = if actor.platform {
                        let user_id = actor.user_id.clone();
                        let assignment_id = actor.assignment_id.clone();
                        match platform_actor(
                            connection,
                            &user_id,
                            &session_id,
                            session_expires_at,
                            now,
                            Some(&assignment_id),
                        )
                        .await?
                        {
                            Some(actor) => actor,
                            None => return Err(scope().into()),
                        }
                    } else {
                        actor
                    };
                    let mut repository = PgBillingAdminCommand::new(connection);
                    match &*command {
                        BillingAdminCommand::RevisePlan(revise) => {
                            execute_revise_plan(&actor, &holding, revise, &mut repository, now)
                                .await?;
                        }
                        BillingAdminCommand::AssignTarget(assign) => {
                            execute_assign_target(&actor, &holding, assign, &mut repository, now)
                                .await?;
                        }
                    }
                    Ok(BillingAdminCommandHttpResponse {
                        data: serde_json::json!({"ok": true}),
                        context: actor_context(&actor, &holding)?,
                    })
                })
            })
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
                        let proof = PgTargetBillingRepository::license_proof(
                            actor.user_id.clone(),
                            actor.assignment_id.clone(),
                            holding.clone(),
                            approve_entitled(&actor),
                        );
                        let mut repository =
                            PgTargetBillingRepository::new_with_license_proof(connection, proof);
                        let mut customer_port =
                            crate::billing_stripe::CompositionStripeCustomer::from_env()?;
                        execute_approve_target_with(
                            &actor,
                            &holding,
                            &command,
                            &mut repository,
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

    /// Native Billing seat-forecast baseline read on the Control database.
    pub async fn forecast(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        platform_customer: Option<HoldingId>,
    ) -> Result<erpx_billing_server::public::forecast_http::BillingForecastHttpResponse, Error>
    {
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
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let platform_customer = platform_customer.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let target = forecast_target(&holding, &platform_customer)?;
                        let context = if platform_customer.is_some() {
                            let actor = billing_actor(current, connection, now).await?;
                            actor.require_read(&target, now)?;
                            actor_context(&actor, &target)?
                        } else {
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
                            serde_json::json!({
                                "userId": current.user_id().as_str(),
                                "holdingId": holding.as_str(),
                                "companyId": company.as_str(),
                            })
                        };
                        let run_holding = target.clone();
                        let baseline = PgUnitOfWork::new(control)
                            .run(read_options(), move |connection| {
                                let holding = run_holding.clone();
                                Box::pin(async move {
                                    erpx_billing_server::public::forecast_read::read_seat_forecast_baseline(
                                        connection,
                                        &holding,
                                        now.get(),
                                    )
                                    .await
                                })
                            })
                            .await?;
                        let data = serde_json::to_value(baseline).map_err(|_| unavailable())?;
                        Ok(
                            erpx_billing_server::public::forecast_http::BillingForecastHttpResponse {
                                data,
                                context,
                            },
                        )
                    })
                },
            )
            .await
    }

    async fn owner_write_run(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        target: HoldingId,
        command: BillingOwnerWriteInput,
        execute: bool,
    ) -> Result<BillingOwnerWriteHttpResponse, Error> {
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
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let control = control.clone();
                    let target = target.clone();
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
                        let statement = build_owner_write(&target, &command)?;
                        owner_write_entitled(
                            &actor,
                            &holding,
                            now,
                            owner_write_write(&statement.sql),
                        )?;
                        let data = if execute {
                            PgBillingOwnerWriteExecutor::new(control)
                                .execute(&target, &command)
                                .await?
                        } else {
                            serde_json::to_value(&statement).map_err(|_| unavailable())?
                        };
                        Ok(BillingOwnerWriteHttpResponse {
                            data,
                            context: owner_write_context(&target, false),
                        })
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
                        forecast_company_authority(current.has_permission("manage_erpx.access"))?;
                        let run_holding = holding.clone();
                        let view = PgUnitOfWork::new(control)
                            .run(read_options(), move |connection| {
                                let holding = run_holding.clone();
                                let month = month.clone();
                                let now = clock.now();
                                Box::pin(async move {
                                    read_target_billing_period(connection, &holding, &month, now)
                                        .await
                                })
                            })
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
            ))
                as Arc<dyn erpx_billing_server::public::forecast_http::BillingForecastHttpBackend>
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
                return self
                    .service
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

    /// One owner-wide write. Browser calls run the Holding authorizer and
    /// bind the session actor to this backend's Holding; system calls carry
    /// the configured secret proof header instead.
    fn owner_write<'a>(
        &'a self,
        request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingOwnerWriteHttpResponse> {
        Box::pin(async move {
            let holding = owner_write_target(request.holding_slug, self.service.holding())?;
            if owner_write_system(request.headers) {
                let statement = build_owner_write(&holding, request.command)?;
                let data = serde_json::to_value(&statement).map_err(|_| unavailable())?;
                return Ok(BillingOwnerWriteHttpResponse {
                    data,
                    context: owner_write_context(&holding, true),
                });
            }
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .owner_write_run(
                    request.host,
                    proof,
                    selection,
                    holding,
                    request.command.clone(),
                    false,
                )
                .await
                .map_err(business)
        })
    }

    fn execute_owner_write<'a>(
        &'a self,
        request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, Option<BillingOwnerWriteHttpResponse>> {
        Box::pin(async move {
            let holding = owner_write_target(request.holding_slug, self.service.holding())?;
            if owner_write_system(request.headers) {
                let _ = build_owner_write(&holding, request.command)?;
                let executor = PgBillingOwnerWriteExecutor::new(self.service.control.clone());
                let data = executor.execute(&holding, request.command).await?;
                return Ok(Some(BillingOwnerWriteHttpResponse {
                    data,
                    context: owner_write_context(&holding, true),
                }));
            }
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .owner_write_run(
                    request.host,
                    proof,
                    selection,
                    holding,
                    request.command.clone(),
                    true,
                )
                .await
                .map(Some)
                .map_err(business)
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
                    request.platform_customer.clone(),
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

impl<C: Clock + Send + Sync + 'static> BillingAdminCommandHttpBackend for BillingAdminBackend<C> {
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
                .approve_target(request.host, proof, move || Ok(selection), request.command)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> BillingHoldingTargetHttpBackend for BillingTargetBackend<C> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_billing_server::public::billing_owner_write::BillingOwnerWriteInput;
    use erpx_billing_server::public::cost::RecordCost;

    #[test]
    fn trusted_storage_limit_defaults_and_rejects_invalid_deployment_values() {
        assert_eq!(parse_beta_storage_limit(None).unwrap(), 1_073_741_824);
        assert_eq!(
            parse_beta_storage_limit(Some(" 20000000000 ")).unwrap(),
            20_000_000_000
        );
        for invalid in ["", "0", "-1", "abc", "1.5", "9007199254740992"] {
            let error = parse_beta_storage_limit(Some(invalid))
                .expect_err("invalid trusted storage caps fail closed");
            assert_eq!(error.code, "BILLING_UNAVAILABLE");
        }
    }

    #[test]
    fn owner_write_proof_requires_the_exact_configured_secret() {
        assert!(owner_write_proof(Some("s3cr3t-value"), Some("s3cr3t-value")));
        assert!(!owner_write_proof(Some("1"), Some("s3cr3t-value")));
        assert!(!owner_write_proof(
            Some("s3cr3t-value"),
            Some("s3cr3t-value!")
        ));
        assert!(!owner_write_proof(Some("s3cr3t-value"), None));
        assert!(!owner_write_proof(Some(""), Some("")));
        assert!(!owner_write_proof(None, Some("s3cr3t-value")));
    }

    #[test]
    fn forecast_target_binds_platform_read_to_the_customer_holding() {
        let configuration = HoldingId::new("h003").unwrap();
        let customer = HoldingId::new("h001").unwrap();
        assert_eq!(
            forecast_target(&configuration, &Some(customer.clone())).unwrap(),
            customer
        );
        assert_eq!(forecast_target(&customer, &None).unwrap(), customer);
        assert!(
            forecast_target(&HoldingId::new("h001").unwrap(), &Some(customer.clone())).is_err()
        );
        assert!(
            forecast_target(&configuration, &Some(HoldingId::new("h003").unwrap())).is_err()
        );
    }

    #[test]
    fn owner_write_entitled_binds_actor_to_the_configured_holding() {
        let now = TimestampMillis::new(100);
        let actor = |platform: bool, role: &str, holding_id: Option<&str>, expires_at: Option<i64>| {
            BillingActor {
                user_id: erpx_platform_shared_server::public::UserId::new("u001").unwrap(),
                assignment_id: AssignmentId::new("a001").unwrap(),
                holding_id: holding_id.map(|value| HoldingId::new(value).unwrap()),
                platform,
                role: role.to_owned(),
                expires_at,
            }
        };
        let customer = HoldingId::new("h001").unwrap();
        let erpx = HoldingId::new("h003").unwrap();
        assert!(owner_write_entitled(&actor(true, "platform_admin", None, None), &erpx, now, true).is_ok());
        assert!(owner_write_entitled(&actor(true, "platform_auditor", None, None), &erpx, now, false).is_ok());
        assert!(owner_write_entitled(&actor(true, "platform_auditor", None, None), &erpx, now, true).is_err());
        assert!(owner_write_entitled(&actor(false, "holding_owner", Some("h001"), None), &customer, now, true).is_ok());
        assert!(owner_write_entitled(&actor(false, "holding_owner", Some("h002"), None), &customer, now, false).is_err());
        assert!(owner_write_entitled(&actor(false, "holding_owner", Some("h001"), None), &erpx, now, false).is_err());
        assert!(owner_write_entitled(&actor(true, "platform_admin", None, Some(100)), &erpx, now, false).is_err());
    }

    #[test]
    fn owner_write_write_classifies_only_select_and_with_as_reads() {
        assert!(!owner_write_write("SELECT * FROM billing_accounts"));
        assert!(!owner_write_write("  with x AS (SELECT 1) SELECT * FROM x"));
        assert!(owner_write_write("UPDATE billing_accounts SET version=version+1"));
        assert!(owner_write_write("INSERT INTO billing_jobs VALUES($1)"));
    }

    #[test]
    fn owner_write_context_keeps_exact_holding_and_system_shape() {
        let holding = HoldingId::new("h001").unwrap();
        assert_eq!(
            owner_write_context(&holding, true),
            serde_json::json!({"holdingId": "h001", "system": true})
        );
        assert_eq!(
            owner_write_context(&holding, false),
            serde_json::json!({"holdingId": "h001", "system": false})
        );
    }

    #[test]
    fn owner_write_guard_rejects_erpx_and_unknown_kind_before_execution() {
        let command = BillingOwnerWriteInput {
            kind: "retain_customer".to_owned(),
            values: vec![serde_json::json!("cust-1"), serde_json::json!("h003")],
            now: 1,
        };
        let holding = HoldingId::new("h003").unwrap();
        let error = build_owner_write(&holding, &command).unwrap_err();
        assert_eq!(error.code, "ERPX_NOT_CUSTOMER");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let unknown = BillingOwnerWriteInput {
            kind: "not_a_kind".to_owned(),
            values: vec![],
            now: 1,
        };
        let holding = HoldingId::new("h001").unwrap();
        let error = build_owner_write(&holding, &unknown).unwrap_err();
        assert_eq!(error.code, "BILLING_OWNER_WRITE_INVALID");
    }

    #[tokio::test]
    async fn owner_write_guard_accepts_allow_listed_kind_for_customer_holding() {
        let command = BillingOwnerWriteInput {
            kind: "retain_customer".to_owned(),
            values: vec![serde_json::json!("h001"), serde_json::json!("cust-1")],
            now: 1,
        };
        let holding = HoldingId::new("h001").unwrap();
        let statement = build_owner_write(&holding, &command).unwrap();
        assert!(statement.sql.starts_with("UPDATE billing_accounts"));
        assert_eq!(statement.values.len(), 2);
    }

    #[test]
    fn owner_write_target_uses_the_configured_holding_not_the_url_slug() {
        let configured = HoldingId::new("h001").unwrap();
        let target = owner_write_target("acme", &configured).unwrap();
        assert_eq!(target.as_str(), "h001");
        let command = BillingOwnerWriteInput {
            kind: "retain_customer".to_owned(),
            values: vec![serde_json::json!("h001"), serde_json::json!("cust-1")],
            now: 1,
        };
        assert!(build_owner_write(&target, &command).is_ok());
        let slug = HoldingId::new("acme").unwrap();
        assert_eq!(
            build_owner_write(&slug, &command).unwrap_err().code,
            "BILLING_OWNER_WRITE_INVALID"
        );
        let erpx = HoldingId::new("h003").unwrap();
        let target = owner_write_target("erpx", &erpx).unwrap();
        assert_eq!(target.as_str(), "h003");
        assert_eq!(
            build_owner_write(&target, &command).unwrap_err().code,
            "ERPX_NOT_CUSTOMER"
        );
        assert!(owner_write_target("", &configured).is_err());
    }

    #[test]
    fn approve_entitled_derives_only_from_platform_admin_administrator() {
        let actor = |platform: bool, role: &str| BillingActor {
            user_id: erpx_platform_shared_server::public::UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: None,
            platform,
            role: role.to_owned(),
            expires_at: None,
        };
        assert!(approve_entitled(&actor(true, "platform_admin")));
        assert!(!approve_entitled(&actor(true, "platform_auditor")));
        assert!(!approve_entitled(&actor(true, "holding_owner")));
        assert!(!approve_entitled(&actor(false, "platform_admin")));
        assert!(!approve_entitled(&actor(false, "holding_owner")));
    }

    #[test]
    fn rate_entitled_requires_bound_holding_owner() {
        let holding = HoldingId::new("h001").unwrap();
        let actor = |platform: bool, role: &str, holding_id: Option<&str>| BillingActor {
            user_id: erpx_platform_shared_server::public::UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: holding_id.map(|value| HoldingId::new(value).unwrap()),
            platform,
            role: role.to_owned(),
            expires_at: None,
        };
        assert!(rate_entitled(
            &actor(false, "holding_owner", Some("h001")),
            &holding
        ));
        assert!(!rate_entitled(
            &actor(false, "holding_owner", Some("h002")),
            &holding
        ));
        assert!(!rate_entitled(
            &actor(false, "holding_owner", None),
            &holding
        ));
        assert!(!rate_entitled(
            &actor(true, "holding_owner", Some("h001")),
            &holding
        ));
        assert!(!rate_entitled(
            &actor(false, "platform_admin", Some("h001")),
            &holding
        ));
    }

    fn record(
        category: &str,
        amount_satang: i64,
        simulated: bool,
        evidence_id: Option<&str>,
        original_invoice_id: Option<&str>,
    ) -> RecordCost {
        use erpx_platform_shared_server::public::{CommandKey, RecordId};
        RecordCost {
            key: CommandKey::new("key-0001").unwrap(),
            expected_version: 0,
            reason: "review".to_owned(),
            period_id: RecordId::new("p001").unwrap(),
            cost_id: None,
            category: category.to_owned(),
            amount_satang,
            service_start: 1,
            service_end: 2,
            note: "note".to_owned(),
            simulated,
            evidence_id: evidence_id.map(|id| RecordId::new(id).unwrap()),
            original_invoice_id: original_invoice_id.map(|id| RecordId::new(id).unwrap()),
        }
    }

    #[test]
    fn record_cost_domain_requires_evidence_for_every_actual_category() {
        for (category, original) in [
            ("hosting", None),
            ("storage", None),
            ("provider_ai", None),
            ("adjustment", Some("i001")),
        ] {
            let error =
                record(category, 100, false, None, original).validate().unwrap_err();
            assert_eq!(error.code, "EVIDENCE_REQUIRED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert!(record("provider_ai", 100, true, None, None).validate().is_ok());
        assert!(record("provider_ai", 100, false, Some("e001"), None)
            .validate()
            .is_ok());
        assert!(record("hosting", 0, false, Some("e001"), None).validate().is_ok());
        assert!(record("adjustment", -5, false, Some("e001"), Some("i001"))
            .validate()
            .is_ok());
    }

    #[test]
    fn record_cost_domain_rejects_invalid_charge_shape() {
        for invalid in [
            record("unknown", 100, false, Some("e001"), None),
            record("hosting", -1, false, Some("e001"), None),
            record("provider_ai", 100_000_001, false, Some("e001"), None),
            record("adjustment", -5, false, Some("e001"), None),
        ] {
            assert!(invalid.validate().is_err());
        }
    }

    #[test]
    fn read_options_reject_session_lock_and_index_preference() {
        let options = read_options();
        assert!(options.session_lock.is_none());
        assert!(!options.prefer_indexed_reads);
    }

    #[test]
    fn verify_cost_receipt_binds_digest_and_ok_result() {
        let receipt = CommandReceipt {
            digest: "a".repeat(64),
            result_json: "{\"ok\":true}".to_owned(),
        };
        assert!(verify_cost_receipt(&receipt).is_ok());
        for bad in [
            CommandReceipt {
                digest: "abc".to_owned(),
                result_json: "{\"ok\":true}".to_owned(),
            },
            CommandReceipt {
                digest: "z".repeat(64),
                result_json: "{\"ok\":true}".to_owned(),
            },
            CommandReceipt {
                digest: "a".repeat(64),
                result_json: "{\"ok\":false}".to_owned(),
            },
            CommandReceipt {
                digest: "a".repeat(64),
                result_json: "not-json".to_owned(),
            },
        ] {
            let error = verify_cost_receipt(&bad).unwrap_err();
            assert_eq!(error.code, "BILLING_UNAVAILABLE");
        }
    }
}
