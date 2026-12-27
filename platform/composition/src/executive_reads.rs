//! Composition HTTP exposure for the runtime Executive reads
//! (`read_metric_sources`, `can_view_ezze_demo`).
//!
//! Standalone like `executive_generation`/`executive_evidence_wave2`: this
//! module builds the router and resolves Account proof + selected Work
//! authority; the lead mounts [`executive_reads_router`] into the private
//! gateway. Metric sources dispatch on the caller-supplied `owner`/`kind`
//! through [`MetricSourcesResolver`] (owner public read-plan facades).
//! No business rules live here.
use crate::business_http::BusinessScopeSlugs;
use crate::ezze_narrative::EzzeNarrativeHttpTransport;
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::WorkScopeKind,
};
use erpx_platform_runtime_server::public::{
    executive_reads::{
        ExecutiveReadsHttpBackend, ExecutiveReadsHttpFuture, ExecutiveReadsHttpReply,
        ExecutiveReadsHttpRequest, ExecutiveReadsHttpTarget, EzzeMetrics, MetricSourceGroup,
        MetricSourceResolver, MetricSourcesDispatchRequest, RawMetricRow,
        WorkContext as ExecutiveWorkContext, can_view_ezze_demo, dispatch_metric_sources,
        executive_reads_http_router, generate_ezze_narrative, read_ezze_example_documents,
        read_ezze_metrics,
    },
    postgres::{DatabasePool, PgTransactionError, PgWorkFuture},
};
use erpx_platform_runtime_server::public::executive_ezze::{
    ExecutiveEzzeBackend, ExecutiveEzzeFuture, ExecutiveEzzeReads, EzzeActor,
    EzzeMetrics as DemoEzzeMetrics,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;
const MAX_BODY: usize = 256_000;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_READS_UNAVAILABLE",
        "The native Executive reads are unavailable.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "EXECUTIVE_READS_REQUEST_INVALID",
        "Provide one bounded Executive metric-source request.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct ExecutiveReadSources;

impl HoldingWorkSourcePreparation for ExecutiveReadSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct ExecutiveReadsTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub pool: DatabasePool,
}

fn access(destination: &'static str) -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "executive.access".into(),
        module: None,
        destination: destination.into(),
        api: true,
    }
}

/// Runtime Ezze gate view built from the verified selection, mirroring
/// `learning_actor` in `learning.rs`.
fn runtime_actor(current: &AuthorizedWorkContext) -> ExecutiveWorkContext {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    ExecutiveWorkContext {
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        user_id: current.user_id().as_str().to_owned(),
        role: assignment.role.clone(),
        assignment_scope: Some(
            match assignment.scope_kind {
                WorkScopeKind::Holding => "holding",
                WorkScopeKind::Branch => "branch",
                WorkScopeKind::Department => "department",
            }
            .to_owned(),
        ),
        permissions: Some(current.command_iam_metadata().permissions.clone()),
    }
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    json!({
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

/// Account proof, Holding audience and origin pinning, as in the Field
/// executive read handler. Returns the proof plus the pinned read scope.
async fn authorize(
    target: &ExecutiveReadsTarget,
    headers: &HeaderMap,
    destination: &'static str,
) -> Result<(ExecutiveWorkContext, Value), BusinessError> {
    let inbound = parse_inbound_account_request(&target.policy, headers)?;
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
    let (branch, department) = target.scopes.slugs(headers)?;
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    let company = target.company.clone();
    let expected_company = target.company.clone();
    let holding = target.holding.clone();
    target
        .authorizer
        .execute_with_sources_deferred(
            &target.host,
            inbound.into_proof(),
            move || captured.resolve_read(company),
            access(destination),
            ExecutiveReadSources,
            move |_connection, current| {
                let holding = holding.clone();
                let company = expected_company.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(missing().into());
                    }
                    Ok((runtime_actor(current), context(current)))
                })
            },
        )
        .await
        .map_err(business)
}

#[derive(Deserialize)]
struct MetricSourcesRequest {
    metric: String,
    owner: String,
    kind: String,
    #[serde(default)]
    breakdown: Option<String>,
    #[serde(default)]
    values: Vec<Value>,
    selection: MetricSourceGroup,
    #[serde(default)]
    raw: Vec<RawMetricRow>,
    description: String,
    #[serde(default)]
    reported: Option<String>,
}

fn validate(request: &MetricSourcesRequest) -> Result<(), BusinessError> {
    let breakdown = request.breakdown.as_deref().filter(|value| !value.is_empty());
    if request.metric.is_empty()
        || request.metric.len() > 128
        || request.owner.is_empty()
        || request.owner.len() > 64
        || request.kind.is_empty()
        || request.kind.len() > 256
        || breakdown.is_some_and(|value| value.len() > 64)
        || request.description.len() > 1024
        || request.selection.label.is_empty()
        || request.selection.label.len() > 1024
        || request.selection.page < 1
        || request.raw.len() > 1000
    {
        return Err(invalid());
    }
    Ok(())
}

/// Composition [`MetricSourceResolver`] (precedent: [`EzzeReadsBackend`]
/// below): dispatch `(owner, kind, breakdown)` to the owning crate's public read-plan
/// facade and pair its SQL with the caller-planned values carried here —
/// the port receives no values, the dispatch request owns them. `None`
/// means no facade covers the pair; the adapter fails closed with
/// `METRIC_SOURCE_RESOLVER_UNAVAILABLE`.
#[derive(Clone)]
pub struct MetricSourcesResolver {
    values: Vec<Value>,
}

impl MetricSourcesResolver {
    pub fn new(values: Vec<Value>) -> Self {
        Self { values }
    }
}

impl MetricSourceResolver for MetricSourcesResolver {
    fn resolve(&self, owner: &str, kind: &str, breakdown: Option<&str>) -> Option<(String, Vec<Value>)> {
        match owner {
            "crm" => erpx_crm_server::public::native_read_workspace_sql::read_statement(kind)
                .map(|statement| (statement.sql.to_owned(), self.values.clone())),
            "finance" => erpx_finance_server::public::native_finance_read::read_statement(kind)
                .map(|statement| (statement.sql.to_owned(), self.values.clone())),
            "identity_access" => {
                erpx_identity_access_server::public::control_read_plan::plan(kind, &self.values)
                    .ok()
                    .map(|plan| (plan.sql.to_owned(), plan.values))
            }
            "inventory" => erpx_inventory_server::public::native_command::read_statement(kind)
                .map(|statement| (statement.sql.to_owned(), self.values.clone())),
            // `commerce`: static `RD_EXEC_METRIC_*` kinds resolve via the
            // commerce registry, but the borrowed Customer 360 timeline
            // kinds (registered in the commerce facade, deliberately absent
            // from that registry) special-case to the Customer 360 dynamic
            // planner, which consumes the five axis flags leading `values`
            // and fail-closes on any other shape.
            #[cfg(feature = "existing-business")]
            "commerce" => {
                use erpx_commerce_server::public::native_commerce_read_sql::{
                    RD_C360_TIMELINE_METRIC_MONTH, RD_C360_TIMELINE_METRIC_SOURCE,
                };
                if kind == RD_C360_TIMELINE_METRIC_MONTH
                    || kind == RD_C360_TIMELINE_METRIC_SOURCE
                {
                    erpx_customer_360_server::public::native_360_read::plan_timeline_metric(
                        kind,
                        &self.values,
                    )
                } else {
                    erpx_commerce_server::public::native_commerce_read_sql::read_statement(kind)
                        .map(|statement| (statement.sql.to_owned(), self.values.clone()))
                }
            }
            // Scheduled kinds carry a `__LEARNING_SCHEDULED__` placeholder in
            // the static registry: plan them only via the compiled planner
            // (built kinds fail closed while unbuilt); no static fallback.
            "learning" if kind.contains("_scheduled_") => {
                erpx_learning_server::public::native_plan_sql::plan_learning_scheduled_compiled(
                    kind,
                    &self.values,
                )
            }
            "learning" => {
                erpx_learning_server::public::native_plan_sql::read_statement(kind)
                    .map(|sql| (sql.to_owned(), self.values.clone()))
            }
            #[cfg(feature = "existing-business")]
            "legal" => {
                erpx_legal_server::public::legal_read_plan::plan_legal_read(kind, &self.values)
                    .ok()
                    .map(|statement| (statement.sql, statement.values))
            }
            #[cfg(feature = "existing-business")]
            "customer_authority" => {
                erpx_customer_authority_server::public::owner_read::read_statement(kind)
                    .map(|statement| (statement.sql.to_owned(), self.values.clone()))
            }
            // `ecommerce` (kind = metric id): `build_query` needs the
            // breakdown plus the scope/range the caller already sends as
            // `values` in `build_query` order (company, branch twice,
            // department twice, then the two bounds on time-bounded
            // metrics). Rebuild the statement from those binds; fail
            // closed (missing breakdown, wrong shape, invalid scope/range,
            // or rebuilt binds differing from the caller's) until the TS
            // caller sends `breakdown`.
            #[cfg(feature = "existing-business")]
            "ecommerce" => {
                use erpx_ecommerce_server::public::native_exec_metric::{
                    BindValue, Breakdown, Metric, Scope, build_query, validate_range,
                    validate_scope,
                };
                let metric = Metric::parse(kind)?;
                let breakdown = Breakdown::parse(breakdown?);
                let text: fn(&Value) -> Option<Option<&str>> = |value| match value {
                    Value::String(text) => Some(Some(text.as_str())),
                    Value::Null => Some(None),
                    _ => None,
                };
                let (company, branch, department) = match self.values.as_slice() {
                    [Value::String(company), branch, branch_again, department, department_again, ..]
                        if branch == branch_again && department == department_again =>
                    {
                        (company.as_str(), text(branch)?, text(department)?)
                    }
                    _ => return None,
                };
                let expected = if matches!(metric, Metric::OpenCarts) { 5 } else { 7 };
                if self.values.len() != expected {
                    return None;
                }
                let (from_at, to_exclusive) = if expected == 5 {
                    (1, 2)
                } else {
                    (self.values[5].as_i64()?, self.values[6].as_i64()?)
                };
                let scope = Scope { company_id: company, branch_id: branch, department_id: department };
                validate_scope(&scope).ok()?;
                validate_range(from_at, to_exclusive).ok()?;
                let spec = build_query(metric, breakdown, &scope, from_at, to_exclusive);
                let values = spec
                    .values
                    .iter()
                    .map(|value| match value {
                        BindValue::Text(Some(text)) => Value::String(text.clone()),
                        BindValue::Text(None) => Value::Null,
                        BindValue::Int(number) => json!(*number),
                    })
                    .collect::<Vec<Value>>();
                (values == self.values).then_some((spec.sql, values))
            }
            #[cfg(feature = "existing-business")]
            "manufacturing" => {
                use erpx_manufacturing_server::public::executive_metric::{
                    DAY_MS, MetricActor, MetricFilters, MetricId, exec_plan,
                };
                let enforced = kind.ends_with("-enforced");
                let base = kind.strip_suffix("-enforced").unwrap_or(kind);
                let (metric, breakdown) = match base {
                    "metric-orders-month" => (MetricId::CompletedOrders, "month"),
                    "metric-orders-branch" => (MetricId::CompletedOrders, "branch"),
                    "metric-orders-month-scrap" => (MetricId::OrdersWithScrap, "month"),
                    "metric-orders-branch-scrap" => (MetricId::OrdersWithScrap, "branch"),
                    "metric-production-cost-month" => (MetricId::ProductionCost, "month"),
                    "metric-production-cost-branch" => (MetricId::ProductionCost, "branch"),
                    "metric-production-cost-product" => (MetricId::ProductionCost, "product"),
                    "metric-production-cost-warehouse" => (MetricId::ProductionCost, "warehouse"),
                    "metric-production-cost-total" => (MetricId::ProductionCost, "total"),
                    _ => return None,
                };
                let text: fn(&Value) -> Option<Option<&str>> = |value| match value {
                    Value::String(text) if !text.is_empty() => Some(Some(text.as_str())),
                    Value::Null => Some(None),
                    _ => None,
                };
                let cost = metric == MetricId::ProductionCost;
                let width = match (cost, enforced) {
                    (true, true) => 10,
                    (true, false) => 6,
                    (false, true) => 9,
                    (false, false) => 5,
                };
                if self.values.len() != width {
                    return None;
                }
                let at = width - 4;
                if self.values[at] != self.values[at + 1] {
                    return None;
                }
                let branch = text(&self.values[at])?;
                let from_ms = self.values[width - 2].as_i64()?;
                let to_ms = self.values[width - 1].as_i64()?.checked_sub(DAY_MS)?;
                let (department, assignment, user, role) = if enforced {
                    (
                        text(&self.values[0])?,
                        self.values[1].as_str().filter(|value| !value.is_empty()),
                        self.values[2].as_str().filter(|value| !value.is_empty()),
                        self.values[3].as_str().filter(|value| !value.is_empty()),
                    )
                } else {
                    (None, None, None, None)
                };
                let required = |index: usize| {
                    self.values[index]
                        .as_str()
                        .filter(|value| !value.is_empty())
                };
                let (currency, company) = if cost {
                    (
                        required(if enforced { 4 } else { 0 })?,
                        required(if enforced { 5 } else { 1 })?,
                    )
                } else {
                    ("", required(if enforced { 4 } else { 0 })?)
                };
                let actor = MetricActor {
                    company_id: company,
                    branch_id: branch,
                    department_id: department,
                    assignment_id: assignment.unwrap_or_default(),
                    user_id: user.unwrap_or_default(),
                    role: role.unwrap_or_default(),
                };
                let filters = MetricFilters {
                    currency,
                    from_ms,
                    to_ms,
                };
                let plan = exec_plan(&actor, &filters, enforced, metric, breakdown).ok()?;
                if plan.kind != kind {
                    return None;
                }
                let tail = plan.values.len() - 2;
                let rebuilt = plan
                    .values
                    .iter()
                    .enumerate()
                    .map(|(index, value)| match (index >= tail, value) {
                        (_, None) => Some(Value::Null),
                        (true, Some(text)) => text
                            .parse::<i64>()
                            .ok()
                            .map(|number| json!(number)),
                        (false, Some(text)) => Some(Value::String(text.clone())),
                    })
                    .collect::<Option<Vec<Value>>>()?;
                if rebuilt != self.values {
                    return None;
                }
                let statement =
                    erpx_manufacturing_server::public::native_command::read_statement(plan.kind)?;
                Some((statement.sql.to_owned(), rebuilt))
            }
            #[cfg(feature = "existing-business")]
            "collaboration"
                if matches!(
                    kind,
                    "executive_metric_collaboration_thread_activity_month"
                        | "executive_metric_collaboration_thread_activity_default"
                ) =>
            {
                use erpx_collaboration_server::public::notification_statement::{
                    NotificationStatementInput, plan_values_statement,
                };
                let (binds, runtime) = self.values.split_at(self.values.len().checked_sub(1)?);
                let input = NotificationStatementInput {
                    kind: Some(kind.to_owned()),
                    runtime_predicate: Some(runtime[0].as_str()?.to_owned()),
                    values_json: Some(serde_json::to_string(binds).ok()?),
                    ..Default::default()
                };
                plan_values_statement(kind, &input)
                    .and_then(Result::ok)
                    .map(|statement| (statement.sql, statement.values))
            }
            // All other owners too.
            _ => None,
        }
    }
}

type Targets = Arc<BTreeMap<(String, String, String), ExecutiveReadsTarget>>;

fn pick<'a, V>(
    targets: &'a BTreeMap<(String, String, String), V>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a V, BusinessError> {
    let host = unique_request_header(headers, "host")?.ok_or_else(missing)?;
    if let Some(company) = unique_request_header(headers, "x-erpx-context-company")? {
        targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)
    } else {
        let mut candidates = targets
            .iter()
            .filter(|((h, s, _), _)| h == host && s == slug);
        let (_, value) = candidates.next().ok_or_else(missing)?;
        if candidates.next().is_some() {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            ));
        }
        Ok(value)
    }
}

/// Build the owner router bound to the configured Holding targets. Lead
/// mounts the returned Router into the private gateway.
pub fn executive_reads_router(
    targets: Vec<ExecutiveReadsTarget>,
) -> Result<Router, BusinessError> {
    let ezze = executive_reads_ezze_router(targets.clone())?;
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company.as_str().to_owned(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive/ezze-demo/access",
            get(read_ezze_access),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/executive/metric-sources",
            post(read_sources),
        )
        .with_state(Arc::new(configured))
        .merge(ezze))
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    let mut response = match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => {
            let status = match error.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            (
                status,
                Json(json!({"error": {"code": error.code, "message": error.message}})),
            )
                .into_response()
        }
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "private, no-store".parse().expect("fixed cache policy"));
    response
}

async fn read_ezze_access(
    State(targets): State<Targets>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = pick(&targets, &headers, &holding_slug)?;
        let (actor, context) = authorize(target, &headers, "executive/ezze-demo").await?;
        let dev = std::env::var("NODE_ENV").as_deref() == Ok("development");
        if !can_view_ezze_demo(&actor, Some(host), dev) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "EZZE_DEMO_ACCESS_REQUIRED",
                "Select the Ezze Demo Owner work role.",
            ));
        }
        Ok(json!({"data": {"available": true}, "context": context}))
    }
    .await;
    respond(result)
}

async fn read_sources(
    State(targets): State<Targets>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let result = async {
        let target = pick(&targets, &headers, &holding_slug)?;
        let bytes = axum::body::to_bytes(body, MAX_BODY)
            .await
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "This report request is too large."))?;
        let request: MetricSourcesRequest =
            serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        validate(&request)?;
        let (_actor, context) = authorize(target, &headers, "executive/metric-sources").await?;
        let resolver = MetricSourcesResolver::new(request.values.clone());
        let dispatch = MetricSourcesDispatchRequest {
            metric: request.metric.clone(),
            owner: request.owner.clone(),
            kind: request.kind.clone(),
            breakdown: request.breakdown.clone(),
            values: request.values.clone(),
            selection: request.selection.clone(),
            raw: request.raw.clone(),
            description: request.description.clone(),
            reported: request.reported.clone(),
        };
        let page = dispatch_metric_sources(target.pool.raw(), &dispatch, Some(&resolver)).await?;
        let data = serde_json::to_value(page).map_err(|_| unavailable())?;
        Ok(json!({"data": data, "context": context}))
    }
    .await;
    respond(result)
}

// -- Ezze backend for `executive_reads_http_router` ---------------------------
// Mirrors `read_ezze_access`/`read_sources` above: `authorize` resolves the
// Account proof + selected Work context (`runtime_actor`/`context`), then the
// owner-local core reads run on the Holding pool; the narrative goes through
// the composition `EzzeNarrativeHttpTransport`. Lead mounts
// `executive_reads_ezze_router` beside `executive_reads_router`.

pub struct EzzeReadsBackend {
    target: ExecutiveReadsTarget,
    narrative: Arc<EzzeNarrativeHttpTransport>,
}

impl EzzeReadsBackend {
    pub fn new(target: ExecutiveReadsTarget) -> Result<Self, BusinessError> {
        Ok(Self {
            target,
            narrative: Arc::new(EzzeNarrativeHttpTransport::new()?),
        })
    }
}

pub fn ezze_http_targets(
    targets: &[ExecutiveReadsTarget],
) -> Result<Vec<ExecutiveReadsHttpTarget>, BusinessError> {
    targets
        .iter()
        .map(|target| {
            Ok(ExecutiveReadsHttpTarget {
                host: target.host.clone(),
                holding_slug: target.holding_slug.clone(),
                company: target.company.as_str().to_owned(),
                backend: Arc::new(EzzeReadsBackend::new(target.clone())?),
            })
        })
        .collect()
}

/// Build the Ezze HTTP router bound to the same Holding targets as
/// [`executive_reads_router`]. Lead mounts beside that router.
pub fn executive_reads_ezze_router(
    targets: Vec<ExecutiveReadsTarget>,
) -> Result<Router, BusinessError> {
    executive_reads_http_router(ezze_http_targets(&targets)?)
}

impl ExecutiveReadsHttpBackend for EzzeReadsBackend {
    fn ezze_metrics<'a>(
        &'a self,
        request: ExecutiveReadsHttpRequest<'a>,
    ) -> ExecutiveReadsHttpFuture<'a> {
        Box::pin(async move {
            let (actor, context) =
                authorize(&self.target, request.headers, "executive/ezze-demo").await?;
            let metrics =
                read_ezze_metrics(self.target.pool.raw(), &actor, Some(request.host)).await?;
            let data = serde_json::to_value(metrics).map_err(|_| unavailable())?;
            Ok(ExecutiveReadsHttpReply { data, context })
        })
    }

    fn ezze_documents<'a>(
        &'a self,
        request: ExecutiveReadsHttpRequest<'a>,
    ) -> ExecutiveReadsHttpFuture<'a> {
        Box::pin(async move {
            let (actor, context) =
                authorize(&self.target, request.headers, "executive/ezze-demo").await?;
            let documents =
                read_ezze_example_documents(self.target.pool.raw(), &actor, Some(request.host))
                    .await?;
            let data = serde_json::to_value(documents).map_err(|_| unavailable())?;
            Ok(ExecutiveReadsHttpReply { data, context })
        })
    }

    fn ezze_narrative<'a>(
        &'a self,
        request: ExecutiveReadsHttpRequest<'a>,
        metrics: &'a EzzeMetrics,
    ) -> ExecutiveReadsHttpFuture<'a> {
        Box::pin(async move {
            let (actor, context) =
                authorize(&self.target, request.headers, "executive/ezze-demo").await?;
            let narrative = generate_ezze_narrative(
                &actor,
                Some(request.host),
                metrics,
                &*self.narrative,
            )
            .await?;
            let data = serde_json::to_value(narrative).map_err(|_| unavailable())?;
            Ok(ExecutiveReadsHttpReply { data, context })
        })
    }
}

// -- Ezze demo wrapper backend for `executive_ezze_router` ---------------------
// `resolve_actor` authorizes once and caches the verified reads beside
// the projected `EzzeActor`; the envelope reads receive only the
// actor, so they re-find their target, pool and context echo through
// the cache keyed by (user, assignment, revision).

#[derive(Clone)]
struct EzzeDemoEntry {
    target: ExecutiveReadsTarget,
    runtime_actor: ExecutiveWorkContext,
    context: Value,
    host: String,
}

pub struct EzzeDemoBackend {
    targets: BTreeMap<(String, String, String), ExecutiveReadsTarget>,
    narrative: Arc<EzzeNarrativeHttpTransport>,
    cache: std::sync::Mutex<std::collections::HashMap<(String, String, i64), EzzeDemoEntry>>,
}

pub fn executive_ezze_backend(
    targets: Vec<ExecutiveReadsTarget>,
) -> Result<Arc<dyn ExecutiveEzzeBackend>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company.as_str().to_owned(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(unavailable());
        }
    }
    Ok(Arc::new(EzzeDemoBackend {
        targets: configured,
        narrative: Arc::new(EzzeNarrativeHttpTransport::new()?),
        cache: std::sync::Mutex::new(std::collections::HashMap::new()),
    }))
}

fn ezze_actor(runtime_actor: &ExecutiveWorkContext, context: &Value) -> EzzeActor {
    let texts = |key: &str| -> Vec<String> {
        context
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    EzzeActor {
        holding_id: runtime_actor.holding_id.clone(),
        user_id: runtime_actor.user_id.clone(),
        company_id: runtime_actor.company_id.clone(),
        branch_id: runtime_actor.branch_id.clone(),
        department_id: runtime_actor.department_id.clone(),
        scope_kind: context["assignmentScopeKind"]
            .as_str()
            .unwrap_or("holding")
            .to_owned(),
        branch_slug: context["branchSlug"].as_str().map(str::to_owned),
        department_slug: context["departmentSlug"].as_str().map(str::to_owned),
        assignment_id: context["assignmentId"].as_str().unwrap_or_default().to_owned(),
        assignment_version: context["assignmentVersion"].as_i64().unwrap_or(0),
        revision: context["revision"].as_i64().unwrap_or(0),
        role: runtime_actor.role.clone(),
        assignment_scope: runtime_actor.assignment_scope.clone(),
        modules: texts("modules"),
        permissions: texts("permissions"),
        iam_present: true,
    }
}

fn work_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORK_CONTEXT_CHANGED",
        "The Work context changed.",
    )
}

fn demo_lower_error(error: BusinessError) -> BusinessError {
    if error.code == "EZZE_DEMO_ACCESS_REQUIRED"
        || !matches!(error.kind, FailureKind::Unavailable)
    {
        error
    } else {
        BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_EXECUTIVE_READS_UNAVAILABLE",
            error.message,
        )
    }
}

impl EzzeDemoBackend {
    fn entry(&self, actor: &EzzeActor) -> Result<EzzeDemoEntry, BusinessError> {
        let key = (
            actor.user_id.clone(),
            actor.assignment_id.clone(),
            actor.revision,
        );
        self.cache
            .lock()
            .map_err(|_| unavailable())?
            .get(&key)
            .cloned()
            .ok_or_else(work_context_changed)
    }
}

impl ExecutiveEzzeReads for EzzeDemoBackend {
    fn metrics_envelope<'a>(&'a self, actor: &'a EzzeActor) -> ExecutiveEzzeFuture<'a, Value> {
        Box::pin(async move {
            let entry = self.entry(actor)?;
            let metrics = read_ezze_metrics(
                entry.target.pool.raw(),
                &entry.runtime_actor,
                Some(&entry.host),
            )
            .await
            .map_err(demo_lower_error)?;
            let data = serde_json::to_value(metrics).map_err(|_| unavailable())?;
            Ok(json!({"data": data, "context": entry.context}))
        })
    }

    fn narrative_envelope<'a>(
        &'a self,
        actor: &'a EzzeActor,
        metrics: &'a DemoEzzeMetrics,
    ) -> ExecutiveEzzeFuture<'a, Value> {
        Box::pin(async move {
            let entry = self.entry(actor)?;
            let metrics = EzzeMetrics {
                sales_count: metrics.sales_count,
                sales_minor: metrics.sales_minor,
                staff_count: metrics.staff_count,
                receivable_count: metrics.receivable_count,
                receivable_minor: metrics.receivable_minor,
                payable_count: metrics.payable_count,
                payable_minor: metrics.payable_minor,
                updated_at: metrics.updated_at,
            };
            let narrative = generate_ezze_narrative(
                &entry.runtime_actor,
                Some(&entry.host),
                &metrics,
                &*self.narrative,
            )
            .await
            .map_err(demo_lower_error)?;
            let data = serde_json::to_value(narrative).map_err(|_| unavailable())?;
            Ok(json!({"data": data, "context": entry.context}))
        })
    }
}

impl ExecutiveEzzeBackend for EzzeDemoBackend {
    fn resolve_actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> ExecutiveEzzeFuture<'a, EzzeActor> {
        Box::pin(async move {
            let host = unique_request_header(headers, "host")?.ok_or_else(missing)?;
            let target = pick(&self.targets, headers, holding_slug)?;
            let (runtime_actor, context) =
                authorize(target, headers, "executive/ezze-demo").await?;
            let actor = ezze_actor(&runtime_actor, &context);
            let entry = EzzeDemoEntry {
                target: target.clone(),
                runtime_actor,
                context,
                host: host.to_owned(),
            };
            let key = (
                actor.user_id.clone(),
                actor.assignment_id.clone(),
                actor.revision,
            );
            let _ = self.cache
                .lock()
                .map_err(|_| unavailable())?
                .insert(key, entry);
            Ok(actor)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderName;

    fn headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.example.test".parse().unwrap());
        if let Some(company) = company {
            headers.insert(
                HeaderName::from_static("x-erpx-context-company"),
                company.parse().unwrap(),
            );
        }
        headers
    }

    fn targets() -> BTreeMap<(String, String, String), &'static str> {
        BTreeMap::from([
            (
                (
                    "acme.example.test".to_owned(),
                    "acme".to_owned(),
                    "company-1".to_owned(),
                ),
                "company-1",
            ),
            (
                (
                    "acme.example.test".to_owned(),
                    "acme".to_owned(),
                    "company-2".to_owned(),
                ),
                "company-2",
            ),
        ])
    }

    #[test]
    fn pick_selects_company_and_rejects_wrong_or_missing_selection() {
        let targets = targets();
        assert_eq!(
            pick(&targets, &headers(Some("company-2")), "acme").unwrap(),
            &"company-2"
        );
        assert_eq!(
            pick(&targets, &headers(Some("company-1")), "acme").unwrap(),
            &"company-1"
        );
        let wrong = match pick(&targets, &headers(Some("company-9")), "acme") {
            Ok(_) => panic!("wrong company must not resolve"),
            Err(error) => error,
        };
        assert_eq!(wrong.code, "NOT_FOUND");
        let missing = match pick(&targets, &headers(None), "acme") {
            Ok(_) => panic!("missing company must not resolve"),
            Err(error) => error,
        };
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        let single = BTreeMap::from([(
            (
                "acme.example.test".to_owned(),
                "acme".to_owned(),
                "company-1".to_owned(),
            ),
            "company-1",
        )]);
        assert_eq!(pick(&single, &headers(None), "acme").unwrap(), &"company-1");
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn manufacturing_metric_sources_rebuild_and_fail_closed() {
        use serde_json::json;
        let day = 86_400_000_i64;
        let cost = vec![
            json!("d1"),
            json!("a1"),
            json!("u1"),
            json!("operator"),
            json!("THB"),
            json!("c1"),
            json!("b1"),
            json!("b1"),
            json!(1_000),
            json!(2_000 + day),
        ];
        let resolved = MetricSourcesResolver::new(cost.clone())
            .resolve("manufacturing", "metric-production-cost-month-enforced", None)
            .unwrap();
        assert!(resolved.0.starts_with("SELECT"));
        assert_eq!(resolved.1, cost);
        let orders = vec![json!("c1"), Value::Null, Value::Null, json!(1_000), json!(2_000 + day)];
        let resolved = MetricSourcesResolver::new(orders.clone())
            .resolve("manufacturing", "metric-orders-branch-scrap", None)
            .unwrap();
        assert!(resolved.0.starts_with("SELECT"));
        assert_eq!(resolved.1, orders);
        let tampered = vec![json!("c1"), json!("b1"), json!("b2"), json!(1_000), json!(2_000 + day)];
        assert!(
            MetricSourcesResolver::new(tampered)
                .resolve("manufacturing", "metric-orders-month", None)
                .is_none()
        );
        assert!(
            MetricSourcesResolver::new(orders.clone())
                .resolve("manufacturing", "metric-orders-month-enforced", None)
                .is_none()
        );
        assert!(
            MetricSourcesResolver::new(orders)
                .resolve("manufacturing", "metric-unknown", None)
                .is_none()
        );
    }
}
