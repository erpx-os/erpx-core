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
use erpx_pos_server::public::owner_write_execute::execute_owner_statement;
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

async fn pos_package_decision(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<(bool, bool, bool), BusinessError> {
    let mode = crate::pos::pos_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok((false, true, true));
    }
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
}

impl SessionPosActorContextPort {
    pub fn new(
        policy: Arc<AccountPolicy>,
        targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
    ) -> Self {
        Self { policy, targets }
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
                    move |connection, current| {
                        let holding = holding.clone();
                        let claimed_company = claimed_company.clone();
                        Box::pin(async move {
                            let workspace = current.selection().workspace();
                            if current.holding_id() != &holding
                                || workspace.company_id.as_str() != claimed_company.as_str()
                            {
                                return Err(PgTransactionError::Business(scope_mismatch()));
                            }
                            let (enforced, history, settle_existing) = pos_package_decision(
                                connection,
                                &holding,
                                &workspace.company_id,
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                            let assignment = current.selection().assignment();
                            let branch = workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned());
                            let department = workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned());
                            Ok(PosActorContext::new(
                                current.user_id().as_str(),
                                assignment.id.as_str(),
                                workspace.company_id.as_str(),
                                branch.as_deref(),
                                department.as_deref(),
                                current.command_iam_metadata().permissions.clone(),
                                current
                                    .command_iam_metadata()
                                    .person_user_ids
                                    .iter()
                                    .map(|id| id.as_str().to_owned())
                                    .collect(),
                                enforced,
                                history,
                                settle_existing,
                            ))
                        })
                    },
                )
                .await
                .map_err(business)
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
}

impl PosOwnerWriteCompanyExecutor {
    pub fn new(holding: DatabasePool) -> Self {
        Self {
            holding,
            companies: BTreeMap::new(),
        }
    }

    pub fn with_companies(mut self, companies: BTreeMap<String, DatabasePool>) -> Self {
        self.companies = companies;
        self
    }

    fn pool(&self, company: &str) -> DatabasePool {
        self.companies
            .get(company)
            .cloned()
            .unwrap_or_else(|| self.holding.clone())
    }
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
            let pool = self.pool(company_id);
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
            let pool = self.pool(company_id);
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

