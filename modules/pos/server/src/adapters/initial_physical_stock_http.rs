//! Owner-local HTTP ingress for the native POS initial physical stock
//! subtree.
//!
//! Exact native counterpart of the retained TypeScript
//! `GET|POST /api/v1/holdings/{holdingSlug}/pos/initial-physical-stock/{...path}`
//! route: the workspace read (bare path with an exact
//! warehouse/product/count-date selection query, or one Count id), the
//! record Flow read (`{id}/flow`, no query), the create command (bare
//! path, `201`), the Flow assignment (`{id}/flow`, `200`) and the five
//! Count transitions (`200`). Transport facts only: registered
//! Host/Holding target, exact POST origin when present, one
//! `Idempotency-Key`, bounded strict JSON input and business-error
//! mapping. GET never reads the Origin header, exactly like the retained
//! route. Normal Account session resolution (`requireWorkContext`),
//! current authority, purchase admission, the selection source reads,
//! context-key derivation, the seed capture, the native Count
//! create/transition commands and the workflow Flow applications remain
//! composition responsibilities behind
//! [`PosInitialStockHttpBackend`]; this router never mints a session,
//! actor or entitlement and never runs SQL.
use super::native_pos_lock_sql::{INITIAL_PHYSICAL_STOCK_ACCOUNTING, lock_plan};
use crate::domain::initial_physical_stock::{
    Action, ActionInput, CountReceipt, CreateInput, FlowAssignReceipt, FlowInput, GetRoute,
    PostRoute, Selection, View, classify_get, classify_post, route_missing, valid_flow_value,
    valid_view,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// Retained optional catch-all route (TS `initial-physical-stock/[[...path]]`).
pub const INITIAL_STOCK_PATH: &str =
    "/api/v1/holdings/{holding_slug}/pos/initial-physical-stock/{*path}";
/// Bare subtree root, served by the same handlers with an empty path.
pub const INITIAL_STOCK_BASE_PATH: &str =
    "/api/v1/holdings/{holding_slug}/pos/initial-physical-stock";

const BODY_LIMIT: usize = 2 * 1024 * 1024;

pub type InitialStockHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct WorkspaceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub selection: &'a Selection,
    pub headers: &'a HeaderMap,
}

pub struct FlowRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub count_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct CreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub input: &'a CreateInput,
    pub headers: &'a HeaderMap,
}

pub struct AssignFlowRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub count_id: &'a str,
    pub input: &'a FlowInput,
    pub headers: &'a HeaderMap,
}

pub struct TransitionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub count_id: &'a str,
    pub action: Action,
    pub input: &'a ActionInput,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, owner authority, purchase
/// admission, the selection/seed source reads, the native Count
/// create/transition commands and the workflow Flow applications. The
/// router never derives a permission, Company or context key.
pub trait PosInitialStockHttpBackend: Send + Sync {
    /// Configured dispatch authority; the backend still authenticates
    /// the Account session and current work selection before executing.
    fn company_id(&self) -> &str;

    /// Retained `posInitialPhysicalStockCountWorkspace` read.
    fn workspace<'a>(&'a self, request: WorkspaceRequest<'a>) -> InitialStockHttpFuture<'a, View>;

    /// Retained `posInitialPhysicalStockCountFlow` read. The workflow
    /// view is returned opaquely and structurally guarded by the router.
    fn flow<'a>(
        &'a self,
        request: FlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, serde_json::Value>;

    /// Retained seed capture plus the native Count save command.
    fn create<'a>(&'a self, request: CreateRequest<'a>)
    -> InitialStockHttpFuture<'a, CountReceipt>;

    /// Retained `assignPosInitialPhysicalStockCountFlow` application.
    fn assign_flow<'a>(
        &'a self,
        request: AssignFlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, FlowAssignReceipt>;

    /// Native Count transition command for the dispatched action.
    fn transition<'a>(
        &'a self,
        request: TransitionRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt>;
}

pub struct PosInitialStockHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PosInitialStockHttpBackend>,
}

pub struct PosInitialStockHttpState {
    targets: BTreeMap<(String, String, String), PosInitialStockHttpTarget>,
}

/// Retained `posInitialPhysicalStockAccountingLocks` batch: the single
/// owner lock statement for the initial-stock accounting sources.
pub fn initial_physical_stock_accounting_locks() -> Vec<&'static str> {
    match lock_plan(INITIAL_PHYSICAL_STOCK_ACCOUNTING) {
        Some(statement) => vec![statement],
        None => Vec::new(),
    }
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Use one unambiguous POS initial physical stock request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_INITIAL_PHYSICAL_STOCK_SOURCE_INVALID",
        "The POS initial physical stock source could not be read back.",
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID",
        "The stock Count command is unavailable.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

impl PosInitialStockHttpState {
    pub fn new(targets: Vec<PosInitialStockHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || CompanyId::new(target.backend.company_id()).is_err()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.backend.company_id().to_owned(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "POS_INITIAL_PHYSICAL_STOCK_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<(&'a PosInitialStockHttpTarget, &'a str), BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(route_missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|value| CompanyId::new(*value).is_ok())
            .ok_or_else(invalid_request)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(route_missing)?;
        Ok((target, host))
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        path: &[String],
        query: Option<&str>,
    ) -> Response {
        match self.read_inner(headers, holding_slug, path, query).await {
            Ok((status, value)) => bounded(status, value),
            Err(error) => error_response(error),
        }
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        path: &[String],
        query: Option<&str>,
    ) -> Result<(StatusCode, serde_json::Value), BusinessError> {
        let (target, host) = self.target(headers, holding_slug)?;
        match classify_get(path, query)? {
            GetRoute::Workspace(selection) => {
                let view = target
                    .backend
                    .workspace(WorkspaceRequest {
                        host,
                        holding_slug: &target.holding_slug,
                        selection: &selection,
                        headers,
                    })
                    .await?;
                if !valid_view(&view, target.backend.company_id()) {
                    return Err(source_invalid());
                }
                Ok((StatusCode::OK, serde_json::json!({"data": view.value()})))
            }
            GetRoute::Flow(count_id) => {
                let value = target
                    .backend
                    .flow(FlowRequest {
                        host,
                        holding_slug: &target.holding_slug,
                        count_id: &count_id,
                        headers,
                    })
                    .await?;
                if !valid_flow_value(&value, &count_id) {
                    return Err(source_invalid());
                }
                Ok((StatusCode::OK, serde_json::json!({"data": value})))
            }
        }
    }

    /// Exact POST handler used by both the Router and owner tests.
    pub async fn execute(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        path: &[String],
        body: &[u8],
    ) -> Response {
        match self.execute_inner(headers, holding_slug, path, body).await {
            Ok((status, value)) => bounded(status, value),
            Err(error) => error_response(error),
        }
    }

    async fn execute_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        path: &[String],
        body: &[u8],
    ) -> Result<(StatusCode, serde_json::Value), BusinessError> {
        let (target, host) = self.target(headers, holding_slug)?;
        if unique_header(headers, header::ORIGIN.as_str())?
            .is_some_and(|value| value != target.origin)
        {
            return Err(origin_forbidden());
        }
        let route = classify_post(path)?;
        let key_text = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let key = CommandKey::new(key_text).map_err(|_| key_required())?;
        if body.len() > BODY_LIMIT {
            return Err(invalid_request());
        }
        let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
        let key = key.as_str();
        match route {
            PostRoute::Create => {
                let input = CreateInput::parse(&value)?;
                let receipt = target
                    .backend
                    .create(CreateRequest {
                        host,
                        holding_slug: &target.holding_slug,
                        key,
                        input: &input,
                        headers,
                    })
                    .await?;
                if !receipt.valid_create(key) {
                    return Err(response_invalid());
                }
                Ok((
                    StatusCode::CREATED,
                    serde_json::json!({"data": receipt.value()}),
                ))
            }
            PostRoute::AssignFlow(count_id) => {
                let input = FlowInput::parse(&value)?;
                let receipt = target
                    .backend
                    .assign_flow(AssignFlowRequest {
                        host,
                        holding_slug: &target.holding_slug,
                        key,
                        count_id: &count_id,
                        input: &input,
                        headers,
                    })
                    .await?;
                if !receipt.valid_for(&count_id) {
                    return Err(response_invalid());
                }
                Ok((StatusCode::OK, serde_json::json!({"data": receipt.value()})))
            }
            PostRoute::Transition(count_id, action) => {
                let input = ActionInput::parse(&value)?;
                let receipt = target
                    .backend
                    .transition(TransitionRequest {
                        host,
                        holding_slug: &target.holding_slug,
                        key,
                        count_id: &count_id,
                        action,
                        input: &input,
                        headers,
                    })
                    .await?;
                if !receipt.valid_transition(&count_id) {
                    return Err(response_invalid());
                }
                Ok((StatusCode::OK, serde_json::json!({"data": receipt.value()})))
            }
        }
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(status: StatusCode, value: serde_json::Value) -> Response {
    let mut response = (status, Json(value)).into_response();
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

pub fn pos_initial_stock_router(
    targets: Vec<PosInitialStockHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(INITIAL_STOCK_BASE_PATH, get(get_root).post(post_root))
        .route(INITIAL_STOCK_PATH, get(get_wildcard).post(post_wildcard))
        .with_state(Arc::new(PosInitialStockHttpState::new(targets)?)))
}

fn segments(rest: &str) -> Vec<String> {
    rest.split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect()
}

async fn get_root(
    State(state): State<Arc<PosInitialStockHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read(request.headers(), &slug, &[], query.as_deref())
        .await
}

async fn get_wildcard(
    State(state): State<Arc<PosInitialStockHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read(request.headers(), &slug, &segments(&rest), query.as_deref())
        .await
}

async fn post_root(
    State(state): State<Arc<PosInitialStockHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    post_body(&state, &slug, &[], request).await
}

async fn post_wildcard(
    State(state): State<Arc<PosInitialStockHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    post_body(&state, &slug, &segments(&rest), request).await
}

async fn post_body(
    state: &PosInitialStockHttpState,
    slug: &str,
    path: &[String],
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(invalid_request()),
    };
    state.execute(&parts.headers, slug, path, &body).await
}
