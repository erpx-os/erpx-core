//! Composition backend for the wf1a4 native POS owner-write routes.
//!
//! Self-contained so the shared composition files are not edited. The lead
//! mounts `pos_owner_write_router` / `pos_owner_write_company_router` next to
//! the other POS routes, supplying a `PosOwnerWriteExecutor` that opens the
//! authorized serializable Holding unit. All SQL remains in the POS owner
//! crate (`erpx_pos_server::public::owner_writes_http`); this module only
//! resolves the current Company and builds the statement on the caller's unit.
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    current_package_catalogue,
};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkAuthorizer, WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_pos_server::public::actor_context::{
    PosActorContext, PosActorContextFuture, PosActorContextPort, scope_mismatch, session_required,
    valid_id,
};
use erpx_pos_server::public::native_room_charges::ROOM_CHARGE_CAPABILITIES;
use erpx_pos_server::public::owner_write_execute::{execute_owner_statement, plan_value};
use erpx_pos_server::public::owner_writes_http::{
    owner_write_statement, pos_owner_write_company_router_with_default_and_actor,
    pos_owner_write_router_with_actor, PosOwnerStatement, PosOwnerWriteBackend,
    PosOwnerWriteExecuteFuture, PosOwnerWriteFuture, PosOwnerWriteRequest, PosOwnerWriteTarget,
};
use erpx_platform_runtime_server::public::http_support::{header, HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POS_OWNER_WRITE_INVALID",
        "Review the POS owner write request.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "POS_OWNER_UNAVAILABLE",
            "The native POS owner service is unavailable.",
        ),
    }
}

fn unique_header(headers: &HeaderMap, name: header::HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or_else(invalid)?
        .to_owned();
    if values.next().is_some() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "POS_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    Ok(first)
}

/// Resolve and validate the current Company for a browser write. The native
/// bridge sends `x-erpx-context-company`; the concrete account policy must
/// additionally verify the current WorkContext/assignment before admission.
pub fn browser_company(headers: &HeaderMap) -> Result<String, BusinessError> {
    let company = unique_header(
        headers,
        header::HeaderName::from_static("x-erpx-context-company"),
    )?;
    if company.is_empty() || company.len() > 200 {
        return Err(invalid());
    }
    Ok(company)
}

fn pos_actor_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_ACTOR_UNAVAILABLE",
        "The native POS actor is unavailable.",
    )
}

fn pos_now() -> TimestampMillis {
    TimestampMillis::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0),
    )
}

fn pos_package_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_PACKAGE_DEPENDENCY_UNBOUND",
        "The POS package dependency is not bound.",
    )
}

fn pos_pool_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_OWNER_POOL_UNBOUND",
        "The POS owner pool is not bound for this company.",
    )
}

fn unbound_package_decision(
    mode: PackageEnforcementMode,
) -> Result<(bool, bool, bool), BusinessError> {
    match mode {
        PackageEnforcementMode::Disabled => Ok((false, true, true)),
        _ => Err(pos_package_unbound()),
    }
}

pub type PosPackageAccessFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<(bool, bool, bool), BusinessError>> + Send + 'a>,
>;

pub trait PosPackageAccessPort: Send + Sync {
    fn decide<'a>(
        &'a self,
        holding: &'a HoldingId,
        company: &'a CompanyId,
    ) -> PosPackageAccessFuture<'a>;
}

pub struct UnboundPosPackageAccess;

impl PosPackageAccessPort for UnboundPosPackageAccess {
    fn decide<'a>(
        &'a self,
        _holding: &'a HoldingId,
        _company: &'a CompanyId,
    ) -> PosPackageAccessFuture<'a> {
        Box::pin(async move { unbound_package_decision(crate::pos::pos_purchase_mode()?) })
    }
}

pub struct PgPosPackageAccess {
    fallback: Option<DatabasePool>,
    holdings: BTreeMap<String, DatabasePool>,
    companies: BTreeMap<String, DatabasePool>,
}

impl PgPosPackageAccess {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            fallback: Some(pool),
            holdings: BTreeMap::new(),
            companies: BTreeMap::new(),
        }
    }

    pub fn split(
        holdings: BTreeMap<String, DatabasePool>,
        companies: BTreeMap<String, DatabasePool>,
    ) -> Self {
        Self {
            fallback: None,
            holdings,
            companies,
        }
    }

    pub fn with_holdings(mut self, holdings: BTreeMap<String, DatabasePool>) -> Self {
        self.holdings = holdings;
        self
    }

    pub fn with_companies(mut self, companies: BTreeMap<String, DatabasePool>) -> Self {
        self.companies = companies;
        self
    }

    fn pool(&self, holding: &HoldingId, company: &CompanyId) -> Option<DatabasePool> {
        select_package_pool(
            &self.companies,
            &self.holdings,
            &self.fallback,
            holding.as_str(),
            company.as_str(),
        )
        .cloned()
    }
}

fn select_package_pool<'a>(
    companies: &'a BTreeMap<String, DatabasePool>,
    holdings: &'a BTreeMap<String, DatabasePool>,
    fallback: &'a Option<DatabasePool>,
    holding: &str,
    company: &str,
) -> Option<&'a DatabasePool> {
    if companies.is_empty() && holdings.is_empty() {
        return fallback.as_ref();
    }
    companies.get(company).or_else(|| holdings.get(holding))
}

impl PosPackageAccessPort for PgPosPackageAccess {
    fn decide<'a>(
        &'a self,
        holding: &'a HoldingId,
        company: &'a CompanyId,
    ) -> PosPackageAccessFuture<'a> {
        Box::pin(async move {
            let mode = crate::pos::pos_purchase_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok((false, true, true));
            }
            let holding = holding.clone();
            let company = company.clone();
            let pool = self.pool(&holding, &company).ok_or_else(pos_package_unbound)?;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        pos_package_on_connection(connection, &holding, &company, mode)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

async fn pos_package_on_connection(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    mode: PackageEnforcementMode,
) -> Result<(bool, bool, bool), BusinessError> {
    let catalogue = current_package_catalogue()?;
    let now = pos_now();
    let mut history_capabilities = vec!["pos.sales".to_owned()];
    history_capabilities.extend(ROOM_CHARGE_CAPABILITIES.iter().map(|cap| (*cap).to_owned()));
    let history = {
        let mut reader =
            PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: history_capabilities,
                    purpose: CapabilityPurpose::History,
                    mode,
                },
                now,
            )
            .await
            .map_err(business)?;
        inspection.access.iter().all(|access| access.allowed_by_mode)
    };
    let settle_existing = {
        let mut reader =
            PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: ROOM_CHARGE_CAPABILITIES
                        .iter()
                        .map(|cap| (*cap).to_owned())
                        .collect(),
                    purpose: CapabilityPurpose::SettleExisting,
                    mode,
                },
                now,
            )
            .await
            .map_err(business)?;
        inspection.access.iter().all(|access| access.allowed_by_mode)
    };
    Ok((true, history, settle_existing))
}

fn claimed_company(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers
        .get_all(header::HeaderName::from_static("x-erpx-context-company"))
        .iter();
    let company = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| valid_id(value))
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(session_required());
    }
    company.ok_or_else(session_required)
}

pub struct SessionPosActorContextPort {
    policy: Arc<AccountPolicy>,
    targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
    package: Arc<dyn PosPackageAccessPort>,
}

impl SessionPosActorContextPort {
    pub fn new(
        policy: Arc<AccountPolicy>,
        targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
    ) -> Self {
        Self {
            policy,
            targets,
            package: Arc::new(UnboundPosPackageAccess),
        }
    }

    pub fn with_package_access(mut self, package: Arc<dyn PosPackageAccessPort>) -> Self {
        self.package = package;
        self
    }

    pub fn bound(
        policy: Arc<AccountPolicy>,
        targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
        package: Arc<dyn PosPackageAccessPort>,
    ) -> Self {
        Self::new(policy, targets).with_package_access(package)
    }

    pub fn with_package_pools(
        self,
        holdings: BTreeMap<String, DatabasePool>,
        companies: BTreeMap<String, DatabasePool>,
    ) -> Self {
        self.with_package_access(Arc::new(PgPosPackageAccess::split(holdings, companies)))
    }

    pub fn bound_pools(
        policy: Arc<AccountPolicy>,
        targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
        holdings: BTreeMap<String, DatabasePool>,
        companies: BTreeMap<String, DatabasePool>,
    ) -> Self {
        Self::new(policy, targets).with_package_pools(holdings, companies)
    }

    fn target(
        &self,
        host: &str,
        holding_slug: &str,
        inbound_host: &str,
    ) -> Option<((String, String), (Arc<HoldingWorkAuthorizer>, HoldingId))> {
        if !host.is_empty() && !holding_slug.is_empty() {
            return self
                .targets
                .get(&(host.to_owned(), holding_slug.to_owned()))
                .map(|target| ((host.to_owned(), holding_slug.to_owned()), target.clone()));
        }
        fn bare(value: &str) -> &str {
            value.rsplit_once(':').map_or(value, |(name, _)| name)
        }
        let mut candidates = self
            .targets
            .iter()
            .filter(|((candidate_host, candidate_slug), _)| {
                (candidate_host == inbound_host || bare(candidate_host) == bare(inbound_host))
                    && (holding_slug.is_empty() || candidate_slug == holding_slug)
            });
        let (key, target) = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        Some((key.clone(), target.clone()))
    }
}

impl PosActorContextPort for SessionPosActorContextPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a> {
        Box::pin(async move {
            let claimed = claimed_company(headers)?;
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(session_required());
            }
            let inbound_host = inbound.host().to_owned();
            let ((target_host, _), (authorizer, holding_id)) = self
                .target(host, holding_slug, &inbound_host)
                .ok_or_else(pos_actor_unavailable)?;
            let holding = holding_id.clone();
            let claimed_company = claimed.clone();
            let (user_id, assignment_id, company_id, branch, department, permissions, people) =
                authorizer
                    .execute(
                        &target_host,
                        inbound.into_proof(),
                        HoldingWorkspaceRequest {
                            company_id: CompanyId::new(claimed)?,
                            branch_slug: None,
                            department_slug: None,
                            expected: None,
                            mutation: false,
                        },
                        WorkAuthorizationRequest {
                            permission: WorkPermissionRequirement::SelectedAssignment,
                            module: None,
                            destination: "pos".into(),
                            api: true,
                        },
                        move |_connection, current| {
                            let holding = holding.clone();
                            let claimed_company = claimed_company.clone();
                            Box::pin(async move {
                                let workspace = current.selection().workspace();
                                if current.holding_id() != &holding
                                    || workspace.company_id.as_str() != claimed_company.as_str()
                                {
                                    return Err(PgTransactionError::Business(scope_mismatch()));
                                }
                                let assignment = current.selection().assignment();
                                let branch = workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned());
                                let department = workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned());
                                Ok((
                                    current.user_id().as_str().to_owned(),
                                    assignment.id.as_str().to_owned(),
                                    workspace.company_id.clone(),
                                    branch,
                                    department,
                                    current.command_iam_metadata().permissions.clone(),
                                    current
                                        .command_iam_metadata()
                                        .person_user_ids
                                        .iter()
                                        .map(|id| id.as_str().to_owned())
                                        .collect::<Vec<String>>(),
                                ))
                            })
                        },
                    )
                    .await
                    .map_err(business)?;
            let (enforced, history, settle_existing) =
                self.package.decide(&holding_id, &company_id).await?;
            Ok(PosActorContext::new(
                &user_id,
                &assignment_id,
                company_id.as_str(),
                branch.as_deref(),
                department.as_deref(),
                permissions,
                people,
                enforced,
                history,
                settle_existing,
            ))
        })
    }
}

/// Build the owner statement from a validated typed command on the caller's
/// serializable unit. Receipt/audit/outbox effects belong to that same unit and
/// are written by the caller, never here.
pub async fn statement_on_unit(
    connection: &mut PgConnection,
    company_id: &str,
    kind: &str,
    values: Vec<Value>,
) -> Result<PosOwnerStatement, BusinessError> {
    let company = CompanyId::new(company_id).map_err(|_| invalid())?;
    owner_write_statement(connection, &company, kind, values)
        .await
        .map_err(business)
}

/// Executor owned by composition: receives a validated Company and typed write
/// and runs it inside the already-opened serializable unit.
pub trait PosOwnerWriteExecutor: Send + Sync {
    fn execute<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [Value],
        key: &'a str,
    ) -> PosOwnerWriteFuture<'a>;

    fn execute_plan<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [Value],
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Value, BusinessError>> + Send + 'a>,
    >;
}

pub struct PosOwnerWriteBackendImpl {
    executor: Arc<dyn PosOwnerWriteExecutor>,
}

impl PosOwnerWriteBackendImpl {
    pub fn new(executor: Arc<dyn PosOwnerWriteExecutor>) -> Self {
        Self { executor }
    }
}

impl PosOwnerWriteBackend for PosOwnerWriteBackendImpl {
    fn statement<'a>(&'a self, request: PosOwnerWriteRequest<'a>) -> PosOwnerWriteFuture<'a> {
        Box::pin(async move {
            request.actor.validate()?;
            self.executor
                .execute(&request.actor.company_id, request.kind, request.values, request.key)
                .await
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: PosOwnerWriteRequest<'a>,
    ) -> PosOwnerWriteExecuteFuture<'a> {
        Box::pin(async move {
            request.actor.validate()?;
            CompanyId::new(request.actor.company_id.clone()).map_err(|_| invalid())?;
            let value = self
                .executor
                .execute_plan(&request.actor.company_id, request.kind, request.values)
                .await?;
            Ok(Some(value))
        })
    }
}

/// Pool-backed executor: opens the authorized serializable Holding unit and
/// returns the planned owner statement for the caller to execute together
/// with its receipt/audit/outbox. Mirrors FinanceOwnerWriteBackendImpl pool
/// fallback: per-company pool when registered, otherwise the Holding pool.
pub struct PosOwnerWriteCompanyExecutor {
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
    legacy: bool,
}

impl PosOwnerWriteCompanyExecutor {
    pub fn new(holding: DatabasePool) -> Self {
        Self {
            holding,
            companies: BTreeMap::new(),
            legacy: false,
        }
    }

    pub fn with_companies(mut self, companies: BTreeMap<String, DatabasePool>) -> Self {
        self.companies = companies;
        self
    }

    pub fn with_legacy_fallback(mut self) -> Self {
        self.legacy = true;
        self
    }

    fn pool(&self, company: &str) -> Option<DatabasePool> {
        select_executor_pool(&self.companies, &self.holding, self.legacy, company).cloned()
    }
}

fn select_executor_pool<'a>(
    companies: &'a BTreeMap<String, DatabasePool>,
    holding: &'a DatabasePool,
    legacy: bool,
    company: &str,
) -> Option<&'a DatabasePool> {
    if let Some(pool) = companies.get(company) {
        return Some(pool);
    }
    if company == "system" || company == "pos-system" || companies.is_empty() || legacy {
        return Some(holding);
    }
    None
}

impl PosOwnerWriteExecutor for PosOwnerWriteCompanyExecutor {
    fn execute<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [Value],
        _key: &'a str,
    ) -> PosOwnerWriteFuture<'a> {
        Box::pin(async move {
            let pool = self.pool(company_id).ok_or_else(pos_pool_unbound)?;
            let company = company_id.to_owned();
            let kind = kind.to_owned();
            let values = values.to_vec();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let kind = kind.clone();
                    let values = values.clone();
                    Box::pin(async move {
                        statement_on_unit(connection, &company, &kind, values)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn execute_plan<'a>(
        &'a self,
        company_id: &'a str,
        kind: &'a str,
        values: &'a [Value],
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Value, BusinessError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let pool = self.pool(company_id).ok_or_else(pos_pool_unbound)?;
            let company = company_id.to_owned();
            let kind = kind.to_owned();
            let values = values.to_vec();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let kind = kind.clone();
                    let values = values.clone();
                    Box::pin(async move {
                        let statement =
                            statement_on_unit(connection, &company, &kind, values)
                                .await
                                .map_err(PgTransactionError::Business)?;
                        if let Some(plan) = plan_value(&kind, &statement) {
                            return Ok(plan);
                        }
                        execute_owner_statement(connection, &kind, &statement)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Build the browser-facing owner-write router with exact registered targets.
pub fn pos_owner_write_browser_router(
    executor: Arc<dyn PosOwnerWriteExecutor>,
    targets: Vec<(String, String, String)>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn PosOwnerWriteBackend> = Arc::new(PosOwnerWriteBackendImpl::new(executor));
    let targets = targets
        .into_iter()
        .map(|(host, holding_slug, origin)| PosOwnerWriteTarget {
            host,
            holding_slug,
            origin,
            backend: backend.clone(),
        })
        .collect();
    pos_owner_write_router_with_actor(targets, actor)
}

/// Build the Company-keyed system owner-write router.
pub fn pos_owner_write_company_backend_router(
    executor: Arc<dyn PosOwnerWriteExecutor>,
    companies: Vec<String>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    pos_owner_write_company_backend_router_with_default(executor, companies, false, actor)
}

/// Test-profile variant: unregistered fixture companies fall back to the
/// same backend (executor pool selection already falls back to the holding
/// pool per company).
pub fn pos_owner_write_company_backend_router_with_default(
    executor: Arc<dyn PosOwnerWriteExecutor>,
    companies: Vec<String>,
    allow_default: bool,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn PosOwnerWriteBackend> = Arc::new(PosOwnerWriteBackendImpl::new(executor));
    let pairs = companies
        .into_iter()
        .map(|company| (company, backend.clone()))
        .collect();
    let default_company = allow_default.then(|| backend.clone());
    pos_owner_write_company_router_with_default_and_actor(pairs, default_company, actor)
}

/// Kept for parity with other owner composition modules; the owner statement
/// builder itself rejects non-serializable units.
pub fn serializable_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_OWNER_SERIALIZABLE_REQUIRED",
        "The POS owner write requires a serializable unit.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:1/postgres").unwrap(),
            PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    #[test]
    fn unbound_package_access_preserves_disabled_and_fails_closed_when_enforced() {
        assert_eq!(
            unbound_package_decision(PackageEnforcementMode::Disabled),
            Ok((false, true, true))
        );
        for mode in [PackageEnforcementMode::Shadow, PackageEnforcementMode::Enforced] {
            let error = unbound_package_decision(mode).unwrap_err();
            assert_eq!(error.code, "POS_PACKAGE_DEPENDENCY_UNBOUND");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[tokio::test]
    async fn configured_package_pools_fail_closed_without_legacy_fallback() {
        let holding = HoldingId::new("ho-1").unwrap();
        let other_holding = HoldingId::new("ho-2").unwrap();
        let company = CompanyId::new("co-1").unwrap();
        let other_company = CompanyId::new("co-2").unwrap();
        let access = PgPosPackageAccess::split(
            [("ho-1".to_owned(), pool())].into_iter().collect(),
            [("co-1".to_owned(), pool())].into_iter().collect(),
        );
        assert!(access.pool(&holding, &company).is_some());
        assert!(access.pool(&holding, &other_company).is_some());
        assert!(access.pool(&other_holding, &other_company).is_none());
        let holdings_only = PgPosPackageAccess::split(
            [("ho-1".to_owned(), pool())].into_iter().collect(),
            BTreeMap::new(),
        );
        assert!(holdings_only.pool(&holding, &other_company).is_some());
        assert!(holdings_only.pool(&other_holding, &company).is_none());
        let legacy = PgPosPackageAccess::new(pool());
        assert!(legacy.pool(&other_holding, &other_company).is_some());
        let configured_legacy = PgPosPackageAccess::new(pool())
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect());
        assert!(configured_legacy.pool(&holding, &other_company).is_none());
    }

    #[tokio::test]
    async fn package_pool_prefers_company_then_holding_then_legacy() {
        let company_pool = pool();
        let holding_pool = pool();
        let legacy_pool = pool();
        let companies: BTreeMap<String, DatabasePool> =
            [("co-1".to_owned(), company_pool.clone())].into_iter().collect();
        let holdings: BTreeMap<String, DatabasePool> =
            [("ho-1".to_owned(), holding_pool.clone())].into_iter().collect();
        let fallback = Some(legacy_pool.clone());
        let company_hit =
            select_package_pool(&companies, &holdings, &fallback, "ho-1", "co-1").unwrap();
        assert!(std::ptr::eq(company_hit, companies.get("co-1").unwrap()));
        let holding_hit =
            select_package_pool(&companies, &holdings, &fallback, "ho-1", "co-2").unwrap();
        assert!(std::ptr::eq(holding_hit, holdings.get("ho-1").unwrap()));
        assert!(select_package_pool(&companies, &holdings, &fallback, "ho-2", "co-2").is_none());
        assert!(
            select_package_pool(&companies, &BTreeMap::new(), &fallback, "ho-1", "co-2")
                .is_none()
        );
        let empty_companies: BTreeMap<String, DatabasePool> = BTreeMap::new();
        let empty_holdings: BTreeMap<String, DatabasePool> = BTreeMap::new();
        let legacy_hit =
            select_package_pool(&empty_companies, &empty_holdings, &fallback, "ho-2", "co-2")
                .unwrap();
        assert!(std::ptr::eq(legacy_hit, fallback.as_ref().unwrap()));
    }

    #[tokio::test]
    async fn configured_executor_pools_fail_closed_without_legacy_fallback() {
        let executor = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect());
        assert!(executor.pool("co-1").is_some());
        assert!(executor.pool("co-2").is_none());
        let legacy = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect())
            .with_legacy_fallback();
        assert!(legacy.pool("co-2").is_some());
        assert!(PosOwnerWriteCompanyExecutor::new(pool()).pool("co-2").is_some());
    }

    #[tokio::test]
    async fn system_company_resolves_to_holding_pool_without_legacy_fallback() {
        let executor = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect());
        let system = select_executor_pool(
            &executor.companies,
            &executor.holding,
            executor.legacy,
            "system",
        )
        .unwrap();
        assert!(std::ptr::eq(system, &executor.holding));
        assert!(executor.pool("system").is_some());
        assert!(executor.pool("co-2").is_none());
        let registered = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("system".to_owned(), pool())].into_iter().collect());
        let hit = select_executor_pool(
            &registered.companies,
            &registered.holding,
            registered.legacy,
            "system",
        )
        .unwrap();
        assert!(std::ptr::eq(
            hit,
            registered.companies.get("system").unwrap()
        ));
    }

    #[tokio::test]
    async fn pos_system_placeholder_resolves_to_holding_pool_without_legacy_fallback() {
        let executor = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect());
        let placeholder = select_executor_pool(
            &executor.companies,
            &executor.holding,
            executor.legacy,
            "pos-system",
        )
        .unwrap();
        assert!(std::ptr::eq(placeholder, &executor.holding));
        assert!(executor.pool("pos-system").is_some());
        assert!(executor.pool("co-2").is_none());
        let registered = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("pos-system".to_owned(), pool())].into_iter().collect());
        let hit = select_executor_pool(
            &registered.companies,
            &registered.holding,
            registered.legacy,
            "pos-system",
        )
        .unwrap();
        assert!(std::ptr::eq(
            hit,
            registered.companies.get("pos-system").unwrap()
        ));
    }

    #[test]
    fn planned_kinds_yield_plan_value_and_execute_kind_yields_none() {
        let statement = PosOwnerStatement {
            sql: "UPDATE pos_registers SET name=? WHERE id=?".to_owned(),
            values: vec![Value::String("Retail".to_owned())],
        };
        let plan = plan_value("core_writeposregisters3_251", &statement)
            .expect("planned kind must return its statement");
        assert_eq!(plan["sql"], "UPDATE pos_registers SET name=? WHERE id=?");
        assert_eq!(plan["values"], serde_json::json!(["Retail"]));
        assert!(plan_value(
            "attach_stagebackfillspecializedattachmentseffect13_5",
            &statement
        )
        .is_none());
    }

    #[tokio::test]
    async fn configured_executor_rejects_unregistered_company_before_pool_use() {
        let executor = PosOwnerWriteCompanyExecutor::new(pool())
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect());
        let error = executor
            .execute("co-2", "kind", &[], "key")
            .await
            .err()
            .expect("unregistered company must fail closed");
        assert_eq!(error.code, "POS_OWNER_POOL_UNBOUND");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}

