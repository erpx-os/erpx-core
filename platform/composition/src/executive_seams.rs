//! Composition seams for the Executive evidence-read and MCP backends
//! (`PgExecutiveEvidenceReadBackend`, `PgExecutiveMcpBackend`).
//! The evidence resolver is real; the MCP engine serves the metric
//! catalogue and fails the data tools closed until the generation
//! worker metric port is promoted (see `query_metric_read`).
use crate::business_http::BusinessScopeSlugs;
use crate::executive_generation_worker::ExecutiveContextView;
use crate::executive_report_commands::{current_authority_actor, metric_catalog_values};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
};
use erpx_platform_runtime_server::public::{
    executive_evidence::{ExecutiveEvidenceActorResolver, ExecutiveEvidenceReadActor},
    executive_mcp::{
        ExecutiveMcpHoldingPools, ExecutiveMcpMetricEngine, Filters as McpFilters, McpActor,
        McpToolFuture,
    },
    http_support::HeaderMap,
    postgres::{DatabasePool, PgTransactionError, PgWorkFuture},
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_EVIDENCE_UNAVAILABLE",
        "The native Executive evidence service is unavailable.",
    )
}

fn missing_target() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct EvidenceReadSources;

impl HoldingWorkSourcePreparation for EvidenceReadSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// One registered Holding target for the report-scoped evidence reads.
/// The authorizer is the per-Holding one PDA already builds for the
/// executive targets; the company is selected per request (see §2.1a).
pub struct ExecutiveEvidenceResolver {
    host: String,
    holding_slug: String,
    holding: HoldingId,
    companies: Vec<CompanyId>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
}

impl ExecutiveEvidenceResolver {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: String,
        holding_slug: String,
        holding: HoldingId,
        companies: Vec<CompanyId>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            holding,
            companies,
            policy,
            scopes,
            authorizer,
        }
    }

    /// §2.1a company selection: the `x-erpx-context-company` header
    /// (same selection rule as `executive_reports::resolve_target`),
    /// falling back to the holding's only registered company.
    fn company(&self, headers: &HeaderMap) -> Result<CompanyId, BusinessError> {
        match unique_request_header(headers, "x-erpx-context-company")? {
            Some(requested) => self
                .companies
                .iter()
                .find(|company| company.as_str() == requested)
                .cloned()
                .ok_or_else(missing_target),
            None if self.companies.len() == 1 => Ok(self.companies[0].clone()),
            None if self.companies.is_empty() => Err(missing_target()),
            None => Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )),
        }
    }
}

impl ExecutiveEvidenceActorResolver for ExecutiveEvidenceResolver {
    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutiveEvidenceReadActor, BusinessError>> + Send + 'a>>
    {
        Box::pin(async move {
            if host != self.host || holding_slug != self.holding_slug {
                return Err(missing_target());
            }
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(missing_target());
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
            let company = self.company(headers)?;
            let (branch, department) = self.scopes.slugs(headers)?;
            let captured = CapturedHoldingMutation::capture(headers, branch, department);
            let expected_company = company.clone();
            let holding = self.holding.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "executive/evidence".into(),
                        api: true,
                    },
                    EvidenceReadSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = expected_company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(missing_target().into());
                            }
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            let assignment = selected.assignment();
                            Ok(ExecutiveEvidenceReadActor {
                                user_id: current.user_id().as_str().to_owned(),
                                company_id: workspace.company_id.as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                role: assignment.role.clone(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                                modules: current.modules().to_vec(),
                            })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn current_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExecutiveEvidenceReadActor,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            current_authority_actor(
                connection,
                &actor.assignment_id,
                &actor.company_id,
                &actor.user_id,
                &actor.role,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                None,
                None,
                None,
                None,
                None,
                None,
                now,
            )
            .await
            .map_err(business)
        })
    }
}

fn mcp_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_UNAVAILABLE",
        "Executive MCP is temporarily unavailable. Retry later.",
    )
}

fn mcp_business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => mcp_unavailable(),
    }
}

fn work_strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Composition metric engine behind `data` / `catalog` / `metric`.
pub struct ExecutiveMcpEngine {
    pools: Arc<dyn ExecutiveMcpHoldingPools>,
}

impl ExecutiveMcpEngine {
    pub fn new(pools: Arc<dyn ExecutiveMcpHoldingPools>) -> Self {
        Self { pools }
    }

    fn view(actor: &McpActor) -> ExecutiveContextView {
        let work = &actor.work;
        ExecutiveContextView {
            holding_id: work
                .get("holdingId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: work
                .get("assignmentId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            role: work
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            scope_kind: if actor.department_id.is_some() {
                "department"
            } else if actor.branch_id.is_some() {
                "branch"
            } else {
                "holding"
            },
            role_revision: work
                .get("iam")
                .and_then(|iam| iam.get("queuedAssignmentVersion"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            identity_version: work
                .get("iam")
                .and_then(|iam| iam.get("identityVersion"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            beta: work.get("beta").and_then(Value::as_bool).unwrap_or(false),
            permissions: work_strings(work.get("permissions")),
            modules: work_strings(work.get("modules")),
        }
    }
}

impl ExecutiveMcpMetricEngine for ExecutiveMcpEngine {
    fn data<'a>(
        &'a self,
        _actor: &'a McpActor,
        _dashboard_id: &'a str,
        _filters: Option<&'a McpFilters>,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(mcp_unavailable()) })
    }

    fn catalog<'a>(&'a self, actor: &'a McpActor) -> McpToolFuture<'a, Value> {
        Box::pin(async move {
            let holding_id = actor
                .work
                .get("holdingId")
                .and_then(Value::as_str)
                .ok_or_else(mcp_unavailable)?;
            let pool: DatabasePool = self
                .pools
                .holding_pool(holding_id)
                .ok_or_else(mcp_unavailable)?;
            let view = Self::view(actor);
            let mut connection = pool.raw().acquire().await.map_err(|_| mcp_unavailable())?;
            let values = metric_catalog_values(&mut connection, &view)
                .await
                .map_err(mcp_business)?;
            serde_json::to_value(values).map_err(|_| mcp_unavailable())
        })
    }

    fn metric<'a>(
        &'a self,
        _actor: &'a McpActor,
        _metric: &'a str,
        _filters: &'a McpFilters,
        _breakdown: &'a str,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(mcp_unavailable()) })
    }
}
