// Paste-ready slice r67h06 against HEAD dde6b1de59. Actor port + fact types
// live here (r61b06 trait shape); PgFrontActor impl is 02-front_actor.rs.txt.
// Backend groups wired in front_backend.rs (r68i04); unbound legs fail
// closed with FRONT_BACKEND_UNBOUND. No gateway pins in this slice:
// no gateway pins, no proxy/TS deletion, no register flip.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Router,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_work_projection_server::public::{
    destination_links::canonical_envelope,
    front_app::{
        FrontAppKind, FrontWorkspaceScope, front_location_scope, front_operation_allowed,
        legacy_session_cookie,
    },
};
use serde_json::Value;

pub type FrontFuture<'a, T> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>,
>;

/// Matched-template destination handed to the authorizer (calendar pattern:
/// template string, never a browser header).
pub const FRONT_DESTINATION: &str = "/api/v1/front/{holdingSlug}/{companySlug}/{app}/{...path}";

const ATTACHMENT_SET: [&str; 3] = ["attachment-sets", "attachment-links", "uploads"];
const STRIPPED: [&str; 8] = [
    "x-erpx-workspace-kind",
    "x-erpx-branch-slug",
    "x-erpx-department-slug",
    "x-erpx-destination",
    "x-erpx-api",
    "x-erpx-method",
    "x-erpx-front-company",
    "x-erpx-front-app",
];

// ---------------------------------------------------------------------------
// Error factories (TS literals: route.ts / proxy.ts at dde6b1de59).
// ---------------------------------------------------------------------------

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn invalid_location() -> BusinessError {
    // proxy.ts:301 plain-body 404; Rust lanes surface the JSON error form.
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Invalid storefront location.")
}
fn origin_forbidden() -> BusinessError {
    // route.ts:42
    BusinessError::new(FailureKind::Forbidden, "ORIGIN_FORBIDDEN", "Use the application origin.")
}
fn front_not_found() -> BusinessError {
    // route.ts:56,59,76,123,137,199,213
    BusinessError::new(FailureKind::NotFound, "FRONT_NOT_FOUND", "This Front app is unavailable.")
}
fn front_location_not_found() -> BusinessError {
    // route.ts:65
    BusinessError::new(FailureKind::NotFound, "FRONT_LOCATION_NOT_FOUND", "This Front location is unavailable.")
}
fn front_access_denied() -> BusinessError {
    // route.ts:72 remap of WORKSPACE_UNAVAILABLE
    BusinessError::new(FailureKind::Forbidden, "FRONT_ACCESS_DENIED", "No active assignment can open this Front workspace.")
}
fn front_route_forbidden() -> BusinessError {
    // route.ts:145,150
    BusinessError::new(FailureKind::Forbidden, "FRONT_ROUTE_FORBIDDEN", "This work belongs in ERPX administration.")
}
fn front_command_forbidden() -> BusinessError {
    // route.ts:223 (money msg differs), 249,252,285,290 (generic msg here)
    BusinessError::new(FailureKind::Forbidden, "FRONT_COMMAND_FORBIDDEN", "Configuration and approvals are handled in ERPX.")
}
fn validation_failed() -> BusinessError {
    // route.ts:298 zod catch (first-issue message; static text here)
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}
fn assignment_unavailable() -> BusinessError {
    // route.ts:203
    BusinessError::new(FailureKind::Forbidden, "ASSIGNMENT_UNAVAILABLE", "Choose an active Front role for this location.")
}
fn ingress_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FRONT_INGRESS_CONFIGURATION_INVALID",
        "Use exact distinct registered Front Host targets.",
    )
}
fn not_wired() -> BusinessError {
    // STUB-ONLY code: direct-PDA reachability signal while unpinned.
    // Must never be pinned; deleted group-by-group as backends land.
    BusinessError::new(
        FailureKind::Unavailable,
        "FRONT_INGRESS_NOT_WIRED",
        "This Front operation is not available yet.",
    )
}

// Lane-standard respond mapper (account_entry_http.rs:50-75 pattern).
fn status(kind: FailureKind, code: &str) -> StatusCode {
    match code {
        "INPUT_TOO_LARGE" | "REQUEST_BODY_TOO_LARGE" => return StatusCode::PAYLOAD_TOO_LARGE,
        "INTERNAL_ERROR" => return StatusCode::INTERNAL_SERVER_ERROR,
        _ => {}
    }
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
        status(error.kind, error.code),
        axum::Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}
fn json_reply(data: Value) -> Response {
    let mut response = (
        StatusCode::OK,
        axum::Json(canonical_envelope(data)),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn json_reply_status(data: Value, status: u16) -> Response {
    let mut response = json_reply(data);
    if let Ok(code) = StatusCode::from_u16(status) {
        *response.status_mut() = code;
    }
    response
}

// ---------------------------------------------------------------------------
// Targets + router. One catch-all pair + in-handler dispatch (handler
// precedence owns the 403 codes; enumerating axum routes would replace
// them with axum 404/405s and invert actor-first ordering).
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct FrontIngressTarget {
    pub host: String,
    pub origin: String, // exactly format!("https://{host}") — [226] pattern
    pub app: FrontAppKind,
}

pub struct FrontIngressState {
    targets: BTreeMap<String, FrontIngressTarget>,
    actor: Arc<dyn FrontActorPort>,
    backend: Arc<dyn FrontIngressBackend>,
}

pub fn front_ingress_router(
    targets: Vec<FrontIngressTarget>,
    actor: Arc<dyn FrontActorPort>,
    backend: Arc<dyn FrontIngressBackend>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.origin != format!("https://{}", target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(ingress_configuration_invalid());
        }
    }
    if map.is_empty() {
        return Err(ingress_configuration_invalid());
    }
    let state = Arc::new(FrontIngressState { targets: map, actor, backend });
    Ok(Router::new()
        .route(
            "/api/v1/front/{holding_slug}/{company_slug}/{app}",
            get(dispatch).post(dispatch).put(dispatch),
        )
        .route(
            "/api/v1/front/{holding_slug}/{company_slug}/{app}/{*rest}",
            get(dispatch).post(dispatch).put(dispatch),
        )
        .with_state(state))
}

// ---------------------------------------------------------------------------
// Owned fact types crossing the actor boundary (r61b06 §2/§3, re-verified
// at dde6b1de59). Everything owned; no sealed context escapes its unit.
// ---------------------------------------------------------------------------

/// TS `FrontCompanyBrand` actor slice. Display/short/accent/logo fields
/// (application/front-app.ts:82-92) are not needed by ingress groups.
#[derive(Clone, Debug)]
pub struct FrontBrand {
    pub holding_slug: String,
    pub company_id: String,
    pub company_slug: String,
}

#[derive(Clone, Debug)]
pub struct FrontRoleOptionFact {
    pub id: String,
    pub role: String,
    pub version: i64,
}

/// Stored selection row. Switcher `front_facts` defaults nulls to ""/0
/// (account_switcher_postgres.rs:769-774); actor maps ""->None, 0->None.
#[derive(Clone, Debug)]
pub struct FrontSelection {
    pub assignment_id: Option<String>,
    pub assignment_version: Option<i64>,
    pub revision: i64,
    pub expires_at: i64,
}

/// TS `frontRoleState` return + `ensureFrontRole` return, ingress slice.
#[derive(Clone, Debug)]
pub struct FrontRoleState {
    pub access_user_id: String,
    pub access_session_id: String,
    pub access_expires_at: i64,
    pub access_company_id: String,
    pub options: Vec<FrontRoleOptionFact>,
    pub selection: Option<FrontSelection>,
    pub selected_assignment_id: Option<String>,
    pub now: i64,
}

/// Owned extraction of TS `WorkContext` over public getters only
/// (domain/effective_authority.rs:188-248, domain/work_context.rs:132-148).
#[derive(Clone, Debug)]
pub struct FrontWorkContext {
    pub holding_id: String,
    pub holding_slug: String,
    pub company_id: String,
    pub user_id: String,
    pub session_id: String,
    pub assignment_id: String,
    pub assignment_role: String,
    pub assignment_version: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub expires_at: i64,
    pub modules: Vec<String>,
    /// r68i04: TS WorkContext facts the wired backends gate on (tax beta +
    /// permission checks, room-charge decisions). Populated from
    /// AuthorizedWorkContext::beta() + command_iam_metadata() (draft 02 H8).
    pub beta: bool,
    pub permissions: Vec<String>,
    pub person_user_ids: Vec<String>,
}

pub struct FrontActorContext {
    pub brand: FrontBrand,
    pub app: FrontAppKind,
    pub headers: HeaderMap,
    pub scope: FrontWorkspaceScope,
    pub role_state: FrontRoleState,
    pub work: FrontWorkContext,
}

/// Exact trait shape for ingress consumption (r61b06 §3). `location` is raw
/// (preserves the two distinct TS 404 codes); headers are always the
/// ingress-sanitized map; the raw front-company mismatch is a pre-captured
/// bool on FrontRequest, never a raw header seen by the port.
pub trait FrontActorPort: Send + Sync {
    fn brand<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
    ) -> FrontFuture<'a, Option<FrontBrand>>;
    fn role_state<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        app: FrontAppKind,
        location: &'a str,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontRoleState>;
    fn ensure_role<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        app: FrontAppKind,
        location: &'a str,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontRoleState>;
    fn require_context<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        scope: &'a FrontWorkspaceScope,
        destination: &'a str,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontWorkContext>;
    fn select_role<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        app: FrontAppKind,
        location: &'a str,
        state: &'a FrontRoleState,
        assignment_id: &'a str,
        assignment_version: i64,
        revision: i64,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontSelection>;
}

/// Fail-closed actor for ingress-only mounts. The PDA slice in 05 passes
/// PgFrontActor; this type stays so the router is testable without a DB.
pub struct UnavailableFrontActor;
impl FrontActorPort for UnavailableFrontActor {
    fn brand<'a>(&'a self, _h: &'a str, _c: &'a str) -> FrontFuture<'a, Option<FrontBrand>> {
        Box::pin(async move { Err(not_wired()) })
    }
    fn role_state<'a>(&'a self, _h: &'a str, _c: &'a str, _a: FrontAppKind, _l: &'a str, _hd: &'a HeaderMap) -> FrontFuture<'a, FrontRoleState> {
        Box::pin(async move { Err(not_wired()) })
    }
    fn ensure_role<'a>(&'a self, _h: &'a str, _c: &'a str, _a: FrontAppKind, _l: &'a str, _hd: &'a HeaderMap) -> FrontFuture<'a, FrontRoleState> {
        Box::pin(async move { Err(not_wired()) })
    }
    fn require_context<'a>(&'a self, _h: &'a str, _c: &'a str, _s: &'a FrontWorkspaceScope, _d: &'a str, _hd: &'a HeaderMap) -> FrontFuture<'a, FrontWorkContext> {
        Box::pin(async move { Err(not_wired()) })
    }
    fn select_role<'a>(&'a self, _h: &'a str, _c: &'a str, _a: FrontAppKind, _l: &'a str, _s: &'a FrontRoleState, _id: &'a str, _v: i64, _r: i64, _hd: &'a HeaderMap) -> FrontFuture<'a, FrontSelection> {
        Box::pin(async move { Err(not_wired()) })
    }
}

// ---------------------------------------------------------------------------
// Backend port — one method per handler group. Stub phase: all 503.
// JSON methods return `data` only; ingress envelopes via canonical_envelope
// (domain/destination_links.rs:2467). Idempotency is PER-GROUP inside the
// wired backend (headers passed through); never a blanket ingress gate.
// ---------------------------------------------------------------------------

pub enum FrontAttachmentReply {
    Json(Value, u16),
    Content(Response),
}

pub trait FrontIngressBackend: Send + Sync {
    fn room_charge_reversals<'a>(&'a self, a: &'a FrontActorContext, property: Option<&'a str>) -> FrontFuture<'a, Value>;
    fn money<'a>(&'a self, a: &'a FrontActorContext) -> FrontFuture<'a, Value>;
    fn save_money_preference<'a>(&'a self, a: &'a FrontActorContext, body: &'a [u8], headers: &'a HeaderMap) -> FrontFuture<'a, Value>;
    fn tax_documents<'a>(&'a self, a: &'a FrontActorContext, invoice_id: &'a str) -> FrontFuture<'a, Value>;
    fn home_read<'a>(&'a self, a: &'a FrontActorContext, rest: &'a [String], query: &'a str) -> FrontFuture<'a, Value>;
    fn home_write<'a>(&'a self, req: &'a FrontRequest, a: &'a FrontActorContext, body: &'a [u8]) -> FrontFuture<'a, Value>;
    fn quick_access<'a>(&'a self, req: &'a FrontRequest, a: &'a FrontActorContext, body: &'a [u8]) -> FrontFuture<'a, Value>;
    fn legacy_quick_access<'a>(&'a self, req: &'a FrontRequest, brand: &'a FrontBrand, body: &'a [u8]) -> FrontFuture<'a, Value>;
    fn pos_image<'a>(&'a self, a: &'a FrontActorContext, image_id: &'a str) -> FrontFuture<'a, Response>;
    fn pms_workspace<'a>(&'a self, a: &'a FrontActorContext, query: &'a str) -> FrontFuture<'a, Value>;
    fn pms_command<'a>(&'a self, a: &'a FrontActorContext, body: &'a [u8], headers: &'a HeaderMap) -> FrontFuture<'a, Value>;
    fn pos_command<'a>(&'a self, a: &'a FrontActorContext, operation: &'a str, body: &'a [u8], headers: &'a HeaderMap) -> FrontFuture<'a, Value>;
    fn pms_room_charge_reversal<'a>(&'a self, a: &'a FrontActorContext, operation: &'a str, body: &'a [u8], headers: &'a HeaderMap) -> FrontFuture<'a, Value>;
    fn booking_changes<'a>(&'a self, a: &'a FrontActorContext, body: &'a [u8], headers: &'a HeaderMap) -> FrontFuture<'a, Value>;
    fn attachments<'a>(&'a self, req: &'a FrontRequest, a: &'a FrontActorContext, body: &'a [u8]) -> FrontFuture<'a, FrontAttachmentReply>;
}

// StubFrontIngressBackend removed by r68i04: concrete backend lives in
// front_backend.rs (PgFrontIngressBackend). UnavailableFrontActor above
// stays for ingress-only mounts and tests (FRONT_INGRESS_NOT_WIRED).

// ---------------------------------------------------------------------------
// Sanitized request. PDA boundary does not strip x-erpx-*; ingress performs
// the proxy.ts:305-314 strip+set and hands ports only the sanitized map.
// ---------------------------------------------------------------------------

pub struct FrontRequest {
    pub holding_slug: String,
    pub company_slug: String,
    pub app: FrontAppKind,
    pub rest: Vec<String>,
    pub method: String,
    pub raw_front_company_mismatch: bool,
    pub headers: HeaderMap,
    pub query_location: Option<String>,
    pub query: String,
}

fn proxy_scope(holding_slug: &str, location_parts: &[String]) -> FrontWorkspaceScope {
    match location_parts {
        [] => FrontWorkspaceScope::Holding { holding_slug: holding_slug.to_owned() },
        [kind, slug] if kind == "branches" => FrontWorkspaceScope::Branch {
            holding_slug: holding_slug.to_owned(),
            branch_slug: slug.clone(),
        },
        [kind, slug] if kind == "departments" => FrontWorkspaceScope::Department {
            holding_slug: holding_slug.to_owned(),
            branch_slug: None,
            department_slug: slug.clone(),
        },
        [b_kind, b_slug, d_kind, d_slug]
            if b_kind == "branches" && d_kind == "departments" =>
        {
            FrontWorkspaceScope::Department {
                holding_slug: holding_slug.to_owned(),
                branch_slug: Some(b_slug.clone()),
                department_slug: d_slug.clone(),
            }
        }
        _ => FrontWorkspaceScope::Holding { holding_slug: holding_slug.to_owned() },
    }
}

fn sanitize_headers(inbound: &HeaderMap, req: &FrontRequest, scope: &FrontWorkspaceScope) -> HeaderMap {
    let mut out = inbound.clone();
    for key in STRIPPED {
        out.remove(key);
    }
    let set = |out: &mut HeaderMap, k: &'static str, v: String| {
        if let Ok(v) = HeaderValue::from_str(&v) {
            out.insert(k, v);
        }
    };
    set(&mut out, "x-erpx-front-company", req.company_slug.clone());
    set(&mut out, "x-erpx-front-app", req.app.as_str().to_owned());
    let mut dest = vec![req.app.as_str().to_owned()];
    dest.extend(req.rest.iter().cloned());
    set(&mut out, "x-erpx-destination", dest.join("/"));
    set(&mut out, "x-erpx-api", "true".to_owned());
    set(&mut out, "x-erpx-method", req.method.clone());
    match scope {
        FrontWorkspaceScope::Holding { .. } => {
            set(&mut out, "x-erpx-workspace-kind", "holding".to_owned());
        }
        FrontWorkspaceScope::Branch { branch_slug, .. } => {
            set(&mut out, "x-erpx-workspace-kind", "branch".to_owned());
            set(&mut out, "x-erpx-branch-slug", branch_slug.clone());
        }
        FrontWorkspaceScope::Department { branch_slug, department_slug, .. } => {
            set(&mut out, "x-erpx-workspace-kind", "department".to_owned());
            if let Some(b) = branch_slug {
                set(&mut out, "x-erpx-branch-slug", b.clone());
            }
            set(&mut out, "x-erpx-department-slug", department_slug.clone());
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if percent_decode(k) == name {
                return Some(percent_decode(v));
            }
        } else if percent_decode(pair) == name {
            return Some(String::new());
        }
    }
    None
}

fn first_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn unique_host(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers.get_all(header::HOST).iter();
    let first = values.next().ok_or_else(not_found)?;
    if values.next().is_some() {
        return Err(not_found());
    }
    first.to_str().map(str::to_owned).map_err(|_| not_found())
}

// ---------------------------------------------------------------------------
// Actor flavour wrappers (route.ts:48-78 + inline variants; r61b06 §4).
// ---------------------------------------------------------------------------

fn resolve_full_location(req: &FrontRequest) -> String {
    if let Some(h) = first_header(&req.headers, "x-erpx-front-location") {
        let trimmed = h.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let is_attachment_content = req.app == FrontAppKind::Pms
        && req.rest.len() >= 3
        && req.rest[req.rest.len() - 2] == "attachment-links"
        && req.rest[req.rest.len() - 1] == "content";
    if is_attachment_content {
        if let Some(q) = &req.query_location {
            if !q.is_empty() {
                return q.clone();
            }
        }
    }
    "holding".to_owned()
}

async fn front_actor_full(
    actor: &dyn FrontActorPort,
    req: &FrontRequest,
) -> Result<FrontActorContext, BusinessError> {
    let brand = actor.brand(&req.holding_slug, &req.company_slug).await?
        .ok_or_else(front_not_found)?;
    if req.raw_front_company_mismatch {
        return Err(front_not_found());
    }
    let location = resolve_full_location(req);
    let scope = front_location_scope(&req.holding_slug, &location)
        .ok_or_else(front_location_not_found)?;
    let ensure = actor.ensure_role(
        &req.holding_slug, &brand.company_id, req.app, &location, &req.headers,
    ).await;
    let role_state = match ensure {
        Ok(s) => s,
        Err(e) if e.code == "WORKSPACE_UNAVAILABLE" => return Err(front_access_denied()),
        Err(e) => return Err(e),
    };
    let work = actor.require_context(
        &req.holding_slug, &brand.company_id, &scope, FRONT_DESTINATION, &req.headers,
    ).await;
    let work = match work {
        Ok(w) => w,
        Err(e) if e.code == "WORKSPACE_UNAVAILABLE" => return Err(front_access_denied()),
        Err(e) => return Err(e),
    };
    if work.company_id != brand.company_id {
        return Err(front_not_found());
    }
    Ok(FrontActorContext { brand, app: req.app, headers: req.headers.clone(), scope, role_state, work })
}

async fn front_actor_brand_ensure(
    actor: &dyn FrontActorPort,
    req: &FrontRequest,
) -> Result<(FrontBrand, FrontRoleState), BusinessError> {
    let brand = actor.brand(&req.holding_slug, &req.company_slug).await?
        .ok_or_else(front_not_found)?;
    let location = first_header(&req.headers, "x-erpx-front-location")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("holding");
    let state = actor.ensure_role(
        &req.holding_slug, &brand.company_id, req.app, location, &req.headers,
    ).await?;
    Ok((brand, state))
}

async fn front_actor_brand_role_state(
    actor: &dyn FrontActorPort,
    req: &FrontRequest,
    body_location: &str,
) -> Result<(FrontBrand, FrontRoleState), BusinessError> {
    let brand = actor.brand(&req.holding_slug, &req.company_slug).await?
        .ok_or_else(front_not_found)?;
    let state = actor.role_state(
        &req.holding_slug, &brand.company_id, req.app, body_location, &req.headers,
    ).await?;
    Ok((brand, state))
}

async fn front_roles_select(
    actor: &dyn FrontActorPort,
    req: &FrontRequest,
    body_location: &str,
    state: &FrontRoleState,
    assignment_id: &str,
    revision: i64,
) -> Result<(String, i64), BusinessError> {
    let option = state.options.iter().find(|o| o.id == assignment_id)
        .ok_or_else(assignment_unavailable)?;
    let selected = actor.select_role(
        &req.holding_slug, &state.access_company_id, req.app, body_location,
        state, &option.id.clone(), option.version, revision, &req.headers,
    ).await?;
    Ok((option.id.clone(), selected.revision))
}

async fn front_actor_brand_only(
    actor: &dyn FrontActorPort,
    req: &FrontRequest,
) -> Result<FrontBrand, BusinessError> {
    actor.brand(&req.holding_slug, &req.company_slug).await?
        .ok_or_else(front_not_found)
}

fn parse_roles_post(body: &[u8]) -> Result<(String, String, i64), BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| validation_failed())?;
    let obj = value.as_object().ok_or_else(validation_failed)?;
    let location = obj.get("location").and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.chars().count() <= 256)
        .ok_or_else(validation_failed)?;
    let assignment_id = obj.get("assignmentId").and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.chars().count() <= 128)
        .ok_or_else(validation_failed)?;
    let revision = obj.get("revision")
        .and_then(|v| v.as_i64().filter(|_| v.is_i64() || v.is_u64()))
        .filter(|v| *v >= 0)
        .ok_or_else(validation_failed)?;
    Ok((location.to_owned(), assignment_id.to_owned(), revision))
}

fn valid_uuid(raw: &str) -> bool {
    // zod z.string().uuid() shape: 8-4-4-4-12 hex groups.
    let parts: Vec<&str> = raw.split('-').collect();
    matches!(parts.as_slice(), [a, b, c, d, e]
        if a.len() == 8 && b.len() == 4 && c.len() == 4 && d.len() == 4 && e.len() == 12
        && parts.iter().all(|p| p.chars().all(|ch| ch.is_ascii_hexdigit())))
}

// ---------------------------------------------------------------------------
// Dispatch pipeline — ORDER IS THE PARITY (proxy order: host/app 404,
// location-shape 404, origin 403, PUT gate 404, then handler groups).
// Segments are parsed from the URI inside the handler (bare route has 3
// params, rest route 4; one manual parse serves both, unit-testable).
// ---------------------------------------------------------------------------

async fn dispatch(
    State(state): State<Arc<FrontIngressState>>,
    request: Request,
) -> Response {
    let run = dispatch_inner(&state, request).await;
    match run {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn dispatch_inner(
    state: &FrontIngressState,
    request: Request,
) -> Result<Response, BusinessError> {
    let method = request.method().clone();
    let uri = request.uri().clone();
    let inbound_headers = request.headers().clone();
    let path = uri.path();
    let seg: Vec<String> = path
        .strip_prefix("/api/v1/front/")
        .unwrap_or_default()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_decode)
        .collect();
    if seg.len() < 3 {
        return Err(not_found());
    }
    let holding_slug = seg[0].clone();
    let company_slug = seg[1].clone();
    let app_raw = seg[2].clone();
    let rest: Vec<String> = seg[3..].to_vec();
    // Step 1-2: host target + app gate (proxy.ts:215-217,259).
    let host = unique_host(&inbound_headers)?;
    let target = state.targets.get(&host).cloned().ok_or_else(not_found)?;
    let app = FrontAppKind::parse(&app_raw).ok_or_else(not_found)?;
    if app != target.app {
        return Err(not_found());
    }
    // Step 3: proxy location-shape pre-check (proxy.ts:293-301, no trim).
    let raw_location = first_header(&inbound_headers, "x-erpx-front-location").unwrap_or("");
    let location_parts: Vec<String> = if raw_location.is_empty() || raw_location == "holding" {
        Vec::new()
    } else {
        raw_location.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect()
    };
    let shape_ok = location_parts.is_empty()
        || (location_parts.len() == 2
            && (location_parts[0] == "branches" || location_parts[0] == "departments"))
        || (location_parts.len() == 4
            && location_parts[0] == "branches"
            && location_parts[2] == "departments");
    if !shape_ok {
        return Err(invalid_location());
    }
    // Step 4: POST/PUT exact Origin (route.ts:39-42 vs configured origin).
    if method == axum::http::Method::POST || method == axum::http::Method::PUT {
        if first_header(&inbound_headers, "origin") != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
    }
    // Step 5: PUT gate (route.ts:91).
    if method == axum::http::Method::PUT
        && (app != FrontAppKind::Pms || rest.first().map(String::as_str) != Some("uploads"))
    {
        return Err(BusinessError::new(
            FailureKind::NotFound, "NOT_FOUND", "Hotel upload not found.",
        ));
    }
    // Raw mismatch captured before sanitizing (route.ts:57-59 reachable
    // only on direct PDA calls; proxy rewrites the header for gateway use).
    let raw_mismatch = first_header(&inbound_headers, "x-erpx-front-company")
        .is_some_and(|v| v != company_slug);
    let query = uri.query().unwrap_or_default().to_owned();
    let mut req = FrontRequest {
        holding_slug: holding_slug.clone(),
        company_slug: company_slug.clone(),
        app,
        rest: rest.clone(),
        method: method.as_str().to_owned(),
        raw_front_company_mismatch: raw_mismatch,
        headers: inbound_headers.clone(),
        query_location: query_param(&query, "frontLocation"),
        query: query.clone(),
    };
    let p_scope = proxy_scope(&holding_slug, &location_parts);
    req.headers = sanitize_headers(&inbound_headers, &req, &p_scope);
    let body: Vec<u8> = if method == axum::http::Method::POST || method == axum::http::Method::PUT {
        to_bytes(request.into_body(), 16 * 1024 * 1024).await
            .map_err(|_| validation_failed())?.to_vec()
    } else {
        Vec::new()
    };
    let actor: &dyn FrontActorPort = state.actor.as_ref();
    let backend: &dyn FrontIngressBackend = state.backend.as_ref();
    if method == axum::http::Method::GET {
        return dispatch_get(actor, backend, &req, &body).await;
    }
    if method == axum::http::Method::PUT {
        let ctx = front_actor_full(actor, &req).await?;
        return match backend.attachments(&req, &ctx, &body).await? {
            FrontAttachmentReply::Json(data, status) => Ok(json_reply_status(data, status)),
            FrontAttachmentReply::Content(resp) => Ok(resp),
        };
    }
    dispatch_post(actor, backend, &req, &body).await
}

fn is_attachment(req: &FrontRequest) -> bool {
    req.app == FrontAppKind::Pms
        && req.rest.first().is_some_and(|s| ATTACHMENT_SET.contains(&s.as_str()))
}

async fn dispatch_get(
    actor: &dyn FrontActorPort,
    backend: &dyn FrontIngressBackend,
    req: &FrontRequest,
    _body: &[u8],
) -> Result<Response, BusinessError> {
    let rest = req.rest.as_slice();
    let single = |name: &str| rest.len() == 1 && rest[0] == name;
    if rest.join("/") == "room-charge-reversals" {
        let ctx = front_actor_full(actor, req).await?;
        let property = query_param(&req.query, "property");
        return Ok(json_reply(backend.room_charge_reversals(&ctx, property.as_deref()).await?));
    }
    if single("money") {
        let ctx = front_actor_full(actor, req).await?;
        return Ok(json_reply(backend.money(&ctx).await?));
    }
    if is_attachment(req) {
        let ctx = front_actor_full(actor, req).await?;
        return match backend.attachments(req, &ctx, &[]).await? {
            FrontAttachmentReply::Json(data, status) => Ok(json_reply_status(data, status)),
            FrontAttachmentReply::Content(resp) => Ok(resp),
        };
    }
    if single("tax-documents") {
        let ctx = front_actor_full(actor, req).await?;
        let invoice = query_param(&req.query, "invoiceId")
            .filter(|v| valid_uuid(v))
            .ok_or_else(validation_failed)?;
        return Ok(json_reply(backend.tax_documents(&ctx, &invoice).await?));
    }
    if req.app == FrontAppKind::Pms && rest.first().map(String::as_str) == Some("home") {
        let ctx = front_actor_full(actor, req).await?;
        return Ok(json_reply(backend.home_read(&ctx, rest, &req.query).await?));
    }
    if single("roles") {
        let (brand, state) = front_actor_brand_ensure(actor, req).await?;
        return Ok(json_reply(serde_json::json!({
            "valid": state.selected_assignment_id.is_some(),
            "userId": state.access_user_id,
            "revision": state.selection.as_ref().map_or(0, |s| s.revision),
            "assignmentVersion": state.selection.as_ref().and_then(|s| s.assignment_version),
            "assignmentId": state.selection.as_ref().and_then(|s| s.assignment_id.clone()),
            "companyId": brand.company_id,
        })));
    }
    if single("quick-access") {
        let brand = front_actor_brand_only(actor, req).await?;
        let legacy = legacy_session_cookie(
            first_header(&req.headers, "cookie"),
        );
        if legacy {
            return Ok(json_reply(backend.legacy_quick_access(req, &brand, &[]).await?));
        }
        let ctx = front_actor_full(actor, req).await?;
        return Ok(json_reply(backend.quick_access(req, &ctx, &[]).await?));
    }
    if req.app == FrontAppKind::Pos && rest.len() == 2 && rest[0] == "images" {
        let ctx = front_actor_full(actor, req).await?;
        return Ok(backend.pos_image(&ctx, &rest[1]).await?);
    }
    if !rest.is_empty() {
        return Err(front_route_forbidden());
    }
    let ctx = front_actor_full(actor, req).await?;
    if req.app == FrontAppKind::Pos {
        return Err(front_route_forbidden());
    }
    Ok(json_reply(backend.pms_workspace(&ctx, &req.query).await?))
}

async fn dispatch_post(
    actor: &dyn FrontActorPort,
    backend: &dyn FrontIngressBackend,
    req: &FrontRequest,
    body: &[u8],
) -> Result<Response, BusinessError> {
    let rest = req.rest.as_slice();
    let single = |name: &str| rest.len() == 1 && rest[0] == name;
    if is_attachment(req) {
        let ctx = front_actor_full(actor, req).await?;
        return match backend.attachments(req, &ctx, body).await? {
            FrontAttachmentReply::Json(data, status) => Ok(json_reply_status(data, status)),
            FrontAttachmentReply::Content(resp) => Ok(resp),
        };
    }
    if req.app == FrontAppKind::Pms && rest.first().map(String::as_str) == Some("home") {
        let ctx = front_actor_full(actor, req).await?;
        return Ok(json_reply(backend.home_write(req, &ctx, body).await?));
    }
    if single("roles") {
        // TS order: brand (route.ts:198-199) -> zod body (:200) ->
        // role_state (:201). Wrapper would brand+role_state together,
        // so brand runs first here and body validation follows.
        let brand = front_actor_brand_only(actor, req).await?;
        let (location, assignment_id, revision) = parse_roles_post(body)?;
        let state = actor.role_state(
            &req.holding_slug, &brand.company_id, req.app, &location, &req.headers,
        ).await?;
        let (id, new_revision) = front_roles_select(
            actor, req, &location, &state, &assignment_id, revision,
        ).await?;
        return Ok(json_reply(serde_json::json!({
            "assignmentId": id,
            "revision": new_revision,
        })));
    }
    if single("quick-access")
        && legacy_session_cookie(first_header(&req.headers, "cookie"))
    {
        let brand = front_actor_brand_only(actor, req).await?;
        return Ok(json_reply(backend.legacy_quick_access(req, &brand, body).await?));
    }
    let ctx = front_actor_full(actor, req).await?;
    if rest.first().map(String::as_str) == Some("money") {
        if !(rest.len() == 2 && rest[1] == "preference") {
            return Err(front_command_forbidden());
        }
        return Ok(json_reply(
            backend.save_money_preference(&ctx, body, &req.headers).await?,
        ));
    }
    if single("quick-access") {
        return Ok(json_reply(backend.quick_access(req, &ctx, body).await?));
    }
    if req.app == FrontAppKind::Pms && rest.len() == 2
        && rest[0] == "room_charge_reversal"
        && (rest[1] == "approve_pms" || rest[1] == "reject_pms")
    {
        let op = rest.join(".");
        return Ok(json_reply(
            backend.pms_room_charge_reversal(&ctx, &op, body, &req.headers).await?,
        ));
    }
    if req.app == FrontAppKind::Pos {
        if rest.len() != 2 {
            return Err(front_command_forbidden());
        }
        let op = rest.join(".");
        if !front_operation_allowed(req.app, &op) {
            return Err(front_command_forbidden());
        }
        return Ok(json_reply(
            backend.pos_command(&ctx, &op, body, &req.headers).await?,
        ));
    }
    if single("booking-changes") {
        return Ok(json_reply(
            backend.booking_changes(&ctx, body, &req.headers).await?,
        ));
    }
    if !rest.is_empty() {
        return Err(front_command_forbidden());
    }
    Ok(json_reply(backend.pms_command(&ctx, body, &req.headers).await?))
}

// Retained for POST-roles callers that already validated the body.
#[allow(dead_code)]
async fn _front_actor_brand_role_state_unused(
    actor: &dyn FrontActorPort,
    req: &FrontRequest,
    body_location: &str,
) -> Result<(FrontBrand, FrontRoleState), BusinessError> {
    front_actor_brand_role_state(actor, req, body_location).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use tower::ServiceExt;

    fn router() -> Router {
        front_ingress_router(
            vec![
                FrontIngressTarget {
                    host: "pms.example".into(),
                    origin: "https://pms.example".into(),
                    app: FrontAppKind::Pms,
                },
                FrontIngressTarget {
                    host: "pos.example".into(),
                    origin: "https://pos.example".into(),
                    app: FrontAppKind::Pos,
                },
            ],
            Arc::new(UnavailableFrontActor),
            Arc::new(crate::front_backend::PgFrontIngressBackend::fail_closed()),
        )
        .expect("targets")
    }

    fn req(method: &str, uri: &str, host: &str) -> HttpRequest<Body> {
        let mut b = HttpRequest::builder().method(method).uri(uri).header("host", host);
        if method == "POST" || method == "PUT" {
            b = b.header("origin", format!("https://{host}"));
        }
        b.body(Body::empty()).expect("request")
    }

    async fn status_of(r: Router, request: HttpRequest<Body>) -> StatusCode {
        r.oneshot(request).await.expect("response").status()
    }

    #[test]
    fn target_validation_fails_closed() {
        assert!(front_ingress_router(vec![], Arc::new(UnavailableFrontActor), Arc::new(crate::front_backend::PgFrontIngressBackend::fail_closed())).is_err());
        let dup = FrontIngressTarget { host: "pms.example".into(), origin: "https://pms.example".into(), app: FrontAppKind::Pms };
        assert!(front_ingress_router(vec![dup.clone(), dup], Arc::new(UnavailableFrontActor), Arc::new(StubFrontIngressBackend)).is_err());
    }

    #[tokio::test]
    async fn host_and_app_gates_404() {
        // Unknown host -> 404; mismatched app for host -> 404.
        assert_eq!(status_of(router(), req("GET", "/api/v1/front/acme/co/pms/home", "unknown.example")).await, StatusCode::NOT_FOUND);
        assert_eq!(status_of(router(), req("GET", "/api/v1/front/acme/co/pos/home", "pms.example")).await, StatusCode::NOT_FOUND);
        assert_eq!(status_of(router(), req("GET", "/api/v1/front/acme/co/finance/home", "pms.example")).await, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn origin_and_put_gates() {
        // POST without origin -> 403 (builder adds origin; rebuild bare).
        let bare = HttpRequest::builder().method("POST")
            .uri("/api/v1/front/acme/co/pms/home").header("host", "pms.example")
            .body(Body::empty()).expect("request");
        assert_eq!(status_of(router(), bare).await, StatusCode::FORBIDDEN);
        // PUT pos uploads -> 404 gate before actor.
        assert_eq!(status_of(router(), req("PUT", "/api/v1/front/acme/co/pos/uploads/x/content", "pos.example")).await, StatusCode::NOT_FOUND);
        assert_eq!(status_of(router(), req("PUT", "/api/v1/front/acme/co/pms/home", "pms.example")).await, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn location_shape_and_unknown_get() {
        let bad_loc = HttpRequest::builder().method("GET")
            .uri("/api/v1/front/acme/co/pms/home").header("host", "pms.example")
            .header("x-erpx-front-location", "foo").body(Body::empty()).expect("request");
        assert_eq!(status_of(router(), bad_loc).await, StatusCode::NOT_FOUND);
        // Unknown GET subpath: 403 with no actor work (stub actor would 503).
        assert_eq!(status_of(router(), req("GET", "/api/v1/front/acme/co/pms/nope", "pms.example")).await, StatusCode::FORBIDDEN);
        // Known group reaches stub actor -> 503 FRONT_INGRESS_NOT_WIRED.
        assert_eq!(status_of(router(), req("GET", "/api/v1/front/acme/co/pms/money", "pms.example")).await, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn sanitize_replaces_spoofed_headers() {
        let mut inbound = HeaderMap::new();
        inbound.insert("x-erpx-destination", HeaderValue::from_static("spoofed"));
        inbound.insert("x-erpx-front-location", HeaderValue::from_static("branches/hq"));
        inbound.insert("x-custom", HeaderValue::from_static("keep"));
        let req = FrontRequest {
            holding_slug: "acme".into(), company_slug: "co".into(),
            app: FrontAppKind::Pms, rest: vec!["home".into()],
            method: "GET".into(), raw_front_company_mismatch: false,
            headers: inbound.clone(), query_location: None, query: String::new(),
        };
        let scope = proxy_scope("acme", &["branches".into(), "hq".into()]);
        let out = sanitize_headers(&inbound, &req, &scope);
        assert_eq!(out.get("x-erpx-destination").unwrap(), "pms/home");
        assert_eq!(out.get("x-erpx-workspace-kind").unwrap(), "branch");
        assert_eq!(out.get("x-erpx-branch-slug").unwrap(), "hq");
        assert_eq!(out.get("x-erpx-front-location").unwrap(), "branches/hq");
        assert_eq!(out.get("x-custom").unwrap(), "keep");
    }

    #[test]
    fn roles_post_body_validation() {
        assert!(parse_roles_post(br#"{"location":"holding","assignmentId":"a1","revision":0}"#).is_ok());
        assert!(parse_roles_post(br#"{"location":"","assignmentId":"a1","revision":0}"#).is_err());
        assert!(parse_roles_post(br#"{"location":"holding","assignmentId":"a1","revision":-1}"#).is_err());
        assert!(parse_roles_post(br#"{"location":"holding","assignmentId":"a1","revision":1.5}"#).is_err());
    }
}
