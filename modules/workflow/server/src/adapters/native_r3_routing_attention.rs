//! Native R3 adapters for the routing-attention route
//! (`GET /api/v1/holdings/{holdingSlug}/routing-attention`).
//!
//! Transport mirrors the retained workplace handler: session actor from
//! `requireWorkContext(slug)` (composition closure, never minted here),
//! `routingAttention(actor, Object.fromEntries(searchParams))`, answered as
//! `Response.json({data}, Cache-Control: private, no-store)` with the shared
//! `{error:{code,message}}` mapping. `canonicalDestinationLinks` is a no-op
//! on both envelopes (no field name ends in `Href`/`_href`).
//!
//! The owner page reads execute here: one pinned statement per flow kind
//! (`$1`=company, `$2`=after cursor, `LIMIT 100`), byte-equal to the owners'
//! native workflow-document page reads, with the retained expense open vs
//! package-scoped selection (`peoplePackageEnforcementMode`: only
//! `enforced` scopes; shadow/disabled keep the open page). Company
//! authority, per-kind flow access and flow resolution stay behind the
//! owner-prepared factory ([`ports_of`] → [`PgPorts`], delegating to
//! the landed `PgRoutingAttentionPorts`), exactly as the retained TS
//! adapter composes `companyAuthority` + `requireFlowAccess` +
//! `resolveFlow`; composition supplies only the session resolver
//! ([`routing_actor_of`]) and the resolver/access makers. Each port
//! call acquires its own connection.

use crate::adapters::routing_attention_ports::{
    PgRoutingAttentionPorts, RoutingFlowAccessPort, RoutingFlowResolverPort,
};
use crate::application::routing_attention::{
    RoutingAttentionActor as LandedActor, RoutingAttentionPorts as LandedPorts,
};
use crate::domain::flow_resolution::FlowResolutionActor;
use crate::domain::native_r3_routing_attention::{
    FlowKind, RoutingActor, RoutingFlow, RoutingFuture, RoutingPorts, RoutingQuery, RoutingRow,
    routing_attention,
};
use crate::domain::routing_attention::{
    FlowKind as LandedKind, RoutingAttentionFlow as LandedFlow,
    RoutingAttentionRow as LandedRow, RoutingQuery as LandedQuery,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Column, PgPool, Row};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ROUTING_ATTENTION_UNAVAILABLE",
        "The native routing-attention owner is unavailable.",
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Retained `peoplePackageEnforcementMode` mirror: only `enforced` selects
/// the scoped expense page; shadow keeps the open page (its observation
/// read never changes the rows).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PeopleEnforcement {
    Disabled,
    Shadow,
    Enforced,
}

fn enforcement_from(
    mode: Option<&str>,
    environment: Option<&str>,
) -> Result<PeopleEnforcement, BusinessError> {
    let mode = match mode.unwrap_or("disabled") {
        "disabled" => PeopleEnforcement::Disabled,
        "shadow" => PeopleEnforcement::Shadow,
        "enforced" => PeopleEnforcement::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PeopleEnforcement::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn people_enforcement() -> Result<PeopleEnforcement, BusinessError> {
    enforcement_from(
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").ok().as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

/// Pinned per-owner document-page SQL (`$1`=company, `$2`=after cursor).
/// The enforced expense arm is whitespace-normalized only; its clauses are
/// the owner scoped literal (people-expenses purchase + people parent pack).
fn page_sql(kind: FlowKind, expense_enforced: bool) -> &'static str {
    match kind {
        FlowKind::Expense if expense_enforced => {
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id>$2 AND EXISTS(WITH expense_company_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM expense_company_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=finance_expenses.company_id AND starts_at<=expense_company_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=finance_expenses.company_id AND retained_at<=expense_company_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-expenses' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=finance_expenses.company_id AND starts_at<=expense_company_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=finance_expenses.company_id AND retained_at<=expense_company_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1))))) ORDER BY id LIMIT 100"
        }
        FlowKind::Expense => {
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id>$2 AND TRUE ORDER BY id LIMIT 100"
        }
        FlowKind::Leave => {
            "SELECT * FROM leave_requests WHERE company_id=$1 AND id>$2 AND TRUE ORDER BY id LIMIT 100"
        }
        FlowKind::Payroll => {
            "SELECT * FROM hr_payroll_runs WHERE company_id=$1 AND id>$2 AND TRUE ORDER BY id LIMIT 100"
        }
        FlowKind::StaffTask => {
            "SELECT * FROM staff_tasks WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::Request => {
            "SELECT * FROM employee_requests WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::Record => {
            "SELECT * FROM workspace_records WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::StockCount => {
            "SELECT * FROM inventory_counts WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::Transfer => {
            "SELECT * FROM inventory_transfers WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::Order => {
            "SELECT * FROM commerce_orders WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::Invoice => {
            "SELECT * FROM finance_invoices WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
        FlowKind::Journal => {
            "SELECT * FROM finance_journals WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        }
    }
}

/// Retained `Row` access: `str()` of a missing/null/non-text value is the
/// empty string; JSON scalars stringify like JS `String(value)`.
fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>(name) {
        return match value {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        };
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value.to_string();
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return value.to_string();
    }
    String::new()
}

/// JS truthiness of `row.archived_at` over the text projection: null
/// (empty), `0` and `false` are falsy.
fn archived_truthy(value: &str) -> bool {
    !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
}

fn optional(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

/// Project retained `SELECT *` fields onto the scan row exactly as the TS
/// scan reads them (`id`, `archived_at`, `source_type`, title fallbacks).
fn row_from_fields(fields: &BTreeMap<String, String>) -> RoutingRow {
    let get = |name: &str| fields.get(name).map(String::as_str).unwrap_or("");
    RoutingRow {
        id: get("id").to_owned(),
        archived: archived_truthy(get("archived_at")),
        source_type: optional(get("source_type")),
        title: optional(get("title")),
        number: optional(get("number")),
        invoice_number: optional(get("invoice_number")),
        journal_number: optional(get("journal_number")),
        merchant: optional(get("merchant")),
        pay_date: optional(get("pay_date")),
    }
}

fn row_from_pg(row: &sqlx::postgres::PgRow) -> RoutingRow {
    let fields: BTreeMap<String, String> = row
        .columns()
        .iter()
        .map(|column| {
            let name = column.name().to_owned();
            (name.clone(), text_of(row, &name))
        })
        .collect();
    row_from_fields(&fields)
}

/// Execute one owner page on the Holding pool. Pool/SQL failures surface
/// as `ROUTING_ATTENTION_UNAVAILABLE`; enforcement misconfiguration keeps
/// its retained `PACKAGE_ENFORCEMENT_*` codes.
pub async fn page_rows(
    pool: &PgPool,
    company_id: &str,
    after: &str,
    query: &RoutingQuery,
) -> Result<Vec<RoutingRow>, BusinessError> {
    let enforced = if query.kind == FlowKind::Expense {
        people_enforcement()? == PeopleEnforcement::Enforced
    } else {
        false
    };
    let mut connection = pool.acquire().await.map_err(|_| unavailable())?;
    let rows = sqlx::query(page_sql(query.kind, enforced))
        .bind(company_id)
        .bind(after)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_from_pg).collect())
}

pub type RoutingHttpFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Resolves both request actors from the headers: the narrow
/// [`RoutingActor`] for the manager gate, captured beside the full
/// [`FlowResolutionActor`] the flow ports bind — the same pair the
/// landed `PgRoutingBackend` consumes, so one composition resolver
/// serves either router. Composition supplies the session resolution
/// (the retained `requireWorkContext` result); this adapter never
/// mints a session or actor.
pub type RoutingActorOf = Arc<
    dyn Fn(&HeaderMap) -> Result<(RoutingActor, FlowResolutionActor), BusinessError>
        + Send
        + Sync,
>;

/// Builds the owner ports for one scan from a clone of the adapter
/// pool and both resolved actors. The ports own connection
/// acquisition per call, so no borrowed connection crosses this
/// factory boundary.
pub type RoutingPortsOf<S> =
    Arc<dyn Fn(PgPool, &RoutingActor, &FlowResolutionActor) -> S + Send + Sync>;

fn narrow(flow: &FlowResolutionActor) -> RoutingActor {
    RoutingActor::new(
        flow.user_id.clone(),
        flow.company_id.clone(),
        flow.branch_id.clone(),
        flow.department_id.clone(),
    )
}

/// Wrap one composition session resolver (`headers →
/// FlowResolutionActor`, the retained `requireWorkContext` result) as
/// a [`RoutingActorOf`]: the owner derives the narrow scan actor
/// from the full flow actor instead of composition resolving both.
pub fn routing_actor_of<F>(resolve: F) -> RoutingActorOf
where
    F: Fn(&HeaderMap) -> Result<FlowResolutionActor, BusinessError> + Send + Sync + 'static,
{
    Arc::new(move |headers| resolve(headers).map(|flow| (narrow(&flow), flow)))
}

fn kind_of(kind: FlowKind) -> LandedKind {
    match kind {
        FlowKind::Expense => LandedKind::Expense,
        FlowKind::Leave => LandedKind::Leave,
        FlowKind::StaffTask => LandedKind::StaffTask,
        FlowKind::Request => LandedKind::Request,
        FlowKind::StockCount => LandedKind::StockCount,
        FlowKind::Transfer => LandedKind::Transfer,
        FlowKind::Order => LandedKind::Order,
        FlowKind::Invoice => LandedKind::Invoice,
        FlowKind::Journal => LandedKind::Journal,
        FlowKind::Payroll => LandedKind::Payroll,
        FlowKind::Record => LandedKind::Record,
    }
}

fn row_of(row: LandedRow) -> RoutingRow {
    RoutingRow {
        id: row.id,
        archived: row.archived,
        source_type: row.source_type,
        title: row.title,
        number: row.number,
        invoice_number: row.invoice_number,
        journal_number: row.journal_number,
        merchant: row.merchant,
        pay_date: row.pay_date,
    }
}

fn flow_of(flow: LandedFlow) -> RoutingFlow {
    RoutingFlow {
        state: flow.state,
        blocker: flow.blocker,
        can_manage: flow.can_manage,
        action: flow.action,
        team: flow.team,
        record_version: flow.record_version,
        route_version: flow.route_version,
    }
}

/// Production [`RoutingPorts`] over the Holding pool: delegates to
/// the landed [`PgRoutingAttentionPorts`] (pinned page SQL,
/// `PgCompanyAuthority`, combined flow resolver, per-kind access
/// port), projecting its rows/flows onto the native scan types. Like
/// the landed ports, per-call narrow actors are ignored in favor of
/// the stored full [`FlowResolutionActor`].
pub struct PgPorts<R, G> {
    inner: PgRoutingAttentionPorts<R, G>,
}

impl<R, G> PgPorts<R, G> {
    pub fn new(pool: PgPool, flow_actor: FlowResolutionActor, resolver: R, access: G) -> Self {
        Self {
            inner: PgRoutingAttentionPorts::new(pool, flow_actor, resolver, access),
        }
    }
}

impl<R: RoutingFlowResolverPort, G: RoutingFlowAccessPort> RoutingPorts for PgPorts<R, G> {
    fn rows<'a>(
        &'a mut self,
        company_id: &'a str,
        after: &'a str,
        query: &'a RoutingQuery,
    ) -> RoutingFuture<'a, Vec<RoutingRow>> {
        Box::pin(async move {
            let query = LandedQuery {
                kind: kind_of(query.kind),
                after: after.to_owned(),
                limit: query.limit,
            };
            let rows = self.inner.rows(company_id, after, &query).await?;
            Ok(rows.into_iter().map(row_of).collect())
        })
    }

    fn company_authority<'a>(
        &'a mut self,
        actor: &'a RoutingActor,
    ) -> RoutingFuture<'a, bool> {
        Box::pin(async move {
            self.inner.company_authority(&landed_actor(actor)).await
        })
    }

    fn flow_access<'a>(
        &'a mut self,
        actor: &'a RoutingActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, ()> {
        Box::pin(async move {
            self.inner
                .flow_access(&landed_actor(actor), kind_of(kind), id)
                .await
        })
    }

    fn resolve_flow<'a>(
        &'a mut self,
        actor: &'a RoutingActor,
        kind: FlowKind,
        id: &'a str,
    ) -> RoutingFuture<'a, RoutingFlow> {
        Box::pin(async move {
            let flow = self
                .inner
                .resolve_flow(&landed_actor(actor), kind_of(kind), id)
                .await?;
            Ok(flow_of(flow))
        })
    }
}

fn landed_actor(actor: &RoutingActor) -> LandedActor {
    LandedActor::new(
        actor.user_id.clone(),
        actor.company_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
    )
}

/// Build the [`RoutingPortsOf`] factory composition hands to
/// [`PgRoutingAttentionBackend`]: per scan it constructs the
/// combined flow resolver and the per-kind flow-access readers from
/// the resolved full actor (guards capture Holding/actor context, as
/// the retained adapters re-resolve per call). Until the per-kind
/// detail readers are bound, composition passes a maker returning
/// `()` — the landed fail-closed access port — so the scan fails
/// loud per row instead of silently dropping rows.
pub fn ports_of<R, G, MR, MG>(
    make_resolver: MR,
    make_access: MG,
) -> RoutingPortsOf<PgPorts<R, G>>
where
    MR: Fn(&FlowResolutionActor) -> R + Send + Sync + 'static,
    MG: Fn(&FlowResolutionActor) -> G + Send + Sync + 'static,
{
    Arc::new(move |pool, _actor, flow| {
        PgPorts::new(pool, flow.clone(), make_resolver(flow), make_access(flow))
    })
}

pub struct RoutingHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: RoutingQuery,
}

#[derive(Clone, Debug)]
pub struct RoutingHttpResponse {
    pub data: Value,
}

impl RoutingHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait RoutingHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: RoutingHttpRequest<'a>,
    ) -> RoutingHttpFuture<'a, RoutingHttpResponse>;
}

/// PostgreSQL backend: one scan through the owner-prepared ports
/// ([`ports_of`]). The factory receives a pool clone plus both
/// resolved actors and owns per-call connection acquisition, so no
/// borrowed connection crosses the factory boundary.
pub struct PgRoutingAttentionBackend<S> {
    pool: PgPool,
    ports_of: RoutingPortsOf<S>,
    actor_of: RoutingActorOf,
}

impl<S> PgRoutingAttentionBackend<S> {
    pub fn new(pool: PgPool, ports_of: RoutingPortsOf<S>, actor_of: RoutingActorOf) -> Self {
        Self { pool, ports_of, actor_of }
    }
}

impl<S: RoutingPorts> RoutingHttpBackend for PgRoutingAttentionBackend<S> {
    fn execute<'a>(
        &'a self,
        request: RoutingHttpRequest<'a>,
    ) -> RoutingHttpFuture<'a, RoutingHttpResponse> {
        Box::pin(async move {
            let (actor, flow_actor) = (self.actor_of)(request.headers)?;
            let mut ports = (self.ports_of)(self.pool.clone(), &actor, &flow_actor);
            let input = serde_json::json!({
                "kind": request.query.kind.as_str(),
                "after": request.query.after,
                "limit": request.query.limit,
            });
            let page = routing_attention(&mut ports, &actor, &input, now_ms()).await?;
            let data = serde_json::to_value(&page).map_err(|_| unavailable())?;
            Ok(RoutingHttpResponse { data })
        })
    }
}

pub struct RoutingAttentionTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn RoutingHttpBackend>,
}

struct RoutingState {
    targets: BTreeMap<(String, String), RoutingAttentionTarget>,
}

fn malformed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ROUTING_ATTENTION_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        if rest.is_empty()
            || rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
        {
            return false;
        }
        match rest.rsplit_once(':') {
            None => true,
            Some((host, "3443")) => host.ends_with(".erpx.localhost"),
            Some(_) => false,
        }
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a RoutingState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RoutingAttentionTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn ensure_origin(
    target: &RoutingAttentionTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(origin_forbidden());
    }
    Ok(())
}

/// Decode one `URLSearchParams` component (`+` is space, `%XX` is a byte,
/// a stray `%` stays literal, bytes decode as UTF-8 with replacement).
fn decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |offset: usize| {
                    (bytes[index + offset] as char).to_digit(16).map(|d| d as u8)
                };
                match (hex(1), hex(2)) {
                    (Some(high), Some(low)) => {
                        decoded.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Build the validated query from the raw query string exactly like
/// `Object.fromEntries(new URL(request.url).searchParams)` (missing
/// fields default, last duplicate wins, unknown fields stripped).
pub fn parse_routing_attention_query(query: Option<&str>) -> Result<RoutingQuery, BusinessError> {
    let mut object = serde_json::Map::new();
    if let Some(query) = query {
        for segment in query.split('&') {
            if segment.is_empty() {
                continue;
            }
            let (key, value) = match segment.split_once('=') {
                Some((key, value)) => (key, value),
                None => (segment, ""),
            };
            object.insert(
                decode_component(key),
                Value::String(decode_component(value)),
            );
        }
    }
    RoutingQuery::parse(&Value::Object(object))
}

/// Exact-path router for the one retained GET route. HEAD answers via the
/// GET handler (framework parity); other methods stay unrouted (405).
pub fn routing_attention_router(
    targets: Vec<RoutingAttentionTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/routing-attention",
            get(read_routing_attention),
        )
        .with_state(Arc::new(RoutingState {
            targets: configured,
        })))
}

async fn read_routing_attention(
    State(state): State<Arc<RoutingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let headers = request.headers().clone();
        let raw_query = request.uri().query().map(ToOwned::to_owned);
        let query = parse_routing_attention_query(raw_query.as_deref())?;
        target
            .backend
            .execute(RoutingHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_routing_attention::{RoutingFlow, RoutingFuture};
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[test]
    fn page_sql_pins_owner_literals() {
        assert_eq!(
            page_sql(FlowKind::Expense, false),
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id>$2 AND TRUE ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Leave, false),
            "SELECT * FROM leave_requests WHERE company_id=$1 AND id>$2 AND TRUE ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Payroll, false),
            "SELECT * FROM hr_payroll_runs WHERE company_id=$1 AND id>$2 AND TRUE ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::StaffTask, false),
            "SELECT * FROM staff_tasks WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Request, false),
            "SELECT * FROM employee_requests WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Record, false),
            "SELECT * FROM workspace_records WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::StockCount, false),
            "SELECT * FROM inventory_counts WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Transfer, false),
            "SELECT * FROM inventory_transfers WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Order, false),
            "SELECT * FROM commerce_orders WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Invoice, false),
            "SELECT * FROM finance_invoices WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        assert_eq!(
            page_sql(FlowKind::Journal, false),
            "SELECT * FROM finance_journals WHERE company_id=$1 AND id>$2 ORDER BY id LIMIT 100"
        );
        let scoped = page_sql(FlowKind::Expense, true);
        assert!(scoped.starts_with(
            "SELECT * FROM finance_expenses WHERE company_id=$1 AND id>$2 AND EXISTS(WITH expense_company_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)"
        ));
        assert!(scoped.contains("purchase.package_id='people-expenses' AND purchase.package_version=1"));
        assert!(scoped.contains("parent.package_id='people' AND parent.package_version IN (1)"));
        assert!(scoped.ends_with("ORDER BY id LIMIT 100"));
        // Enforcement selection: non-enforced modes keep the open page.
        assert_eq!(enforcement_from(None, None).unwrap(), PeopleEnforcement::Disabled);
        assert_eq!(
            enforcement_from(Some("shadow"), Some("local")).unwrap(),
            PeopleEnforcement::Shadow
        );
        assert_eq!(
            enforcement_from(Some("enforced"), Some("local")).unwrap(),
            PeopleEnforcement::Enforced
        );
        assert_eq!(
            enforcement_from(Some("bogus"), None).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_CONFIGURATION"
        );
        assert_eq!(
            enforcement_from(Some("enforced"), None).unwrap_err().code,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT"
        );
    }

    #[test]
    fn query_decoding_matches_url_search_params() {
        let query =
            parse_routing_attention_query(Some("kind=invoice&after=a%20b+c&limit=1&limit=2&&flag"))
                .unwrap();
        assert_eq!(query.kind, FlowKind::Invoice);
        assert_eq!(query.after, "a b c");
        assert_eq!(query.limit, 2);
        let query = parse_routing_attention_query(Some("after=%zz%2")).unwrap();
        assert_eq!(query.after, "%zz%2");
        assert_eq!(
            parse_routing_attention_query(None).unwrap(),
            RoutingQuery { kind: FlowKind::Expense, after: String::new(), limit: 25 }
        );
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    }

    impl RoutingHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: RoutingHttpRequest<'a>,
        ) -> RoutingHttpFuture<'a, RoutingHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}",
                    request.query.kind.as_str(),
                    request.query.after,
                    request.query.limit
                ));
                if let Some(error) = self.fail.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(RoutingHttpResponse {
                    data: serde_json::json!({
                        "kind": request.query.kind.as_str(),
                        "items": [{
                            "id": "a", "kind": request.query.kind.as_str(),
                            "title": "Document a", "state": "draft",
                            "blocker": "Choose primary", "action": "Approve",
                            "team": "Company", "recordVersion": 3, "routeVersion": 1
                        }],
                        "nextAfter": null, "checkedAt": 42, "coverage": "named_flow"
                    }),
                })
            })
        }
    }

    fn target(
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    ) -> RoutingAttentionTarget {
        RoutingAttentionTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen, fail }),
        }
    }

    async fn start(
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    ) -> std::net::SocketAddr {
        let router = routing_attention_router(vec![target(seen, fail)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            text.to_lowercase(),
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    }

    fn get(path: &str, headers: &[(&str, &str)]) -> String {
        let mut raw =
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n");
        for (name, value) in headers {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw
    }

    const PATH: &str = "/api/v1/holdings/acme/routing-attention";

    #[tokio::test]
    async fn read_envelope_defaults_and_query_passthrough() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone(), Arc::new(Mutex::new(None))).await;
        let (status, text, body) = http(addr, &get(PATH, &[])).await;
        assert_eq!(status, 200);
        assert!(text.contains("cache-control: private, no-store"));
        assert_eq!(body["data"]["kind"], "expense");
        assert_eq!(body["data"]["coverage"], "named_flow");
        assert_eq!(body["data"]["checkedAt"], 42);
        assert_eq!(body["data"]["nextAfter"], Value::Null);
        assert_eq!(body["data"]["items"][0]["recordVersion"], 3);
        assert!(body.get("error").is_none());
        let (status, _, body) = http(
            addr,
            &get(
                &format!("{PATH}?kind=invoice&after=abc&limit=10&foo=bar"),
                &[("Origin", "https://acme.example.test")],
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["kind"], "invoice");
        assert_eq!(seen.lock().unwrap().as_slice(), ["expense::25", "invoice:abc:10"]);
    }

    #[tokio::test]
    async fn invalid_query_origin_and_target_fail_before_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone(), Arc::new(Mutex::new(None))).await;
        for suffix in ["?limit=0", "?limit=51", "?kind=bogus", "?limit=many"] {
            let (status, _, body) = http(addr, &get(&format!("{PATH}{suffix}"), &[])).await;
            assert_eq!(status, 422, "{suffix}");
            assert_eq!(body["error"]["code"], "ROUTING_QUERY_INVALID", "{suffix}");
        }
        let long = format!("{PATH}?after={}", "x".repeat(181));
        let (status, _, body) = http(addr, &get(&long, &[])).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "ROUTING_QUERY_INVALID");
        let (status, _, body) =
            http(addr, &get(PATH, &[("Origin", "https://evil.example.test")])).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, _, body) =
            http(addr, &get("/api/v1/holdings/other/routing-attention", &[])).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_errors_map_by_failure_kind() {
        let fail = Arc::new(Mutex::new(None));
        let addr = start(Arc::new(Mutex::new(Vec::new())), fail.clone()).await;
        *fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Forbidden,
            "ROUTING_MANAGER_REQUIRED",
            "Use an active Company organization-management assignment to inspect routing.",
        ));
        let (status, _, body) = http(addr, &get(PATH, &[])).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ROUTING_MANAGER_REQUIRED");
        *fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        ));
        let (status, _, body) = http(addr, &get(PATH, &[])).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    }

    #[test]
    fn duplicate_targets_are_configuration_invalid() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let error = routing_attention_router(vec![
            target(seen.clone(), fail.clone()),
            target(seen, fail),
        ])
        .err()
        .unwrap();
        assert_eq!(error.code, "ROUTING_ATTENTION_HTTP_CONFIGURATION_INVALID");
    }

    // --- PgRoutingAttentionBackend with scripted ports ---

    struct Ports {
        seen: Arc<Mutex<Vec<String>>>,
        pool: PgPool,
        check_pool: bool,
    }

    impl RoutingPorts for Ports {
        fn rows<'a>(
            &'a mut self,
            _company_id: &'a str,
            _after: &'a str,
            _query: &'a RoutingQuery,
        ) -> RoutingFuture<'a, Vec<RoutingRow>> {
            Box::pin(async move {
                if self.check_pool {
                    self.pool.acquire().await.map_err(|_| unavailable())?;
                }
                Ok(vec![RoutingRow {
                    id: "doc-1".into(),
                    title: Some("Expense 1".into()),
                    ..Default::default()
                }])
            })
        }
        fn company_authority<'a>(
            &'a mut self,
            _actor: &'a RoutingActor,
        ) -> RoutingFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn flow_access<'a>(
            &'a mut self,
            _actor: &'a RoutingActor,
            _kind: FlowKind,
            _id: &'a str,
        ) -> RoutingFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn resolve_flow<'a>(
            &'a mut self,
            _actor: &'a RoutingActor,
            _kind: FlowKind,
            _id: &'a str,
        ) -> RoutingFuture<'a, RoutingFlow> {
            self.seen.lock().unwrap().push("resolve".into());
            Box::pin(async move {
                Ok(RoutingFlow {
                    state: "draft".into(),
                    blocker: "Choose primary".into(),
                    can_manage: true,
                    action: Some("Approve".into()),
                    team: Some("Company".into()),
                    record_version: 3,
                    route_version: 1,
                })
            })
        }
    }

    fn flow_actor() -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            assignment_id: "assignment".into(),
            role: "owner".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: None,
            display_name: None,
        }
    }

    fn pg_backend(
        seen: Arc<Mutex<Vec<String>>>,
        actor_error: Option<BusinessError>,
        check_pool: bool,
    ) -> PgRoutingAttentionBackend<Ports> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let make_ports: RoutingPortsOf<Ports> = Arc::new(move |pool, actor, flow| {
            seen.lock()
                .unwrap()
                .push(format!("ports:{}:{}", actor.user_id, flow.assignment_id));
            Ports { seen: seen.clone(), pool, check_pool }
        });
        let actor_of: RoutingActorOf = Arc::new(move |_headers| match &actor_error {
            Some(error) => Err(error.clone()),
            None => Ok((RoutingActor::new("owner", "company", None, None), flow_actor())),
        });
        PgRoutingAttentionBackend::new(pool, make_ports, actor_of)
    }

    fn pg_request(headers: &HeaderMap) -> RoutingHttpRequest<'_> {
        RoutingHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            query: RoutingQuery { kind: FlowKind::Expense, after: String::new(), limit: 25 },
        }
    }

    #[tokio::test]
    async fn pg_backend_actor_error_precedes_pool_and_ports() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let denied = BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        );
        let backend = pg_backend(seen.clone(), Some(denied), false);
        let headers = HeaderMap::new();
        let error = backend.execute(pg_request(&headers)).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pg_backend_dead_pool_is_unavailable() {
        let backend = pg_backend(Arc::new(Mutex::new(Vec::new())), None, true);
        let headers = HeaderMap::new();
        let error = backend.execute(pg_request(&headers)).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn pg_backend_scan_returns_the_page() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = pg_backend(seen.clone(), None, false);
        let headers = HeaderMap::new();
        let response = backend.execute(pg_request(&headers)).await.unwrap();
        assert_eq!(response.data["kind"], "expense");
        assert_eq!(response.data["items"][0]["id"], "doc-1");
        let seen = seen.lock().unwrap();
        assert!(seen.iter().any(|entry| entry == "ports:owner:assignment"));
        assert!(seen.iter().any(|entry| entry == "resolve"));
    }

    // --- Owner-prepared actor/ports factories ---

    #[test]
    fn actor_projection_carries_scope_and_passes_errors_through() {
        let mut flow = flow_actor();
        flow.branch_id = Some("branch".into());
        let actor_of = routing_actor_of(move |_headers: &HeaderMap| Ok(flow.clone()));
        let (narrow_actor, full) = actor_of(&HeaderMap::new()).unwrap();
        assert_eq!(narrow_actor.user_id, "owner");
        assert_eq!(narrow_actor.company_id, "company");
        assert_eq!(narrow_actor.branch_id.as_deref(), Some("branch"));
        assert_eq!(narrow_actor.department_id, None);
        assert_eq!(full.assignment_id, "assignment");

        let denied = routing_actor_of(|_headers: &HeaderMap| {
            Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            ))
        });
        assert_eq!(
            denied(&HeaderMap::new()).unwrap_err().code,
            "UNAUTHENTICATED"
        );
    }

    #[test]
    fn kind_row_and_flow_projection_match_the_landed_types() {
        for kind in [
            FlowKind::Expense,
            FlowKind::Leave,
            FlowKind::StaffTask,
            FlowKind::Request,
            FlowKind::StockCount,
            FlowKind::Transfer,
            FlowKind::Order,
            FlowKind::Invoice,
            FlowKind::Journal,
            FlowKind::Payroll,
            FlowKind::Record,
        ] {
            assert_eq!(kind_of(kind).as_str(), kind.as_str());
        }
        let row = row_of(LandedRow {
            id: "doc-1".into(),
            archived: true,
            source_type: Some("expense_claim".into()),
            title: Some("Expense 1".into()),
            ..Default::default()
        });
        assert_eq!(row.id, "doc-1");
        assert!(row.archived);
        assert_eq!(row.source_type.as_deref(), Some("expense_claim"));
        assert_eq!(row.title.as_deref(), Some("Expense 1"));
        let flow = flow_of(LandedFlow {
            state: "draft".into(),
            blocker: "Choose primary".into(),
            can_manage: true,
            action: Some("Approve".into()),
            team: Some("Company".into()),
            record_version: 7,
            route_version: 2,
        });
        assert_eq!(flow.state, "draft");
        assert_eq!(flow.blocker, "Choose primary");
        assert!(flow.can_manage);
        assert_eq!(flow.record_version, 7);
        assert_eq!(flow.route_version, 2);
    }

    struct ScriptedResolver;

    impl RoutingFlowResolverPort for ScriptedResolver {
        fn resolve_attention<'a>(
            &'a self,
            _connection: &'a mut sqlx::PgConnection,
            _actor: &'a FlowResolutionActor,
            _kind: LandedKind,
            _id: &'a str,
            _now: erpx_platform_shared_server::public::TimestampMillis,
        ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<
            'a,
            LandedFlow,
            BusinessError,
        > {
            Box::pin(async {
                Ok(LandedFlow {
                    state: "draft".into(),
                    blocker: "Choose primary".into(),
                    can_manage: true,
                    action: Some("Approve".into()),
                    team: Some("Company".into()),
                    record_version: 7,
                    route_version: 2,
                })
            })
        }
    }

    struct ScriptedAccess;

    impl RoutingFlowAccessPort for ScriptedAccess {
        fn require_flow_access<'a>(
            &'a self,
            _connection: &'a mut sqlx::PgConnection,
            _actor: &'a FlowResolutionActor,
            _kind: LandedKind,
            _id: &'a str,
            _now: erpx_platform_shared_server::public::TimestampMillis,
        ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'a, (), BusinessError>
        {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn pg_ports_dead_pool_is_unavailable_before_scripted_ports() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let mut ports = PgPorts::new(pool, flow_actor(), ScriptedResolver, ScriptedAccess);
        let actor = RoutingActor::new("owner", "company", None, None);
        let error = ports.company_authority(&actor).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");
        let query = RoutingQuery { kind: FlowKind::Expense, after: String::new(), limit: 25 };
        let error = ports.rows("company", "", &query).await.unwrap_err();
        assert_eq!(error.code, "ROUTING_ATTENTION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn ports_of_makers_receive_the_flow_actor() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let resolver_seen = seen.clone();
        let access_seen = seen.clone();
        let make = ports_of(
            move |flow: &FlowResolutionActor| {
                resolver_seen
                    .lock()
                    .unwrap()
                    .push(format!("resolver:{}", flow.assignment_id));
                ScriptedResolver
            },
            move |flow: &FlowResolutionActor| {
                access_seen
                    .lock()
                    .unwrap()
                    .push(format!("access:{}", flow.assignment_id));
                ScriptedAccess
            },
        );
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let actor = RoutingActor::new("owner", "company", None, None);
        let _ports = make(pool, &actor, &flow_actor());
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["resolver:assignment", "access:assignment"]
        );
    }
}
