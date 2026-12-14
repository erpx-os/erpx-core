//! Inventory stock-count read backend: account proof, Holding/company
//! selection, locked queued authority (`inventory.read`) and work
//! context materialized once per request, then the owner-local
//! `read_count_*_pg` producers on the caller's connection.

use crate::http_scope::BusinessScopeSlugs;
#[cfg(feature = "field-service-http")]
use crate::service_initial_physical_stock_record::read_service_count_generic_detail;
use axum::http::HeaderMap;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseInspection, PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    control_read_plan::{
        QueuedPermissionAuthority, QueuedWorkAuthority, require_queued_permission_authority,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountAuthorityPort, PgMarkedCountAuthorityPort,
};
use erpx_inventory_server::public::native_count_reads::{
    CountDetail, CountDetailHttpFuture, CountDetailHttpRequest, CountHistoryReadPort,
    CountListHttpFuture, CountListHttpRequest, CountOptionsData, CountOptionsHttpFuture,
    CountOptionsReadPort, CountPage, CountPageHttpFuture, CountPageHttpRequest, CountPageQuery,
    InventoryCountReadHttpBackend, PgCountHistoryReadPort, PgCountOptionsReadPort,
    read_count_detail_pg, read_count_list_pg, read_count_options_pg, read_count_page_pg,
    unavailable as count_unavailable,
};
use erpx_inventory_server::public::native_service_count_dispatch::{
    ServiceCountScope, WriterOwner, classify_service_count_writer_pg,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => count_unavailable(),
    }
}

/// Commercial purchase facts for the count-read port: one inspection
/// per purpose over the requested capabilities (landed-cost pattern).
#[derive(Clone)]
struct CountPurchasedAccess {
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl InventoryPurchaseAccessPort for CountPurchasedAccess {
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let company_id = CompanyId::new(company)?;
            let package_mode = match mode {
                InventoryEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
                InventoryEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
                InventoryEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
            };
            let owned: Vec<String> = capabilities
                .iter()
                .map(|value| (*value).to_owned())
                .collect();
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company_id,
                connection,
                &self.catalogue,
            );
            let inspect = |purpose| PurchaseRequest {
                capabilities: owned.clone(),
                purpose,
                mode: package_mode,
            };
            let history = reader
                .inspect(&inspect(CapabilityPurpose::History), now)
                .await
                .map_err(business)?;
            let new_work = reader
                .inspect(&inspect(CapabilityPurpose::NewWork), now)
                .await
                .map_err(business)?;
            let settle_existing = reader
                .inspect(&inspect(CapabilityPurpose::SettleExisting), now)
                .await
                .map_err(business)?;
            let allowed = |inspection: &PurchaseInspection, capability: &str| {
                inspection
                    .access
                    .iter()
                    .find(|access| access.capability == capability)
                    .is_some_and(|access| access.allowed_by_mode)
            };
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccess {
                            new_work: allowed(&new_work, capability),
                            settle_existing: allowed(&settle_existing, capability),
                            history: allowed(&history, capability),
                        },
                    )
                })
                .collect())
        })
    }
}

#[derive(Clone)]
struct CountReadSources(
    Option<crate::service_initial_physical_stock_sources::ServiceInitialPhysicalStockEnvironment>,
);

impl HoldingWorkSourcePreparation for CountReadSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(connection).await?;
            if let Some(environment) = &self.0 {
                environment
                    .sources()
                    .lock_sources(connection)
                    .await?
                    .bind()
                    .await?;
            }
            Ok(())
        })
    }
}

#[derive(Clone)]
enum CountOp {
    List,
    Page(CountPageQuery),
    Detail(String),
    Options,
}

impl CountOp {
    fn destination(&self) -> &'static str {
        match self {
            CountOp::List => "inventory.counts.list",
            CountOp::Page(_) => "inventory.counts.page",
            CountOp::Detail(_) => "inventory.counts.detail",
            CountOp::Options => "inventory.counts.options",
        }
    }
}

pub struct InventoryCountReadService<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub companies: Vec<CompanyId>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
    pub env: Option<
        crate::service_initial_physical_stock_sources::ServiceInitialPhysicalStockEnvironment,
    >,
}

impl<C: Clock + Send + Sync + 'static> InventoryCountReadService<C> {
    /// Resolve the requested Company from the context hint over this
    /// Holding's bound companies (`selected_company_target` semantics).
    fn resolve_company(&self, headers: &HeaderMap) -> Result<CompanyId, BusinessError> {
        let requested = unique_request_header(headers, "x-erpx-context-company")?;
        if let Some(hint) = &requested {
            if let Some(company) = self
                .companies
                .iter()
                .find(|company| company.as_str() == *hint)
            {
                return Ok(company.clone());
            }
            if self.companies.len() == 1 {
                // Single-target legacy precedence: the authorizer and
                // workspace check inside reject mismatches.
                return Ok(self.companies[0].clone());
            }
            if !self.companies.is_empty() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "WORK_CONTEXT_CHANGED",
                    "Your work role changed. Reload and review before submitting.",
                ));
            }
            return Err(missing());
        }
        match self.companies.len() {
            1 => Ok(self.companies[0].clone()),
            0 => Err(missing()),
            _ => Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )),
        }
    }

    async fn execute(
        &self,
        host: &str,
        headers: &HeaderMap,
        op: CountOp,
    ) -> Result<CountOutcome, BusinessError> {
        let company = self.resolve_company(headers)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing());
        }
        if unique_request_header(headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let (branch, department) = self.scopes.slugs(headers)?.clone();
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let expected_company = company.clone();
        let expected_company_text = company.as_str().to_owned();
        let clock = self.clock.clone();
        let env = self.env.clone();
        let facts = CountPurchasedAccess {
            holding: self.holding.clone(),
            catalogue: self.catalogue.clone(),
        };
        let marked = PgMarkedCountAuthorityPort::new();
        let history = PgCountHistoryReadPort::new();
        let options = PgCountOptionsReadPort::new();
        let destination = op.destination();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                inbound.into_proof(),
                move || captured.resolve_read(expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                    module: Some("inventory".into()),
                    destination: destination.into(),
                    api: true,
                },
                CountReadSources(self.env.clone()),
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let clock = clock.clone();
                    let env = env.clone();
                    let facts = facts.clone();
                    let op = op.clone();
                    let expected_company_text = expected_company_text.clone();
                    Box::pin(async move {
                        let actor = count_actor(current).map_err(PgTransactionError::Business)?;
                        if actor.company_id != expected_company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use the current Company.",
                            )
                            .into());
                        }
                        let mode = count_mode().map_err(PgTransactionError::Business)?;
                        let now = clock.now();
                        let authority_current =
                            count_authority_current(connection, current, &actor, now)
                                .await
                                .map_err(PgTransactionError::Business)?;
                        match &op {
                            CountOp::List => read_count_list_pg(
                                connection,
                                &actor,
                                mode,
                                authority_current,
                                now,
                                &facts,
                            )
                            .await
                            .map(CountOutcome::List),
                            CountOp::Page(query) => read_count_page_pg(
                                connection,
                                &actor,
                                query,
                                mode,
                                authority_current,
                                now,
                                &facts,
                            )
                            .await
                            .map(CountOutcome::Page),
                            CountOp::Detail(id) => {
                                let owner = classify_service_count_writer_pg(
                                    connection,
                                    &ServiceCountScope {
                                        id,
                                        company_id: &actor.company_id,
                                        branch_id: actor.branch_id.as_deref(),
                                    },
                                )
                                .await?;
                                match owner {
                                    WriterOwner::Service => {
                                        #[cfg(feature = "field-service-http")]
                                        {
                                            let Some(environment) = &env else {
                                                return Err(count_unavailable().into());
                                            };
                                            let mut value = read_service_count_generic_detail(
                                                connection,
                                                current,
                                                clock.as_ref(),
                                                id,
                                                environment,
                                            )
                                            .await?;
                                            let object = value
                                                .as_object_mut()
                                                .ok_or_else(count_unavailable)?;
                                            let array =
                                                |object: &mut serde_json::Map<
                                                    String,
                                                    serde_json::Value,
                                                >,
                                                 key: &str|
                                                 -> Result<
                                                    Vec<serde_json::Value>,
                                                    BusinessError,
                                                > {
                                                    match object.remove(key) {
                                                        Some(serde_json::Value::Array(items)) => {
                                                            Ok(items)
                                                        }
                                                        _ => Err(count_unavailable()),
                                                    }
                                                };
                                            let count = object
                                                .remove("count")
                                                .filter(serde_json::Value::is_object)
                                                .ok_or_else(count_unavailable)?;
                                            let lines = array(object, "lines")?;
                                            let lot_lines = array(object, "lotLines")?;
                                            let history = array(object, "history")?;
                                            let decisions = array(object, "decisions")?;
                                            Ok(CountOutcome::Detail(CountDetail {
                                                count,
                                                lines,
                                                lot_lines,
                                                history,
                                                decisions,
                                            }))
                                        }
                                        #[cfg(not(feature = "field-service-http"))]
                                        {
                                            let _ = id;
                                            Err(count_unavailable().into())
                                        }
                                    }
                                    WriterOwner::Other => read_count_detail_pg(
                                        connection, &actor, id, now, &facts, &marked, &history,
                                    )
                                    .await
                                    .map(CountOutcome::Detail),
                                }
                            }
                            CountOp::Options => read_count_options_pg(connection, &actor, &options)
                                .await
                                .map(CountOutcome::Options),
                        }
                    })
                },
            )
            .await
            .map_err(business)
    }
}

enum CountOutcome {
    List(Vec<serde_json::Value>),
    Page(CountPage),
    Detail(CountDetail),
    Options(CountOptionsData),
}

fn count_actor(current: &AuthorizedWorkContext) -> Result<InventoryFlowActor, BusinessError> {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    Ok(InventoryFlowActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        has_inventory_read: current.has_permission("inventory.read"),
    })
}

fn count_mode() -> Result<InventoryEnforcementMode, BusinessError> {
    Ok(
        match crate::work_probe::package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")? {
            PackageEnforcementMode::Disabled => InventoryEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow => InventoryEnforcementMode::Shadow,
            PackageEnforcementMode::Enforced => InventoryEnforcementMode::Enforced,
        },
    )
}

/// Retained queued-authority outcome for `inventory.read`: a 401/403
/// denial reads as not-current (stale variant selection); any other
/// failure propagates like the retained TS guard.
async fn count_authority_current(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    actor: &InventoryFlowActor,
    now: TimestampMillis,
) -> Result<bool, BusinessError> {
    let assignment = current.selection().assignment();
    let input = QueuedPermissionAuthority {
        assignment_id: &actor.assignment_id,
        user_id: &actor.user_id,
        role: &actor.role,
        permission: "inventory.read",
        queued_assignment_version: Some(assignment.version),
        company_id: &actor.company_id,
        branch_id: actor.branch_id.as_deref(),
        department_id: actor.department_id.as_deref(),
        authority: Some(QueuedWorkAuthority {
            session_id: current.session_id().as_str(),
            revision: current.selection().revision(),
            assignment_version: assignment.version,
        }),
    };
    match require_queued_permission_authority(connection, &input, now.get()).await {
        Ok(_) => Ok(true),
        Err(PgTransactionError::Business(error))
            if matches!(
                error.kind,
                FailureKind::Unauthenticated | FailureKind::Forbidden
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(business(error)),
    }
}

impl<C: Clock + Send + Sync + 'static> InventoryCountReadHttpBackend
    for InventoryCountReadService<C>
{
    fn list<'a>(&'a self, request: &'a CountListHttpRequest<'a>) -> CountListHttpFuture<'a> {
        Box::pin(async move {
            match self
                .execute(request.host, request.headers, CountOp::List)
                .await?
            {
                CountOutcome::List(rows) => Ok(rows),
                _ => Err(count_unavailable()),
            }
        })
    }

    fn page<'a>(&'a self, request: &'a CountPageHttpRequest<'a>) -> CountPageHttpFuture<'a> {
        Box::pin(async move {
            match self
                .execute(
                    request.host,
                    request.headers,
                    CountOp::Page(request.query.clone()),
                )
                .await?
            {
                CountOutcome::Page(page) => Ok(page),
                _ => Err(count_unavailable()),
            }
        })
    }

    fn detail<'a>(&'a self, request: &'a CountDetailHttpRequest<'a>) -> CountDetailHttpFuture<'a> {
        Box::pin(async move {
            match self
                .execute(
                    request.host,
                    request.headers,
                    CountOp::Detail(request.id.to_owned()),
                )
                .await?
            {
                CountOutcome::Detail(detail) => Ok(detail),
                _ => Err(count_unavailable()),
            }
        })
    }

    fn options<'a>(&'a self, request: &'a CountListHttpRequest<'a>) -> CountOptionsHttpFuture<'a> {
        Box::pin(async move {
            match self
                .execute(request.host, request.headers, CountOp::Options)
                .await?
            {
                CountOutcome::Options(options) => Ok(options),
                _ => Err(count_unavailable()),
            }
        })
    }
}
