//! Native Commercial company package HTTP mount. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply Company
//! package overview and purchase admission facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::package_review::{
    PackageLifecycleReviewSigner, PackageReviewActor, PgPackageLifecycleReview,
};
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, CompanyPackageOverview, CompanyPackageReadHttpBackend,
    CompanyPackageReadHttpFuture, CompanyPackageReadHttpKind, CompanyPackageReadHttpRequest,
    CompanyPackageReadHttpResponse, CompanyPackageReadHttpTarget, CompanyPurchaseAdmission,
    CompanyPurchaseAdmissionPort, GrantChange, PackageGrantHttpCommand, PackageGrantHttpFuture,
    PackageGrantHttpRequest, PackageGrantHttpResponse, PackageGrantsHttpBackend,
    PgCompanyPurchaseReader, PgPackageBatchReview, PgPackageGrantCommands, PgPackageGrantPolicy,
    PurchaseRequest, company_package_overview, company_package_router, current_package_catalogue,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    platform_commercial_authority::{
        CurrentPlatformCommercialAuthority, PlatformCommercialOperation,
        verify_current_platform_commercial_authority,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgRequestLease, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis, UserId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMMERCIAL_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCIAL_UNAVAILABLE",
        "The Commercial workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CommercialSources;

impl HoldingWorkSourcePreparation for CommercialSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct CommercialConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl CommercialConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn context(current: &AuthorizedWorkContext) -> Value {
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

pub struct CommercialService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CommercialConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CommercialService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CommercialConfiguration,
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
            module: Some("commercial".into()),
            destination: "commercial".into(),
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

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        kind: CompanyPackageReadHttpKind,
    ) -> Result<CompanyPackageReadHttpResponse, Error>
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
                CommercialSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let catalogue: CommercialCatalogue = current_package_catalogue()
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        let now: TimestampMillis = clock.now();
                        let data = match kind {
                            CompanyPackageReadHttpKind::Overview => {
                                let mut reader = PgCompanyPurchaseReader::new(
                                    current.holding_id().clone(),
                                    current.selection().workspace().company_id.clone(),
                                    connection,
                                    &catalogue,
                                );
                                let overview: CompanyPackageOverview = company_package_overview(
                                    &mut reader,
                                    &catalogue,
                                    &company,
                                    now,
                                )
                                .await
                                .map_err(|error| match error {
                                    PgTransactionError::Business(error) => {
                                        PgTransactionError::Business(error)
                                    }
                                    PgTransactionError::Persistence(_) => {
                                        PgTransactionError::Business(unavailable())
                                    }
                                })?;
                                serde_json::to_value(overview)
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?
                            }
                            CompanyPackageReadHttpKind::Subscriptions => {
                                let mut subscriptions =
                                    erpx_commercial_server::public::subscriptions::PgCompanySubscriptionReader::new(
                                        company.clone(),
                                        connection,
                                    );
                                let read = subscriptions.inspect(now).await?;
                                serde_json::to_value(read)
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?
                            }
                            CompanyPackageReadHttpKind::Admission {
                                capabilities,
                                purpose,
                                mode,
                            } => {
                                let mut reader = PgCompanyPurchaseReader::new(
                                    current.holding_id().clone(),
                                    current.selection().workspace().company_id.clone(),
                                    connection,
                                    &catalogue,
                                );
                                let admission: CompanyPurchaseAdmission = reader
                                    .inspect_admission(
                                        &PurchaseRequest {
                                            capabilities,
                                            purpose,
                                            mode,
                                        },
                                        now,
                                    )
                                    .await
                                    .map_err(|error| match error {
                                        PgTransactionError::Business(error) => {
                                            PgTransactionError::Business(error)
                                        }
                                        PgTransactionError::Persistence(_) => {
                                            PgTransactionError::Business(unavailable())
                                        }
                                    })?;
                                serde_json::to_value(admission)
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?
                            }
                        };
                        Ok(CompanyPackageReadHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct CommercialBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CommercialService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CommercialBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CommercialService<C>>,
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

impl<C: Clock + Send + Sync + 'static> CompanyPackageReadHttpBackend for CommercialBackend<C> {
    fn read<'a>(
        &'a self,
        request: CompanyPackageReadHttpRequest<'a>,
    ) -> CompanyPackageReadHttpFuture<'a, CompanyPackageReadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let kind = request.kind.clone();
            self.service
                .read(request.host, proof, move || Ok(selection), kind)
                .await
                .map_err(business)
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<CompanyPackageReadHttpTarget>) -> Result<axum::Router, BusinessError> {
    company_package_router(targets)
}

/// Composition-owned clock for the Platform Commercial grant unit. The owner
/// application only observes time through this port.
pub struct CommercialClock(Arc<dyn Clock + Send + Sync>);

impl CommercialClock {
    pub fn new(clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self(clock)
    }
}

impl Clock for CommercialClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

/// Exact registered Platform Host, Control authority and target Holding pools.
/// A request body selects the target Holding/Company; it never selects the
/// Platform authority, its role or its permissions.
pub struct CommercialPackageGrantsConfiguration {
    platform_host: String,
    platform_holding: HoldingId,
    platform_slug: String,
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    holdings: BTreeMap<HoldingId, DatabasePool>,
    signer: Arc<PackageLifecycleReviewSigner>,
    clock: Arc<CommercialClock>,
}

impl CommercialPackageGrantsConfiguration {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        platform_host: String,
        platform_holding: HoldingId,
        platform_slug: String,
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        holdings: BTreeMap<HoldingId, DatabasePool>,
        signer: Arc<PackageLifecycleReviewSigner>,
        clock: Arc<CommercialClock>,
    ) -> Self {
        Self {
            platform_host,
            platform_holding,
            platform_slug,
            control,
            policy,
            registry,
            holdings,
            signer,
            clock,
        }
    }
}

pub struct CommercialPackageGrantsBackend {
    configuration: CommercialPackageGrantsConfiguration,
}

impl CommercialPackageGrantsBackend {
    pub fn new(configuration: CommercialPackageGrantsConfiguration) -> Self {
        Self { configuration }
    }
}

impl PackageGrantsHttpBackend for CommercialPackageGrantsBackend {
    fn execute<'a>(
        &'a self,
        request: PackageGrantHttpRequest<'a>,
    ) -> PackageGrantHttpFuture<'a, PackageGrantHttpResponse> {
        Box::pin(async move {
            let inbound =
                parse_inbound_account_request(&self.configuration.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let proof = inbound.into_proof();
            if proof.active.is_none() {
                return Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ));
            }
            let hint = unique_request_header(request.headers, "x-erpx-platform-assignment")?
                .map(str::to_owned);
            let platform_host = self.configuration.platform_host.clone();
            let platform_holding = self.configuration.platform_holding.clone();
            let platform_slug = self.configuration.platform_slug.clone();
            let control = self.configuration.control.clone();
            let policy = self.configuration.policy.clone();
            let registry = self.configuration.registry.clone();
            let holdings = self.configuration.holdings.clone();
            let signer = self.configuration.signer.clone();
            let clock = self.configuration.clock.clone();
            let holding_id = request.holding_id.to_owned();
            let command = request.command;
            PgRequestLease::new(control.clone())
                .run(move |control_connection| {
                    Box::pin(async move {
                        let now = clock.now().get();
                        let operation = if command.is_apply() {
                            PlatformCommercialOperation::Apply
                        } else {
                            PlatformCommercialOperation::Read
                        };
                        let authority = verify_current_platform_commercial_authority(
                            control_connection,
                            &platform_host,
                            proof,
                            (*policy).clone(),
                            registry,
                            &platform_holding,
                            hint.as_deref(),
                            operation,
                            now,
                        )
                        .await?;
                        let context = serde_json::json!({
                            "userId": authority.selected().user_id.as_str(),
                            "holdingId": platform_holding.as_str(),
                            "holdingSlug": platform_slug,
                            "platformAssignmentId": authority.selected().assignment_id.as_str(),
                            "platformRole": authority.selected().role.as_str(),
                            "roleRevision": authority.selected().role_revision,
                        });
                        let holding = HoldingId::new(&holding_id)?;
                        let pool = holdings.get(&holding).ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::NotFound,
                                "HOLDING_NOT_FOUND",
                                "Select an active Holding.",
                            )
                        })?;
                        let company = CompanyId::new(command.company_id())?;
                        let catalogue = current_package_catalogue()?;
                        let data = run_package_grant(
                            pool,
                            &catalogue,
                            &holding,
                            &company,
                            control_connection,
                            &authority,
                            &signer,
                            clock.as_ref(),
                            &command,
                        )
                        .await?;
                        Ok(PackageGrantHttpResponse { data, context })
                    })
                })
                .await
                .map_err(business)
        })
    }
}

struct PlatformPackageGrantPolicy<'a> {
    control: &'a mut PgConnection,
    authority: &'a CurrentPlatformCommercialAuthority,
    clock: &'a CommercialClock,
    holding: HoldingId,
    company: CompanyId,
}

impl<'a> PlatformPackageGrantPolicy<'a> {
    fn new(
        control: &'a mut PgConnection,
        authority: &'a CurrentPlatformCommercialAuthority,
        clock: &'a CommercialClock,
        holding: HoldingId,
        company: CompanyId,
    ) -> Self {
        Self {
            control,
            authority,
            clock,
            holding,
            company,
        }
    }
}

impl PgPackageGrantPolicy for PlatformPackageGrantPolicy<'_> {
    async fn prepare_sources(
        &mut self,
        connection: &mut PgConnection,
        input: &GrantChange,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        // The enclosing owner unit already leases the Commercial authority
        // sources. Legal v1 settlement sources are fenced by the Legal owner
        // on this same unit; every other package keeps today's behaviour.
        if matches!(
            (input.grant.package_id.as_str(), input.grant.package_version),
            ("legal", 1)
        ) {
            erpx_legal_server::public::package_obligations::lock_legal_package_obligation_sources(
                connection,
            )
            .await?;
        } else if erpx_commercial_server::public::package_obligations::has_owner_package_obligation_sources(
            &input.grant.package_id,
            input.grant.package_version,
        ) {
            let actor = crate::commercial_package_settlement::settlement_actor(
                self.authority,
                self.holding.clone(),
                self.company.clone(),
            )?;
            crate::commercial_package_settlement::lock_commercial_settlement_sources(
                connection,
                &[erpx_commercial_server::public::package_obligations::SettlementInput {
                    company_id: input.grant.company_id.clone(),
                    package_id: input.grant.package_id.clone(),
                    package_version: input.grant.package_version,
                }],
                Some(&actor),
            )
            .await?;
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        connection: &mut PgConnection,
        holding: &HoldingId,
        company: &CompanyId,
    ) -> Result<UserId, PgTransactionError<BusinessError>> {
        if holding != &self.holding || company != &self.company {
            return Err(BusinessError::invalid(
                "COMMERCIAL_COMPANY_MISMATCH",
                "The command belongs to another Company.",
            )
            .into());
        }
        self.authority
            .require_current(self.control, self.clock.now().get())
            .await?;
        let context = erpx_organization_server::public::read_company_context(
            &mut erpx_organization_server::public::PgOrganizationReader::new(
                self.holding.clone(),
                connection,
            ),
            company,
        )
        .await?;
        if context.company().id.as_str() != company.as_str() {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "COMMERCIAL_COMPANY_CHANGED",
                "The selected Company changed.",
            )
            .into());
        }
        UserId::new(&self.authority.selected().user_id).map_err(PgTransactionError::from)
    }

    async fn obligations(
        &mut self,
        connection: &mut PgConnection,
        company: &CompanyId,
        package: &str,
    ) -> Result<i64, PgTransactionError<BusinessError>> {
        if package == "legal" && company == &self.company {
            return erpx_legal_server::public::package_obligations::legal_package_obligation_outstanding(
                connection,
                company.as_str(),
                "legal",
                1,
                "legal",
                self.clock.now().get(),
            )
            .await;
        }
        let actor = crate::commercial_package_settlement::settlement_actor(
            self.authority,
            self.holding.clone(),
            self.company.clone(),
        )?;
        crate::commercial_package_settlement::commercial_obligations(
            connection,
            company,
            package,
            1,
            self.clock.now().get(),
            Some(&actor),
        )
        .await
    }
}

/// Preview only. An accidental Apply fails before a grant or review row is
/// staged; the owner batch command never calls these hooks for Preview.
struct PreviewOnlyReview;

impl PgPackageBatchReview for PreviewOnlyReview {
    async fn prepare_sources(
        &mut self,
        _: &mut PgConnection,
        _: &GrantChange,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Ok(())
    }
    async fn verify(
        &mut self,
        _: &mut PgConnection,
        _: &erpx_commercial_server::public::purchases::GrantBatchPreview,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Err(platform_commercial_required().into())
    }
    async fn retain(
        &mut self,
        _: &mut PgConnection,
        _: &erpx_commercial_server::public::purchases::GrantBatchPreview,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Err(platform_commercial_required().into())
    }
}

fn platform_commercial_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLATFORM_COMMERCIAL_REQUIRED",
        "A current Commercial management and MFA lease is required to apply packages.",
    )
}

struct AppliedReview<'a> {
    inner: PgPackageLifecycleReview<'a, CommercialClock>,
    wrote: bool,
}

impl PgPackageBatchReview for AppliedReview<'_> {
    async fn prepare_sources(
        &mut self,
        connection: &mut PgConnection,
        input: &GrantChange,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.inner.prepare_sources(connection, input).await
    }
    async fn verify(
        &mut self,
        connection: &mut PgConnection,
        preview: &erpx_commercial_server::public::purchases::GrantBatchPreview,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.inner.verify(connection, preview).await?;
        self.wrote = true;
        Ok(())
    }
    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        preview: &erpx_commercial_server::public::purchases::GrantBatchPreview,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.inner.retain(connection, preview).await
    }
}

fn review_actor(authority: &CurrentPlatformCommercialAuthority) -> PackageReviewActor {
    let selected = authority.selected();
    PackageReviewActor {
        user_id: selected.user_id.clone(),
        session_id: selected.session_id.clone(),
        assignment_id: selected.assignment_id.clone(),
        role: selected.role.clone(),
        role_revision: selected.role_revision,
    }
}

// ---------- Legacy module-access lease (TS withLegacyModuleAccessLease port) ----------
use sha2::Digest as _;
// Locks precede every source read inside the caller's Holding transaction;
// deadline is the minimum owner transition boundary; assertCurrent rechecks
// witness validity and the snapshot revision before commit.
const PC_LEGACY_LOCK_TIMEOUT: &str = "pc_legacy_lock_timeout";
const PC_LEGACY_TABLE_LOCK: &str = "pc_legacy_table_lock";
const PC_LEGACY_DIRECTORY_STALE: &str = "pc_legacy_directory_stale";
const PC_LEGACY_TRANSITION_DEADLINE: &str = "pc_legacy_transition_deadline";
const PC_LEGACY_COMPANY_EXISTS: &str = "pc_legacy_company_exists";
const PC_LEGACY_ASSIGNMENTS_ROWS: &str = "pc_legacy_assignments_rows";
const PC_LEGACY_WITNESS_VALID: &str = "pc_legacy_witness_valid";
const PC_BETA_ACCESS_POLICY: &str = "pc_beta_access_policy";
const PC_IAM_AUTHORITY_COMPANY: &str = "pc_iam_authority_company";
const PC_STAFF_ACTIVE_PERSON: &str = "pc_staff_active_person";
const PC_STAFF_COMPANY_AUTHORITY: &str = "pc_staff_company_authority";
const SAFE_MAX_I64: i64 = 9_007_199_254_740_991;

fn legacy_stale(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "STALE_LEGACY_PREVIEW", message)
}

fn legacy_company_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COMPANY_NOT_FOUND",
        "Select an active Company.",
    )
}

fn bind_plan_value<'q>(
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: &'q Value,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match value {
        Value::String(text) => query.bind(text.as_str()),
        Value::Number(number) => {
            if let Some(i) = number.as_i64() {
                query.bind(i)
            } else {
                query.bind(number.as_f64().unwrap_or(0.0))
            }
        }
        Value::Bool(flag) => query.bind(*flag),
        _ => query.bind(Option::<String>::None),
    }
}

/// `?` -> `$n` placeholder conversion mirroring
/// `records_preview::placeholders` (platform/composition/src/records_preview.rs):
/// identity/org/operations registries author SQL with `?` binds, sqlx
/// Postgres requires `$n`; sending `?` verbatim is PG 42601.
fn legacy_placeholders(sql: &str) -> String {
    let mut index = 0usize;
    sql.chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect()
}

async fn identity_rows(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
    let plan = erpx_identity_access_server::public::control_read_plan::plan(kind, values)
        .map_err(PgTransactionError::from)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(legacy_placeholders(plan.sql)));
    for value in &plan.values {
        query = bind_plan_value(query, value);
    }
    Ok(query.fetch_all(&mut *connection).await?)
}

async fn identity_first(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    Ok(identity_rows(connection, kind, values).await?.into_iter().next())
}

async fn lock_legacy_module_access(connection: &mut PgConnection) -> Result<(), Error> {
    for kind in [PC_LEGACY_LOCK_TIMEOUT, PC_LEGACY_TABLE_LOCK] {
        identity_rows(connection, kind, &[]).await?;
    }
    let org_lock = erpx_organization_server::public::organization_owner_write::lock_statement(
        "org_lock_legacy_authority",
    )
    .ok_or_else(unavailable)?;
    sqlx::query(org_lock.sql).execute(&mut *connection).await?;
    let people_lock = erpx_people_payroll_server::public::native_command::lock_statement(
        erpx_people_payroll_server::public::native_command::PP_LOCK_TABLE_LEGACY_ACCESS,
    )
    .ok_or_else(unavailable)?;
    sqlx::query(people_lock.sql).execute(&mut *connection).await?;
    let beta_lock = erpx_manage_erpx_server::public::owner_lock_statement(
        erpx_manage_erpx_server::public::ME_LK_BETA_POLICY_SHARE,
    )
    .ok_or_else(unavailable)?;
    sqlx::query(beta_lock.sql).execute(&mut *connection).await?;
    let routine_lock = erpx_operations_server::public::native_operations_plan::lock_plan(
        "operations_lock_legacy_routine_sources",
    )
    .ok_or_else(unavailable)?;
    sqlx::query(routine_lock).execute(&mut *connection).await?;
    Ok(())
}

#[derive(serde::Deserialize)]
struct IamRoleRow {
    permissions: Vec<String>,
    scopes: Vec<String>,
    revision: i64,
}

#[derive(serde::Deserialize)]
struct IamVersionRow {
    version: i64,
}

struct IamAuthorityFacts {
    role: Option<IamRoleRow>,
    member_version: i64,
    hr_version: Option<i64>,
}

fn decode_fact<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    match value {
        Value::String(text) => serde_json::from_str(text).ok(),
        Value::Null => None,
        other => serde_json::from_value(other.clone()).ok(),
    }
}

async fn read_iam_authority_facts(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    role_id: &str,
    now: i64,
) -> Result<IamAuthorityFacts, Error> {
    let values = vec![
        Value::String(company_id.to_owned()),
        Value::String(user_id.to_owned()),
        Value::String(role_id.to_owned()),
        Value::Null,
        Value::Number(now.into()),
    ];
    let row = identity_first(connection, PC_IAM_AUTHORITY_COMPANY, &values)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "IAM_AUTHORITY_UNAVAILABLE",
                "Unable to read current authority.",
            )
        })?;
    use sqlx::Row as _;
    let role_value: Value = row.try_get("role").unwrap_or(Value::Null);
    let member_value: Value = row.try_get("member").unwrap_or(Value::Null);
    let hr_value: Value = row.try_get("hr_appointment").unwrap_or(Value::Null);
    Ok(IamAuthorityFacts {
        role: decode_fact::<IamRoleRow>(&role_value),
        member_version: decode_fact::<IamVersionRow>(&member_value).map(|member| member.version).unwrap_or(0),
        hr_version: decode_fact::<IamVersionRow>(&hr_value).map(|hr| hr.version),
    })
}

fn row_column_value(row: &sqlx::postgres::PgRow, name: &str) -> Value {
    use sqlx::Row as _;
    if let Ok(value) = row.try_get::<Value, _>(name) {
        return value;
    }
    if let Ok(value) = row.try_get::<String, _>(name) {
        return Value::String(value);
    }
    if let Ok(value) = row.try_get::<i64, _>(name) {
        return Value::Number(value.into());
    }
    if let Ok(value) = row.try_get::<bool, _>(name) {
        return Value::Bool(value);
    }
    if let Ok(value) = row.try_get::<Option<String>, _>(name) {
        return value.map_or(Value::Null, Value::String);
    }
    Value::Null
}

fn holding_owner_permission() -> String {
    static PERMISSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PERMISSION
        .get_or_init(|| {
            let document: Value = serde_json::from_str(include_str!(
                "../../../platform/contracts/src/permission-catalog.generated.json"
            ))
            .expect("permission catalogue contract must be valid JSON");
            document
                .as_array()
                .expect("permission catalogue array")
                .iter()
                .find(|entry| {
                    entry.get("namespace").and_then(Value::as_str) == Some("customer")
                        && entry
                            .get("roles")
                            .and_then(Value::as_array)
                            .is_some_and(|roles| {
                                let mut unique: Vec<&str> = roles
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect();
                                unique.sort();
                                unique.dedup();
                                unique == ["holding_owner"]
                            })
                })
                .and_then(|entry| entry.get("id").and_then(Value::as_str))
                .unwrap_or("unavailable")
                .to_owned()
        })
        .clone()
}

async fn legacy_routine_access(
    connection: &mut PgConnection,
    company_id: &str,
    assignment_id: &str,
    user_id: &str,
    now: i64,
) -> Result<erpx_commercial_server::public::purchases::LegacyRoutineAccess, Error> {
    use sqlx::Row as _;
    let staff_rows = identity_rows(
        connection,
        PC_STAFF_ACTIVE_PERSON,
        &[
            Value::String(company_id.to_owned()),
            Value::Number(now.into()),
            Value::Number(now.into()),
            Value::String(user_id.to_owned()),
        ],
    )
    .await?;
    let mut staff: Vec<(String, String)> = Vec::new();
    for row in &staff_rows {
        let get = |name: &str| row_column_value(row, name);
        let engagement_id = get("engagement_id").as_str().unwrap_or_default().to_owned();
        let image = format!(
            "{{\"personId\":{},\"engagementId\":{},\"version\":{},\"companyId\":{},\"branchId\":{},\"departmentId\":{},\"start\":{},\"end\":{}}}",
            serde_json::to_string(get("person_id").as_str().unwrap_or_default()).unwrap(),
            serde_json::to_string(&engagement_id).unwrap(),
            serde_json::to_string(&get("engagement_version")).unwrap(),
            serde_json::to_string(get("company_id").as_str().unwrap_or_default()).unwrap(),
            serde_json::to_string(get("branch_id").as_str().unwrap_or_default()).unwrap(),
            serde_json::to_string(get("department_id").as_str().unwrap_or_default()).unwrap(),
            serde_json::to_string(&get("start_date")).unwrap(),
            serde_json::to_string(&get("end_date")).unwrap(),
        );
        staff.push((engagement_id, image));
    }
    staff.sort_by(|a, b| a.0.cmp(&b.0));
    let owner_row = identity_first(
        connection,
        PC_STAFF_COMPANY_AUTHORITY,
        &[
            Value::String(assignment_id.to_owned()),
            Value::String(company_id.to_owned()),
            Value::String(holding_owner_permission()),
            Value::Number(now.into()),
            Value::Number(now.into()),
        ],
    )
    .await?;
    let owner = owner_row.is_some();
    let template_statement = erpx_operations_server::public::native_operations_read::read_statement(
        erpx_operations_server::public::native_operations_read::RD_LEGACY_ROUTINE_TEMPLATES,
    )
    .ok_or_else(unavailable)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(legacy_placeholders(template_statement.sql)));
    let template_binds = vec![
        Value::String(company_id.to_owned()),
        Value::String(user_id.to_owned()),
        Value::Number(if owner { 1.into() } else { 0.into() }),
    ];
    for value in &template_binds {
        query = bind_plan_value(query, value);
    }
    let template_rows = query.fetch_all(&mut *connection).await?;
    let mut templates: Vec<String> = Vec::new();
    for row in &template_rows {
        let mut fields = Vec::new();
        use sqlx::Column as _;
        for column in row.columns() {
            fields.push(format!(
                "{}:{}",
                serde_json::to_string(column.name()).unwrap(),
                serde_json::to_string(&row_column_value(row, column.name())).unwrap()
            ));
        }
        templates.push(format!("{{{}}}", fields.join(",")));
    }
    let image = format!(
        "{{\"staff\":[{}],\"templates\":[{}]}}",
        staff.iter().map(|(_, entry)| entry.as_str()).collect::<Vec<_>>().join(","),
        templates.join(",")
    );
    Ok(erpx_commercial_server::public::purchases::LegacyRoutineAccess {
        source: "operations/original-routines/v1".to_owned(),
        active_staff: staff_rows.len() == 1,
        retained_templates: template_rows.len() as i64,
        revision: hex::encode(sha2::Sha256::digest(image.as_bytes())),
    })
}

fn legacy_revision_source(
    company_id: &str,
    beta: bool,
    witnesses: &[erpx_commercial_server::public::purchases::LegacyModuleWitness],
) -> String {
    let text = |value: &str| serde_json::to_string(value).unwrap();
    let opt_text = |value: &Option<String>| match value {
        Some(text_value) => text(text_value),
        None => "null".to_owned(),
    };
    let list = |items: &[String]| items.iter().map(|item| text(item)).collect::<Vec<_>>().join(",");
    let witness_rows: Vec<String> = witnesses
        .iter()
        .map(|witness| {
            let mut fields = vec![
                format!("\"assignmentId\":{}", text(&witness.assignment_id)),
                format!("\"assignmentVersion\":{}", witness.assignment_version),
                format!("\"roleId\":{}", text(&witness.role_id)),
                format!("\"roleRevision\":{}", witness.role_revision),
                format!("\"scopeKind\":{}", text(&witness.scope_kind)),
                format!("\"scopeNodeId\":{}", opt_text(&witness.scope_node_id)),
                format!("\"modules\":[{}]", list(&witness.modules)),
                format!("\"validUntil\":{}", witness.valid_until),
                format!("\"identityVersion\":{}", witness.identity_version),
                format!(
                    "\"hrAppointmentVersion\":{}",
                    witness.hr_appointment_version.map_or("null".to_owned(), |version| version.to_string())
                ),
            ];
            if let Some(routine) = &witness.routine_access {
                fields.push(format!(
                    "\"routineAccess\":{{\"source\":{},\"activeStaff\":{},\"retainedTemplates\":{},\"revision\":{}}}",
                    text(&routine.source),
                    routine.active_staff,
                    routine.retained_templates,
                    text(&routine.revision)
                ));
            }
            let compatibility: Vec<String> = witness
                .compatibility
                .iter()
                .map(|proof| {
                    format!(
                        "{{\"label\":{},\"modules\":[{}],\"source\":{}}}",
                        text(&proof.label),
                        list(&proof.modules),
                        text(&proof.source)
                    )
                })
                .collect();
            fields.push(format!("\"compatibility\":[{}]", compatibility.join(",")));
            format!("{{{}}}", fields.join(","))
        })
        .collect();
    format!(
        "{{\"companyId\":{},\"beta\":{},\"witnesses\":[{}]}}",
        text(company_id),
        beta,
        witness_rows.join(",")
    )
}

async fn legacy_company_module_access(
    connection: &mut PgConnection,
    company_id: &str,
    now: i64,
) -> Result<erpx_commercial_server::public::purchases::LegacyCompanyModuleAccess, Error> {

    if identity_first(connection, PC_LEGACY_COMPANY_EXISTS, &[Value::String(company_id.to_owned())])
        .await?
        .is_none()
    {
        return Err(legacy_company_not_found().into());
    }
    let rows = identity_rows(connection, PC_LEGACY_ASSIGNMENTS_ROWS, &[Value::String(company_id.to_owned())]).await?;
    let beta = identity_first(connection, PC_BETA_ACCESS_POLICY, &[Value::String(company_id.to_owned())])
        .await?
        .is_some();
    let mut witnesses = Vec::new();
    for row in &rows {
        let user_id: String = row_column_value(row, "user_id").as_str().unwrap_or_default().to_owned();
        let role_id: String = row_column_value(row, "role").as_str().unwrap_or_default().to_owned();
        let scope_kind: String = row_column_value(row, "scope_kind").as_str().unwrap_or_default().to_owned();
        let facts = read_iam_authority_facts(connection, company_id, &user_id, &role_id, now).await?;
        let Some(role) = &facts.role else { continue };
        if !role.scopes.iter().any(|scope| scope == &scope_kind) {
            continue;
        }
        let permissions = erpx_commercial_server::public::purchases::effective_authority_permissions(
            &role_id,
            &role.permissions,
            facts.hr_version.is_some(),
        );
        let assigned: Vec<String> = match row_column_value(row, "modules_json") {
            Value::Array(items) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
            Value::String(text) => serde_json::from_str::<Vec<String>>(&text).unwrap_or_default(),
            _ => Vec::new(),
        };
        let mut modules = erpx_commercial_server::public::purchases::effective_work_modules(
            &role_id,
            &assigned,
            &permissions,
            beta,
        );
        modules.sort();
        let routine_access = if beta {
            None
        } else {
            let assignment_id: String = row_column_value(row, "id").as_str().unwrap_or_default().to_owned();
            Some(legacy_routine_access(connection, company_id, &assignment_id, &user_id, now).await?)
        };
        let compatibility = if beta {
            Vec::new()
        } else {
            erpx_commercial_server::public::purchases::legacy_module_compatibility(
                &role_id,
                Some(&permissions),
                &scope_kind,
                &modules,
            )
        };
        witnesses.push(erpx_commercial_server::public::purchases::LegacyModuleWitness {
            assignment_id: row_column_value(row, "id").as_str().unwrap_or_default().to_owned(),
            assignment_version: row_column_value(row, "version").as_i64().unwrap_or(0),
            role_id: role_id.clone(),
            role_revision: role.revision,
            scope_kind: scope_kind.clone(),
            scope_node_id: row_column_value(row, "scope_node_id").as_str().map(str::to_owned),
            modules,
            valid_until: row_column_value(row, "valid_until").as_i64().unwrap_or(0),
            identity_version: facts.member_version,
            hr_appointment_version: facts.hr_version,
            compatibility,
            routine_access,
        });
    }
    let revision = hex::encode(sha2::Sha256::digest(
        legacy_revision_source(company_id, beta, &witnesses).as_bytes(),
    ));
    Ok(erpx_commercial_server::public::purchases::LegacyCompanyModuleAccess {
        company_id: company_id.to_owned(),
        beta,
        observed_at: now,
        revision,
        witnesses,
    })
}

pub struct LegacyLease {
    pub facts: erpx_commercial_server::public::purchases::LegacyCompanyModuleAccess,
    pub deadline: i64,
    pub witnesses_json: String,
}

fn legacy_deadline_min(boundaries: &[i64]) -> i64 {
    boundaries.iter().copied().fold(SAFE_MAX_I64, i64::min)
}

async fn legacy_lease_assert_current(
    connection: &mut PgConnection,
    lease: &LegacyLease,
    now: i64,
) -> Result<(), Error> {
    use sqlx::Row as _;
    if now >= lease.deadline {
        return Err(legacy_stale("Legacy access changed or expired. Preview again.").into());
    }
    let row = identity_first(
        connection,
        PC_LEGACY_WITNESS_VALID,
        &[
            Value::Number(lease.deadline.into()),
            Value::String(lease.witnesses_json.clone()),
            Value::String(lease.facts.company_id.clone()),
        ],
    )
    .await?;
    let valid = row
        .as_ref()
        .is_some_and(|row| row.try_get::<bool, _>("valid").unwrap_or(false));
    if !valid || now >= lease.deadline {
        return Err(legacy_stale("Legacy access changed or expired. Preview again.").into());
    }
    let current = legacy_company_module_access(connection, &lease.facts.company_id, now).await?;
    if current.revision != lease.facts.revision || now >= lease.deadline {
        return Err(legacy_stale("The reviewed Company access changed. Preview again.").into());
    }
    Ok(())
}

async fn legacy_lease_snapshot(
    connection: &mut PgConnection,
    company_id: &str,
    now: i64,
) -> Result<LegacyLease, Error> {
    use sqlx::Row as _;
    let stale = identity_first(
        connection,
        PC_LEGACY_DIRECTORY_STALE,
        &[
            Value::String(company_id.to_owned()),
            Value::Number(now.into()),
            Value::Number(now.into()),
            Value::Number((now - 300_000).into()),
        ],
    )
    .await?;
    if stale.is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "LEGACY_DIRECTORY_REFRESH_REQUIRED",
            "Refresh this Company's directory through IAM before reviewing legacy package coverage.",
        )
        .into());
    }
    let window = identity_first(
        connection,
        PC_LEGACY_TRANSITION_DEADLINE,
        &[
            Value::String(company_id.to_owned()),
            Value::String(company_id.to_owned()),
            Value::String(company_id.to_owned()),
            Value::String(company_id.to_owned()),
            Value::String(company_id.to_owned()),
            Value::Number(now.into()),
        ],
    )
    .await?;
    let mut boundaries: Vec<i64> = Vec::new();
    if let Some(row) = &window
        && let Ok(Some(deadline)) = row.try_get::<Option<i64>, _>("deadline") {
            boundaries.push(deadline);
        }
    let org_deadline = {
        let (sql, values) = erpx_organization_server::public::organization_owner_write::owner_statement(
            "org_read_hr_transition_deadline",
            &[
                Value::String(company_id.to_owned()),
                Value::String(company_id.to_owned()),
                Value::Number(now.into()),
            ],
        )?;
        let mut query = sqlx::query(sqlx::AssertSqlSafe(legacy_placeholders(&sql)));
        for value in &values {
            query = bind_plan_value(query, value);
        }
        query
            .fetch_optional(&mut *connection)
            .await?
            .and_then(|row| {
                use sqlx::Row as _;
                row.try_get::<Option<i64>, _>("deadline").ok().flatten()
            })
    };
    if let Some(deadline) = org_deadline {
        boundaries.push(deadline);
    }
    let people = erpx_people_payroll_server::public::native_lane_7::next_legacy_people_transition_on(
        connection,
        company_id,
        now,
    )
    .await
    .map_err(PgTransactionError::from)?;
    if let Some(deadline) = people.deadline {
        boundaries.push(deadline);
    }
    boundaries.push((now / 86_400_000 + 1) * 86_400_000);
    if boundaries.iter().any(|value| !(-SAFE_MAX_I64..=SAFE_MAX_I64).contains(value)) {
        return Err(legacy_stale("Legacy eligibility could not be verified. Preview again.").into());
    }
    let deadline = legacy_deadline_min(&boundaries);
    let facts = legacy_company_module_access(connection, company_id, now).await?;
    let witnesses_json = format!(
        "[{}]",
        facts
            .witnesses
            .iter()
            .map(|witness| format!(
                "{{\"id\":{},\"version\":{}}}",
                serde_json::to_string(&witness.assignment_id).unwrap(),
                witness.assignment_version
            ))
            .collect::<Vec<_>>()
            .join(",")
    );
    let lease = LegacyLease { facts, deadline, witnesses_json };
    legacy_lease_assert_current(connection, &lease, now).await?;
    Ok(lease)
}

struct LegacyReview<'a> {
    signer: &'a PackageLifecycleReviewSigner,
    clock: &'a CommercialClock,
    catalogue: &'a CommercialCatalogue,
    claims: erpx_commercial_server::public::package_review::PackageReviewClaims,
    company_id: String,
    source: Option<LegacyLease>,
    input: erpx_commercial_server::public::purchases::GrantBatch,
    token: String,
    normalized: erpx_commercial_server::public::purchases::NormalizedGrantBatch,
    wrote: bool,
}

impl PgPackageBatchReview for LegacyReview<'_> {
    async fn prepare_sources(
        &mut self,
        connection: &mut PgConnection,
        input: &erpx_commercial_server::public::purchases::GrantChange,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        use sqlx::Connection as _;
        if !connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *connection)
                .await?
                != "serializable"
            || !self.normalized.changes.iter().any(|change| {
                change.expected_version == input.expected_version && change.grant == input.grant
            })
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PACKAGE_REVIEW_INVALID",
                "Preview this Company migration again.",
            )
            .into());
        }
        Ok(())
    }
    async fn verify(
        &mut self,
        connection: &mut PgConnection,
        preview: &erpx_commercial_server::public::purchases::GrantBatchPreview,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        let now = self.clock.now().get();
        self.signer.assert_fresh(&self.claims, now)?;
        if self.source.is_none() {
            self.source = Some(
                legacy_lease_snapshot(connection, &self.company_id, now).await?,
            );
        }
        let facts = &self.source.as_ref().expect("legacy source snapshot").facts;
        if facts.revision != self.claims.authority_revision {
            return Err(legacy_stale("Legacy access changed. Preview this Company again.").into());
        }
        let reviewed = &self.input.changes[0].grant;
        let current = erpx_commercial_server::public::purchases::legacy_package_preview(
            self.catalogue,
            facts,
            &preview.before,
            &erpx_commercial_server::public::purchases::LegacyPackagePreviewInput {
                starts_at: reviewed.starts_at,
                now,
                reason: reviewed.reason.clone(),
                evidence: reviewed.evidence.clone(),
            },
        )
        .map_err(PgTransactionError::from)?;
        let modified = erpx_commercial_server::public::purchases::GrantBatch {
            company_id: self.input.company_id.clone(),
            expected_revision: self.input.expected_revision.clone(),
            idempotency_key: self.input.idempotency_key.clone(),
            changes: current
                .changes
                .iter()
                .map(|change| erpx_commercial_server::public::purchases::BatchChange {
                    expected_version: change.expected_version,
                    grant: change.grant.clone(),
                })
                .collect(),
        };
        let recomputed = erpx_commercial_server::public::package_review::package_review_request_hash(
            self.catalogue,
            &modified,
        )?;
        if !current.blockers.is_empty() || recomputed != self.claims.request_hash {
            return Err(legacy_stale("Legacy coverage changed. Preview this Company again.").into());
        }
        let actor = &self.claims.actor;
        let comparison = serde_json::json!({"source": facts, "before": preview.before, "after": preview.after});
        sqlx::query(
            "INSERT INTO company_package_review_evidence(change_set_id,company_id,actor_id,assignment_id,role_id,role_revision,authority_revision,catalogue_hash,review_hash,reviewed_at,applied_at,comparison_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::jsonb) ON CONFLICT DO NOTHING",
        )
        .bind(&self.input.idempotency_key)
        .bind(&preview.company_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(&actor.role)
        .bind(actor.role_revision)
        .bind(&self.claims.authority_revision)
        .bind(&self.claims.catalogue_hash)
        .bind(hex::encode(sha2::Sha256::digest(self.token.as_bytes())))
        .bind(self.claims.issued_at)
        .bind(now)
        .bind(serde_json::to_string(&comparison).unwrap())
        .execute(connection)
        .await?;
        self.wrote = true;
        Ok(())
    }
    async fn retain(
        &mut self,
        _connection: &mut PgConnection,
        _preview: &erpx_commercial_server::public::purchases::GrantBatchPreview,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.signer.assert_fresh(&self.claims, self.clock.now().get())?;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_package_grant(
    pool: &DatabasePool,
    catalogue: &CommercialCatalogue,
    holding: &HoldingId,
    company: &CompanyId,
    control: &mut PgConnection,
    authority: &CurrentPlatformCommercialAuthority,
    signer: &PackageLifecycleReviewSigner,
    clock: &CommercialClock,
    command: &PackageGrantHttpCommand,
) -> Result<Value, PgTransactionError<BusinessError>> {
    for attempt in 0..4 {
        let mut unit = pool.raw().begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *unit)
            .await?;
        sqlx::query("SET LOCAL lock_timeout='5s'")
            .execute(&mut *unit)
            .await?;
        let outcome: Result<Value, PgTransactionError<BusinessError>> = async {
            let data = match command {
                PackageGrantHttpCommand::Preview(input) => {
                    let mut policy = PlatformPackageGrantPolicy::new(
                        control,
                        authority,
                        clock,
                        holding.clone(),
                        company.clone(),
                    );
                    let preview = PgPackageGrantCommands::new(
                        holding.clone(),
                        company.clone(),
                        &mut unit,
                        catalogue,
                        &mut policy,
                        clock,
                    )
                    .preview(input)
                    .await?;
                    serde_json::json!({
                        "before": preview.before,
                        "after": preview.after,
                        "expectedVersion": preview.expected_version,
                    })
                }
                PackageGrantHttpCommand::Apply(input) => {
                    let mut policy = PlatformPackageGrantPolicy::new(
                        control,
                        authority,
                        clock,
                        holding.clone(),
                        company.clone(),
                    );
                    let grant = PgPackageGrantCommands::new(
                        holding.clone(),
                        company.clone(),
                        &mut unit,
                        catalogue,
                        &mut policy,
                        clock,
                    )
                    .apply(input)
                    .await?;
                    serde_json::to_value(grant)
                        .map_err(|_| PersistenceError::new("COMMERCIAL_REPLY_INVALID"))?
                }
                PackageGrantHttpCommand::PreviewBatch(input) => {
                    let comparison = {
                        let mut policy = PlatformPackageGrantPolicy::new(
                            control,
                            authority,
                            clock,
                            holding.clone(),
                            company.clone(),
                        );
                        PgPackageGrantCommands::new(
                            holding.clone(),
                            company.clone(),
                            &mut unit,
                            catalogue,
                            &mut policy,
                            clock,
                        )
                        .preview_batch(input, &mut PreviewOnlyReview)
                        .await?
                    };
                    let review = signer.issue(
                        catalogue,
                        review_actor(authority),
                        holding.as_str(),
                        input,
                        &input.expected_revision,
                        clock.now().get(),
                    )?;
                    serde_json::json!({
                        "comparison": comparison,
                        "request": input,
                        "review": review,
                    })
                }
                PackageGrantHttpCommand::ApplyBatch { input, token } => {
                    let actor = review_actor(authority);
                    let mut review = AppliedReview {
                        inner: PgPackageLifecycleReview::new(
                            signer,
                            clock,
                            catalogue,
                            &actor,
                            holding.as_str(),
                            input,
                            token,
                        )?,
                        wrote: false,
                    };
                    let result = {
                        let mut policy = PlatformPackageGrantPolicy::new(
                            control,
                            authority,
                            clock,
                            holding.clone(),
                            company.clone(),
                        );
                        PgPackageGrantCommands::new(
                            holding.clone(),
                            company.clone(),
                            &mut unit,
                            catalogue,
                            &mut policy,
                            clock,
                        )
                        .apply_batch(input, &mut review)
                        .await?
                    };
                    if review.wrote {
                        review.retain(&mut unit, &result).await?;
                    }
                    erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects(
                        &mut unit,
                    )
                    .await?;
                    serde_json::json!({ "receipt": result })
                }
                PackageGrantHttpCommand::LegacyPreview(input) => {
                    lock_legacy_module_access(&mut unit).await?;
                    {
                        let mut policy = PlatformPackageGrantPolicy::new(
                            control,
                            authority,
                            clock,
                            holding.clone(),
                            company.clone(),
                        );
                        policy.authorize(&mut unit, holding, company).await?;
                    }
                    let now = clock.now().get();
                    let lease = legacy_lease_snapshot(&mut unit, company.as_str(), now).await?;
                    let before = {
                        let mut reader = PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            &mut unit,
                            catalogue,
                        );
                        use erpx_commercial_server::public::purchases::CompanyPurchaseReadPort as _;
                        reader.read(company).await?.grants
                    };
                    let comparison = erpx_commercial_server::public::purchases::legacy_package_preview(
                        catalogue,
                        &lease.facts,
                        &before,
                        &erpx_commercial_server::public::purchases::LegacyPackagePreviewInput {
                            starts_at: now,
                            now,
                            reason: input.reason.clone(),
                            evidence: input.evidence.clone(),
                        },
                    )
                    .map_err(PgTransactionError::from)?;
                    if !comparison.blockers.is_empty() || comparison.changes.is_empty() {
                        legacy_lease_assert_current(&mut unit, &lease, clock.now().get()).await?;
                        serde_json::json!({"comparison": comparison, "request": null, "review": null})
                    } else {
                        let request = erpx_commercial_server::public::purchases::GrantBatch {
                            company_id: company.as_str().to_owned(),
                            expected_revision: erpx_commercial_server::public::purchases::package_grant_revision(
                                company.as_str(),
                                &before,
                            )?,
                            idempotency_key: uuid::Uuid::new_v4().to_string(),
                            changes: comparison
                                .changes
                                .iter()
                                .map(|change| erpx_commercial_server::public::purchases::BatchChange {
                                    expected_version: change.expected_version,
                                    grant: change.grant.clone(),
                                })
                                .collect(),
                        };
                        {
                            let mut policy = PlatformPackageGrantPolicy::new(
                                control,
                                authority,
                                clock,
                                holding.clone(),
                                company.clone(),
                            );
                            PgPackageGrantCommands::new(
                                holding.clone(),
                                company.clone(),
                                &mut unit,
                                catalogue,
                                &mut policy,
                                clock,
                            )
                            .preview_batch(&request, &mut PreviewOnlyReview)
                            .await?;
                        }
                        legacy_lease_assert_current(&mut unit, &lease, clock.now().get()).await?;
                        let legacy_signer = signer.legacy_migration()?;
                        let review = legacy_signer.issue(
                            catalogue,
                            review_actor(authority),
                            holding.as_str(),
                            &request,
                            &lease.facts.revision,
                            clock.now().get(),
                        )?;
                        serde_json::json!({"comparison": comparison, "request": request, "review": review})
                    }
                }
                PackageGrantHttpCommand::LegacyApply { input, token } => {
                    let actor = review_actor(authority);
                    let legacy_signer = signer.legacy_migration()?;
                    let claims = legacy_signer.read(
                        token,
                        catalogue,
                        &actor,
                        holding.as_str(),
                        input,
                        clock.now().get(),
                    )?;
                    lock_legacy_module_access(&mut unit).await?;
                    // The retained migrator takes the lease snapshot
                    // lazily inside the review verify callback
                    // (`source = await readSource()`), which
                    // apply_batch skips entirely when it replays an
                    // already-committed receipt. Snapshotting here
                    // would throw stale (e.g. directory refresh
                    // required) instead of recovering the receipt.
                    let normalized =
                        erpx_commercial_server::public::purchases::normalize_grant_batch(
                            catalogue, input,
                        )?;
                    let mut legacy_review = LegacyReview {
                        signer: &legacy_signer,
                        clock,
                        catalogue,
                        claims: claims.clone(),
                        company_id: company.as_str().to_owned(),
                        source: None,
                        input: input.clone(),
                        token: token.clone(),
                        normalized,
                        wrote: false,
                    };
                    let result = {
                        let mut policy = PlatformPackageGrantPolicy::new(
                            control,
                            authority,
                            clock,
                            holding.clone(),
                            company.clone(),
                        );
                        PgPackageGrantCommands::new(
                            holding.clone(),
                            company.clone(),
                            &mut unit,
                            catalogue,
                            &mut policy,
                            clock,
                        )
                        .apply_batch(input, &mut legacy_review)
                        .await?
                    };
                    if legacy_review.wrote {
                        legacy_review.retain(&mut unit, &result).await?;
                    }
                    erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects(
                        &mut unit,
                    )
                    .await?;
                    {
                        let mut policy = PlatformPackageGrantPolicy::new(
                            control,
                            authority,
                            clock,
                            holding.clone(),
                            company.clone(),
                        );
                        policy.authorize(&mut unit, holding, company).await?;
                    }
                    if let Some(source) = &legacy_review.source {
                        legacy_lease_assert_current(&mut unit, source, clock.now().get()).await?;
                        legacy_signer.assert_fresh(&claims, clock.now().get())?;
                    }
                    {
                        let mut policy = PlatformPackageGrantPolicy::new(
                            control,
                            authority,
                            clock,
                            holding.clone(),
                            company.clone(),
                        );
                        policy.authorize(&mut unit, holding, company).await?;
                    }
                    serde_json::json!({ "receipt": result })
                }
            };
            authority
                .require_current(control, clock.now().get())
                .await?;
            unit.commit().await?;
            Ok(data)
        }
        .await;
        match outcome {
            Ok(data) => return Ok(data),
            Err(PgTransactionError::Persistence(error)) if error.retryable() && attempt < 3 => {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(PersistenceError::new("PACKAGE_GRANT_RETRY_EXHAUSTED").into())
}

#[allow(dead_code)]
fn _package_grant_router(
    targets: Vec<erpx_commercial_server::public::purchases::PackageGrantsHttpTarget>,
) -> Result<axum::Router, BusinessError> {
    erpx_commercial_server::public::purchases::package_grants_router(targets)
}

#[cfg(test)]
mod legacy_lease_tests {
    use super::*;
    use erpx_commercial_server::public::purchases::{
        LegacyModuleCompatibility, LegacyModuleWitness, LegacyRoutineAccess,
    };

    #[test]
    fn lease_deadline_min_and_safe_bounds() {
        assert_eq!(legacy_deadline_min(&[]), SAFE_MAX_I64);
        assert_eq!(legacy_deadline_min(&[SAFE_MAX_I64]), SAFE_MAX_I64);
        assert_eq!(legacy_deadline_min(&[500, 300, 400]), 300);
        assert_eq!(legacy_deadline_min(&[SAFE_MAX_I64, 42]), 42);
    }

    /// Revision canonicalization matches the TS `JSON.stringify` oracle
    /// (bun harness output pinned below) including routineAccess key order.
    #[test]
    fn lease_revision_source_matches_typescript_canonical_json() {
        let witnesses = vec![
            LegacyModuleWitness {
                assignment_id: "asg-1".into(),
                assignment_version: 2,
                role_id: "sales_operator".into(),
                role_revision: 5,
                scope_kind: "holding".into(),
                scope_node_id: None,
                modules: vec!["sales".into(), "crm".into()],
                valid_until: 1893456000000,
                identity_version: 7,
                hr_appointment_version: None,
                compatibility: vec![LegacyModuleCompatibility {
                    label: "commerce".into(),
                    modules: vec!["sales".into()],
                    source: "published-permission-policy/v1".into(),
                }],
                routine_access: Some(LegacyRoutineAccess {
                    source: "operations/original-routines/v1".into(),
                    active_staff: true,
                    retained_templates: 3,
                    revision: "abc123".into(),
                }),
            },
            LegacyModuleWitness {
                assignment_id: "asg-2".into(),
                assignment_version: 1,
                role_id: "hr_admin".into(),
                role_revision: 9,
                scope_kind: "branch".into(),
                scope_node_id: Some("branch-1".into()),
                modules: Vec::new(),
                valid_until: 1893456000000,
                identity_version: 0,
                hr_appointment_version: Some(4),
                compatibility: Vec::new(),
                routine_access: None,
            },
        ];
        let source = legacy_revision_source("company-1", false, &witnesses);
        let expected = r#"{"companyId":"company-1","beta":false,"witnesses":[{"assignmentId":"asg-1","assignmentVersion":2,"roleId":"sales_operator","roleRevision":5,"scopeKind":"holding","scopeNodeId":null,"modules":["sales","crm"],"validUntil":1893456000000,"identityVersion":7,"hrAppointmentVersion":null,"routineAccess":{"source":"operations/original-routines/v1","activeStaff":true,"retainedTemplates":3,"revision":"abc123"},"compatibility":[{"label":"commerce","modules":["sales"],"source":"published-permission-policy/v1"}]},{"assignmentId":"asg-2","assignmentVersion":1,"roleId":"hr_admin","roleRevision":9,"scopeKind":"branch","scopeNodeId":"branch-1","modules":[],"validUntil":1893456000000,"identityVersion":0,"hrAppointmentVersion":4,"compatibility":[]}]}"#;
        assert_eq!(source, expected);
        assert_eq!(
            hex::encode(sha2::Sha256::digest(source.as_bytes())),
            "cd5d4bd1669a88964b3f0cc954766dec74e21293125be5f0b4137d698aa9267b"
        );
    }
    struct ApplyClock(i64);

    impl Clock for ApplyClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    /// Synthetic policy double (precedent:
    /// tests/integration/commercial/rust-package-grants-postgres.test.rs).
    struct GrantPolicyStub;

    impl PgPackageGrantPolicy for GrantPolicyStub {
        async fn prepare_sources(
            &mut self,
            _: &mut PgConnection,
            _: &GrantChange,
        ) -> Result<(), Error> {
            Ok(())
        }
        async fn authorize(
            &mut self,
            _: &mut PgConnection,
            _: &HoldingId,
            _: &CompanyId,
        ) -> Result<UserId, Error> {
            UserId::new("synthetic-actor").map_err(Error::from)
        }
        async fn obligations(
            &mut self,
            _: &mut PgConnection,
            _: &CompanyId,
            _: &str,
        ) -> Result<i64, Error> {
            Ok(0)
        }
    }

    /// Replica of the LegacyApply arm steps (signer read, locks, snapshot
    /// revision gate, LegacyReview verify/retain, lease assertCurrent,
    /// freshness) with a synthetic policy instead of platform authority.
    async fn apply_legacy_replica(
        unit: &mut PgConnection,
        catalogue: &CommercialCatalogue,
        signer: &PackageLifecycleReviewSigner,
        clock: &CommercialClock,
        request: &erpx_commercial_server::public::purchases::GrantBatch,
        token: &str,
        actor: &PackageReviewActor,
    ) -> Result<erpx_commercial_server::public::purchases::GrantBatchPreview, Error> {
        let claims = signer.read(token, catalogue, actor, "h001", request, clock.now().get())?;
        lock_legacy_module_access(unit).await?;
        let lease = legacy_lease_snapshot(unit, &request.company_id, clock.now().get()).await?;
        if lease.facts.revision != claims.authority_revision {
            return Err(legacy_stale("Legacy access changed. Preview this Company again.").into());
        }
        let normalized =
            erpx_commercial_server::public::purchases::normalize_grant_batch(catalogue, request)?;
        let mut review = LegacyReview {
            signer,
            clock,
            catalogue,
            claims: claims.clone(),
            company_id: request.company_id.clone(),
            source: Some(lease),
            input: request.clone(),
            token: token.to_owned(),
            normalized,
            wrote: false,
        };
        let mut policy = GrantPolicyStub;
        let mut commands = PgPackageGrantCommands::new(
            HoldingId::new("h001")?,
            CompanyId::new(&request.company_id)?,
            unit,
            catalogue,
            &mut policy,
            clock,
        );
        let result = commands.apply_batch(request, &mut review).await?;
        if review.wrote {
            review.retain(unit, &result).await?;
        }
        if let Some(source) = &review.source {
            legacy_lease_assert_current(unit, source, clock.now().get()).await?;
        }
        signer.assert_fresh(&claims, clock.now().get())?;
        Ok(result)
    }

    /// PG-backed lease parity: seeded minimal lease schema (owner with
    /// commerce/iam/people labels + claimant) must snapshot and preview
    /// exactly as the TS integration expectations
    /// (legacy-module-preview.test.ts): owner modules become
    /// [commerce, iam, people, people_payroll], compatibility proves
    /// commerce/iam/people owners, coverage is complete, and mutating the
    /// assignment mid-lease fails assertCurrent with STALE_LEGACY_PREVIEW.
    /// Skips when ERPX_TEST_ADMIN_URL is absent (unit-only environments).
    #[tokio::test]
    async fn legacy_lease_snapshot_and_preview_match_seeded_expectations() {
        use erpx_platform_runtime_server::public::postgres::{
            load_migrations, migrate_database, MigrationTrack,
        };
        use sqlx::{Connection, Row};
        use std::str::FromStr as _;
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options = sqlx::postgres::PgConnectOptions::from_str(&admin_url)
            .expect("valid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert_eq!(admin_options.get_port(), 5432);
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("erpx_dev_rust_{token}");
        assert!(name.starts_with("erpx_dev_rust_") && token.bytes().all(|b| b.is_ascii_hexdigit()));
        let mut admin = sqlx::postgres::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\" TEMPLATE template0")))
            .execute(&mut admin)
            .await
            .unwrap();
        let run = async {
            let config = erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(
                admin_options.clone().database(&name),
            )
            .unwrap();
            let pool = erpx_platform_runtime_server::public::postgres::connect_pool(
                &config,
                erpx_platform_runtime_server::public::postgres::PoolLimits {
                    max_connections: 4,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let files = load_migrations(
                std::path::Path::new("/nonexistent/erpx-migration-root-absent"),
                MigrationTrack::HoldingWrite,
            )
            .await
            .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files).await.unwrap();
            // Real clock, mirroring the TS lease (Date.now default): the
            // witness-valid SQL compares the deadline against
            // clock_timestamp(), so a fixed historical `now` would read stale.
            let now: i64 = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64;
            let mut unit = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *unit).await.unwrap();
            sqlx::query("SET LOCAL lock_timeout='5s'").execute(&mut *unit).await.unwrap();
            // Seed mirrors fixtures/expenses/company.ts seedExpenseCompany
            // (ids fixed instead of generated): 8 members with HR profiles
            // plus reviewer/manager/payer/owner/it grant assignments = 13
            // assignment witnesses, exactly as the TS oracle snapshot.
            for sql_text in [
                "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('legacy-co','company','legacy-co','Legacy Co','legacy-co')",
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES('legacy-co-branch','branch','legacy-co-branch','Branch','legacy-co','legacy-co','legacy-co-branch')",
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES('legacy-co-team','department','legacy-co-team','Department','legacy-co-branch','legacy-co','legacy-co-branch')",
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES('legacy-co-accounts','department','legacy-co-accounts','Accounts','legacy-co-branch','legacy-co','legacy-co-branch')",
                "INSERT INTO staff_levels(id,company_id,code,name,rank,created_at,updated_at) VALUES('legacy-co-level-1','legacy-co','1','Level 1',1,1,1)",
                "INSERT INTO staff_levels(id,company_id,code,name,rank,created_at,updated_at) VALUES('legacy-co-level-5','legacy-co','5','Level 5',5,1,1)",
                "INSERT INTO staff_levels(id,company_id,code,name,rank,created_at,updated_at) VALUES('legacy-co-level-10','legacy-co','10','Level 10',10,1,1)",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-claimant','legacy-co-claimant','employee','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-head','legacy-co-head','people_manager','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-tie','legacy-co-tie','people_manager','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-reviewer','legacy-co-reviewer','employee','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-manager','legacy-co-manager','employee','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-payer','legacy-co-payer','employee','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-owner','legacy-co-owner','holding_owner','[\"commerce\",\"iam\",\"people\"]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-it','legacy-co-it','employee','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-reviewer-finance_preparer','legacy-co-reviewer','finance_preparer','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-manager-finance_approver','legacy-co-manager','finance_approver','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-payer-treasury','legacy-co-payer','treasury','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-owner-people_manager','legacy-co-owner','people_manager','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('grant-legacy-co-it-it_admin','legacy-co-it','it_admin','[]','legacy-co',0,9999999999999,'holding')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-claimant','legacy-co-claimant','legacy-co','claimant','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-claimant','person-legacy-co-claimant','legacy-co','legacy-co-branch','legacy-co-team','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-1')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-head','legacy-co-head','legacy-co','head','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-head','person-legacy-co-head','legacy-co','legacy-co-branch','legacy-co-team','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-5')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-tie','legacy-co-tie','legacy-co','tie','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-tie','person-legacy-co-tie','legacy-co','legacy-co-branch','legacy-co-team','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-5')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-reviewer','legacy-co-reviewer','legacy-co','reviewer','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-reviewer','person-legacy-co-reviewer','legacy-co','legacy-co-branch','legacy-co-accounts','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-1')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-manager','legacy-co-manager','legacy-co','manager','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-manager','person-legacy-co-manager','legacy-co','legacy-co-branch','legacy-co-accounts','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-1')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-payer','legacy-co-payer','legacy-co','payer','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-payer','person-legacy-co-payer','legacy-co','legacy-co-branch','legacy-co-accounts','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-1')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-owner','legacy-co-owner','legacy-co','owner','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-owner','person-legacy-co-owner','legacy-co','legacy-co-branch','legacy-co-accounts','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-10')",
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-legacy-co-it','legacy-co-it','legacy-co','it','TH','fixture',1,1)",
                "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES('eng-legacy-co-it','person-legacy-co-it','legacy-co','legacy-co-branch','legacy-co-accounts','employee','salaried','active','2020-01-01','Team','THB','fixture',1,1,'legacy-co-level-1')",
            ] {
                sqlx::query(sql_text).execute(&mut *unit).await.unwrap();
            }
            lock_legacy_module_access(&mut unit).await.expect("locks");
            let lease = legacy_lease_snapshot(&mut unit, "legacy-co", now).await.expect("snapshot");
            let owner = lease
                .facts
                .witnesses
                .iter()
                .find(|witness| witness.assignment_id == "grant-legacy-co-owner")
                .expect("owner witness");
            assert_eq!(owner.modules, vec!["commerce", "iam", "people", "people_payroll"]);
            assert!(owner.compatibility.iter().any(|proof| proof.label == "commerce" && proof.modules == vec!["sales", "procurement", "inventory"]));
            assert!(owner.compatibility.iter().any(|proof| proof.label == "iam" && proof.modules == vec!["identity_access"]));
            assert!(owner.compatibility.iter().any(|proof| proof.label == "people" && proof.modules == vec!["people_payroll"]));
            assert_eq!(owner.routine_access.as_ref().map(|access| access.active_staff), Some(true));
            let catalogue = current_package_catalogue().unwrap();
            let preview = erpx_commercial_server::public::purchases::legacy_package_preview(
                &catalogue,
                &lease.facts,
                &[],
                &erpx_commercial_server::public::purchases::LegacyPackagePreviewInput {
                    starts_at: now,
                    now,
                    reason: "Preserve fictional Company access".into(),
                    evidence: "test:standalone-oracle".into(),
                },
            )
            .expect("preview");
            assert!(preview.required_packages.iter().any(|id| id == "sales"));
            assert!(preview.required_packages.iter().any(|id| id == "supply"));
            assert!(preview.required_packages.iter().any(|id| id == "people-payroll"));
            assert!(!preview.required_packages.iter().any(|id| id == "legal"));
            assert!(preview.required_packages.iter().any(|id| id == "work-routines"));
            assert_eq!(lease.facts.witnesses.len(), 13);
            let owner_role = preview
                .roles
                .iter()
                .find(|role| role.assignment_id == "grant-legacy-co-owner")
                .expect("owner role");
            assert_eq!(
                owner_role.purchase_coverage_modules,
                vec!["identity_access", "inventory", "people_payroll", "procurement", "sales"]
            );
            assert!(owner_role.missing_purchased_coverage.is_empty());
            // ---- Apply parity (LegacyApply arm replica) ----
            {
                use sha2::Digest as _;
                let signer = PackageLifecycleReviewSigner::new_legacy_migration(
                    "fictional-commercial-review-secret-for-native-tests",
                )
                .unwrap();
                let actor = PackageReviewActor {
                    user_id: "provider-user".into(),
                    session_id: "sess-1".into(),
                    assignment_id: "asg-9".into(),
                    role: "platform_admin".into(),
                    role_revision: 1,
                };
                // Cross-acceptance vector: TS-issued token reproduced
                // byte-for-byte by the Rust legacy signer (same secret,
                // actor, holding, request, authority revision, issuedAt).
                {
                    let vsigner = PackageLifecycleReviewSigner::new_legacy_migration(
                        "g5-legacy-test-secret-0123456789abcdef",
                    )
                    .unwrap();
                    let vactor = PackageReviewActor {
                        user_id: "user-1".into(),
                        session_id: "sess-1".into(),
                        assignment_id: "asg-9".into(),
                        role: "platform-commercial".into(),
                        role_revision: 4,
                    };
                    let vrequest: erpx_commercial_server::public::purchases::GrantBatch =
                        erpx_commercial_server::public::purchases::GrantBatch {
                            company_id: "company-1".into(),
                            expected_revision: "0".repeat(64),
                            idempotency_key: "vector-key-00000001".into(),
                            changes: vec![
                                erpx_commercial_server::public::purchases::BatchChange {
                                    expected_version: 0,
                                    grant: erpx_commercial_server::public::purchases::CompanyPackageGrant {
                                        company_id: "company-1".into(),
                                        package_id: "sales".into(),
                                        package_version: 1,
                                        state: "active".into(),
                                        starts_at: 1735689600000,
                                        ends_at: None,
                                        version: 1,
                                        reason: "Vector reason".into(),
                                        evidence: "Vector evidence".into(),
                                    },
                                },
                            ],
                        };
                    let vreview = vsigner
                        .issue(
                            &catalogue,
                            vactor.clone(),
                            "h003",
                            &vrequest,
                            &"a".repeat(64),
                            1735689600000,
                        )
                        .unwrap();
                    assert_eq!(vreview.token, "eyJ2ZXJzaW9uIjoxLCJob2xkaW5nSWQiOiJoMDAzIiwiY29tcGFueUlkIjoiY29tcGFueS0xIiwiYWN0b3IiOnsidXNlcklkIjoidXNlci0xIiwic2Vzc2lvbklkIjoic2Vzcy0xIiwiYXNzaWdubWVudElkIjoiYXNnLTkiLCJyb2xlIjoicGxhdGZvcm0tY29tbWVyY2lhbCIsInJvbGVSZXZpc2lvbiI6NH0sInJlcXVlc3RIYXNoIjoiZjI3MTA3Mzg3ZWY2NzAyY2JmY2FhMTBjNDUyZTY5ODRiZDAxYmY2YmM1Nzk0NTU5ZDM3M2M0MjRiZmUyYmRiOSIsImF1dGhvcml0eVJldmlzaW9uIjoiYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYSIsImNhdGFsb2d1ZUhhc2giOiIyMDMzYWM5M2IyODAyMWQ1MmE2ZGQxZGVhNWRkYmZiM2Y5YTg5NTY0NWFjZTUwMGExOTRlYzExMzQzOTg2NWY3IiwiaXNzdWVkQXQiOjE3MzU2ODk2MDAwMDAsImV4cGlyZXNBdCI6MTczNTY4OTkwMDAwMH0.qJLl1hpMDSgmwS8ABYnQm_2LqVPIet8Zl6H_xc92QA4");
                    let vclaims = vsigner
                        .read(&vreview.token, &catalogue, &vactor, "h003", &vrequest, 1735689600000)
                        .unwrap();
                    assert_eq!(
                        vclaims.catalogue_hash,
                        "2033ac93b28021d52a6dd1dea5ddbfb3f9a895645ace500a194ec113439865f7"
                    );
                }
                let request: erpx_commercial_server::public::purchases::GrantBatch =
                    erpx_commercial_server::public::purchases::GrantBatch {
                        company_id: "legacy-co".into(),
                        expected_revision: erpx_commercial_server::public::purchases::package_grant_revision(
                            "legacy-co",
                            &[],
                        )
                        .unwrap(),
                        idempotency_key: "test-apply-key-0001".into(),
                        changes: preview
                            .changes
                            .iter()
                            .map(|change| erpx_commercial_server::public::purchases::BatchChange {
                                expected_version: change.expected_version,
                                grant: change.grant.clone(),
                            })
                            .collect(),
                    };
                let review = signer
                    .issue(&catalogue, actor.clone(), "h001", &request, &lease.facts.revision, now)
                    .unwrap();
                let clock = CommercialClock::new(Arc::new(ApplyClock(now)));
                let owner_version = owner.assignment_version;
                // Negative apply: mutate assignment, apply must go stale.
                sqlx::query("UPDATE assignments SET modules_json='[\"finance\"]',version=version+1 WHERE id='grant-legacy-co-owner'")
                    .execute(&mut *unit)
                    .await
                    .unwrap();
                let neg = apply_legacy_replica(
                    &mut unit, &catalogue, &signer, &clock, &request, &review.token, &actor,
                )
                .await;
                match neg {
                    Err(PgTransactionError::Business(error)) => {
                        assert_eq!(error.code, "STALE_LEGACY_PREVIEW");
                        assert_eq!(error.message, "Legacy access changed. Preview this Company again.");
                    }
                    Ok(_) => panic!("expected stale apply rejection"),
                    Err(PgTransactionError::Persistence(error)) => {
                        panic!("persistence error: {error:?}")
                    }
                }
                sqlx::query("UPDATE assignments SET modules_json='[\"commerce\",\"iam\",\"people\"]',version=$1 WHERE id='grant-legacy-co-owner'")
                    .bind(owner_version)
                    .execute(&mut *unit)
                    .await
                    .unwrap();
                let applied = apply_legacy_replica(
                    &mut unit, &catalogue, &signer, &clock, &request, &review.token, &actor,
                )
                .await
                .expect("apply batch");
                assert!(applied.before.is_empty());
                assert_eq!(applied.after.len(), preview.required_packages.len());
                legacy_lease_assert_current(&mut unit, &lease, now)
                    .await
                    .expect("lease current after apply");
                let grant_rows = sqlx::query(
                    "SELECT package_id,state,version,starts_at,ends_at,reason,evidence FROM company_package_grants WHERE company_id='legacy-co' ORDER BY package_id",
                )
                .fetch_all(&mut *unit)
                .await
                .unwrap();
                let grant_ids: Vec<String> = grant_rows
                    .iter()
                    .map(|row| row.try_get::<String, _>("package_id").unwrap())
                    .collect();
                assert_eq!(grant_ids, preview.required_packages);
                for row in &grant_rows {
                    assert_eq!(row.try_get::<String, _>("state").unwrap(), "active");
                    assert_eq!(row.try_get::<i32, _>("version").unwrap(), 1);
                    assert_eq!(row.try_get::<i64, _>("starts_at").unwrap(), now);
                    assert!(row.try_get::<Option<i64>, _>("ends_at").unwrap().is_none());
                    assert_eq!(
                        row.try_get::<String, _>("reason").unwrap(),
                        "Preserve fictional Company access"
                    );
                    assert_eq!(row.try_get::<String, _>("evidence").unwrap(), "test:standalone-oracle");
                }
                let events: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM company_package_grant_events WHERE company_id='legacy-co'",
                )
                .fetch_one(&mut *unit)
                .await
                .unwrap();
                assert_eq!(events, 12);
                let claims = signer
                    .read(&review.token, &catalogue, &actor, "h001", &request, now)
                    .unwrap();
                let evidence = sqlx::query(
                    "SELECT actor_id,assignment_id,role_id,role_revision,authority_revision,catalogue_hash,review_hash FROM company_package_review_evidence WHERE company_id='legacy-co'",
                )
                .fetch_all(&mut *unit)
                .await
                .unwrap();
                assert_eq!(evidence.len(), 1);
                let ev = &evidence[0];
                assert_eq!(ev.try_get::<String, _>("actor_id").unwrap(), "provider-user");
                assert_eq!(ev.try_get::<String, _>("assignment_id").unwrap(), "asg-9");
                assert_eq!(ev.try_get::<String, _>("role_id").unwrap(), "platform_admin");
                assert_eq!(ev.try_get::<i32, _>("role_revision").unwrap(), 1);
                assert_eq!(
                    ev.try_get::<String, _>("authority_revision").unwrap(),
                    lease.facts.revision
                );
                assert_eq!(
                    ev.try_get::<String, _>("catalogue_hash").unwrap(),
                    claims.catalogue_hash
                );
                assert_eq!(
                    ev.try_get::<String, _>("review_hash").unwrap(),
                    hex::encode(sha2::Sha256::digest(review.token.as_bytes()))
                );
            }
            sqlx::query("UPDATE assignments SET modules_json='[\"finance\"]',version=version+1 WHERE id='grant-legacy-co-owner'")
                .execute(&mut *unit)
                .await
                .unwrap();
            let stale = legacy_lease_assert_current(&mut unit, &lease, now).await;
            match stale {
                Err(error) => {
                    let business = match &error {
                        PgTransactionError::Business(error) => error.clone(),
                        PgTransactionError::Persistence(error) => panic!("persistence error: {error:?}"),
                    };
                    assert_eq!(business.code, "STALE_LEGACY_PREVIEW");
                }
                Ok(()) => panic!("expected stale lease rejection"),
            }
            unit.rollback().await.unwrap();
            pool.close().await;
        };
        run.await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }

}
