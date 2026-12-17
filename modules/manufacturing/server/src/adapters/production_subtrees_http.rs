//! Owner-local HTTP ingress for the Manufacturing production subtrees:
//! `initial-physical-stock/[[...path]]` and `posting-setup/[...path]`
//! (the production root itself is a separate slice and is not served here).
//!
//! Transport facts only: registered Host/Holding target, the retained exact
//! browser-origin guard (absent or empty allowed, present must equal), the
//! retained `Idempotency-Key` guard, bounded private JSON, route-local
//! selection/profile extraction from `domain::production_subtrees`, and
//! the `{data}` envelope. Session/scope resolution, the owner schemas
//! (inventory count/master, commerce existing-mapping, finance
//! prerequisites), seed chaining, native forwards and all SQL remain
//! composition responsibilities supplied through the backend traits; this
//! router never mints or executes any of those facts. A `None` result from
//! the create/action/profile ports means the native transport is not
//! configured, which the retained routes surface as the branch-exact 503s
//! below, in the retained order relative to schema extraction.
use crate::domain::production_subtrees::{
    CountAction, MasterKind, Selection, flow_query_invalid, initial_missing, parse_selection,
    profile_input, profile_invalid, selection_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const MAX_KEY: usize = 200;
const INITIAL_BASE: &str = "/api/v1/holdings/{holding_slug}/production/initial-physical-stock";
const POSTING_BASE: &str = "/api/v1/holdings/{holding_slug}/production/posting-setup";

pub type InitialStockFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub type PostingSubtreeFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct InitialStockHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    /// Inbound headers so the backend can resolve the Account session proof
    /// and Holding workspace scope.
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct PostingSubtreeHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    /// Inbound headers so the backend can resolve the Account session proof
    /// and Holding workspace scope.
    pub headers: &'a HeaderMap,
}

/// The retained routes return only `{data}` (plus `Cache-Control`).
#[derive(Clone, Debug)]
pub struct InitialStockHttpResponse {
    pub data: Value,
}

impl InitialStockHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

/// The retained routes return only `{data}` (plus `Cache-Control`).
#[derive(Clone, Debug)]
pub struct PostingSubtreeHttpResponse {
    pub data: Value,
}

impl PostingSubtreeHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait InitialStockBackend: Send + Sync {
    /// Bare workspace read; `selection` passed the retained query rules.
    fn workspace<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        selection: &'a Selection,
    ) -> InitialStockFuture<'a, Value>;

    /// Record workspace read by count id (no query accepted).
    fn record<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, Value>;

    /// Record flow read by count id (no query accepted).
    fn flow<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, Value>;

    /// Create-only master under `masters/{products,warehouses}` (201).
    fn create_master<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        kind: MasterKind,
        input: Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Value>;

    /// First-count create: seed capture chained into the native count
    /// save (201). `Ok(None)` = native transport unconfigured.
    fn create_count<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Option<Value>>;

    /// Flow assignment for one count (200).
    fn assign_flow<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Value>;

    /// Native count transition (200). The retained route forwards the
    /// inbound headers and parsed action body; no key is taken here.
    /// `Ok(None)` = native transport unconfigured.
    fn count_action<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        action: CountAction,
        input: Value,
    ) -> InitialStockFuture<'a, Option<Value>>;
}

pub trait PostingSubtreeBackend: Send + Sync {
    /// `GET posting-setup/profiles`.
    fn profiles<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// `GET posting-setup/existing`.
    fn existing<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// `POST posting-setup/charts` (201).
    fn create_chart<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// `POST posting-setup/accounts` (201).
    fn create_account<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// `POST posting-setup/periods` (201).
    fn create_period<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// `POST posting-setup/rates` (201).
    fn confirm_rate<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// `POST posting-setup/existing/confirm` (201).
    fn confirm_existing<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value>;

    /// Wave-3 availability gate, checked before profile extraction
    /// exactly as the retained route checks it.
    fn accounting_available(&self) -> bool;

    /// Accounting-profile create (`review_id: None`, 201) or review
    /// (`Some(id)`, 200) with the extracted profile input.
    /// `Ok(None)` = native transport unconfigured.
    fn accounting_profile<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        review_id: Option<&'a str>,
        input: &'a Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Option<Value>>;
}

pub struct InitialStockTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn InitialStockBackend>,
}

pub struct PostingSubtreeTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PostingSubtreeBackend>,
}

struct InitialStockState {
    targets: BTreeMap<(String, String), InitialStockTarget>,
}

struct PostingSubtreeState {
    targets: BTreeMap<(String, String), PostingSubtreeTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
}

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

fn count_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_INVENTORY_COUNT_UNAVAILABLE",
        "The native stock Count command is unavailable.",
    )
}

fn profile_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_MANUFACTURING_UNAVAILABLE",
        "The native Manufacturing profile command is unavailable.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_json());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_json()))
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

/// Exact TS POST origin guard: an absent (or empty) origin is allowed, a
/// present one must equal the registered public origin.
fn check_origin(headers: &HeaderMap, expected: &str) -> Result<(), BusinessError> {
    match unique_header(headers, "origin")? {
        Some(origin) if !origin.is_empty() && origin != expected => Err(origin_forbidden()),
        _ => Ok(()),
    }
}

fn require_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, "idempotency-key")?
        .filter(|value| !value.is_empty())
        .ok_or_else(command_key_required)?;
    if key.chars().count() > MAX_KEY {
        return Err(invalid_json());
    }
    Ok(key.to_owned())
}

fn lookup<'a, T>(
    targets: &'a BTreeMap<(String, String), T>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a T, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn input_object(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid_json())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_json())?;
    if !value.is_object() {
        return Err(validation_failed());
    }
    Ok(value)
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
    let mut response = (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn bounded(value: Value, status: StatusCode) -> Response {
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

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| (bytes[at] as char).to_digit(16).map(|digit| digit as u8);
                match (hex(index + 1), hex(index + 2)) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decoded query pairs in wire order (duplicates preserved, so the
/// retained single-value rule can reject them).
fn query_pairs(query: Option<&str>) -> Vec<(String, String)> {
    let Some(query) = query else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode(key), percent_decode(value)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

fn has_query(request: &Request) -> bool {
    request.uri().query().is_some_and(|query| !query.is_empty())
}

pub fn initial_stock_router(targets: Vec<InitialStockTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(INITIAL_BASE, get(get_workspace).post(post_create))
        .route(
            &format!("{INITIAL_BASE}/masters/products"),
            post(post_master_products),
        )
        .route(
            &format!("{INITIAL_BASE}/masters/warehouses"),
            post(post_master_warehouses),
        )
        .route(&format!("{INITIAL_BASE}/{{count_id}}"), get(get_record))
        .route(
            &format!("{INITIAL_BASE}/{{count_id}}/flow"),
            get(get_flow).post(post_flow),
        )
        .route(
            &format!("{INITIAL_BASE}/{{count_id}}/{{action}}"),
            post(post_action),
        )
        .with_state(Arc::new(InitialStockState {
            targets: configured,
        })))
}

pub fn posting_setup_subtree_router(
    targets: Vec<PostingSubtreeTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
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
            &format!("{POSTING_BASE}/profiles"),
            get(get_profiles).post(post_profile_create),
        )
        .route(&format!("{POSTING_BASE}/existing"), get(get_existing))
        .route(&format!("{POSTING_BASE}/charts"), post(post_chart))
        .route(&format!("{POSTING_BASE}/accounts"), post(post_account))
        .route(&format!("{POSTING_BASE}/periods"), post(post_period))
        .route(&format!("{POSTING_BASE}/rates"), post(post_rate))
        .route(
            &format!("{POSTING_BASE}/existing/confirm"),
            post(post_existing_confirm),
        )
        .route(
            &format!("{POSTING_BASE}/profiles/{{profile_id}}/decide"),
            post(post_profile_review),
        )
        .with_state(Arc::new(PostingSubtreeState {
            targets: configured,
        })))
}

async fn get_workspace(
    State(state): State<Arc<InitialStockState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = lookup(&state.targets, request.headers(), &slug)?;
        let selection = parse_selection(&query_pairs(request.uri().query()))?;
        target
            .backend
            .workspace(
                InitialStockHttpRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: request.headers(),
                },
                &selection,
            )
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(InitialStockHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn get_record(
    State(state): State<Arc<InitialStockState>>,
    Path((slug, count_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = lookup(&state.targets, request.headers(), &slug)?;
        if count_id == "masters" {
            return Err(initial_missing());
        }
        if has_query(&request) {
            return Err(selection_invalid());
        }
        target
            .backend
            .record(
                InitialStockHttpRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: request.headers(),
                },
                &count_id,
            )
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(InitialStockHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn get_flow(
    State(state): State<Arc<InitialStockState>>,
    Path((slug, count_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = lookup(&state.targets, request.headers(), &slug)?;
        if count_id == "masters" {
            return Err(initial_missing());
        }
        if has_query(&request) {
            return Err(flow_query_invalid());
        }
        target
            .backend
            .flow(
                InitialStockHttpRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: request.headers(),
                },
                &count_id,
            )
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(InitialStockHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

/// Shared POST guard order after target/origin: retained path check is
/// done by each handler before the key guard, mirroring the route.
fn initial_post_target<'a>(
    state: &'a InitialStockState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a InitialStockTarget, BusinessError> {
    let target = lookup(&state.targets, headers, slug)?;
    check_origin(headers, &target.origin)?;
    Ok(target)
}

async fn post_create(
    State(state): State<Arc<InitialStockState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let (host, holding) = {
            let target = initial_post_target(&state, request.headers(), &slug)?;
            (target.host.clone(), target.holding_slug.clone())
        };
        let key = require_key(request.headers())?;
        let headers = request.headers().clone();
        let body = input_object(request).await?;
        let target = lookup(&state.targets, &headers, &slug)?;
        target
            .backend
            .create_count(
                InitialStockHttpRequest {
                    host: &host,
                    holding_slug: &holding,
                    headers: &headers,
                },
                body,
                &key,
            )
            .await?
            .ok_or_else(count_unavailable)
    }
    .await;
    match result {
        Ok(data) => bounded(
            InitialStockHttpResponse { data }.value(),
            StatusCode::CREATED,
        ),
        Err(error) => error_response(error),
    }
}

async fn post_master(
    state: &InitialStockState,
    slug: &str,
    kind: MasterKind,
    request: Request,
) -> Result<Value, BusinessError> {
    let (host, holding) = {
        let target = initial_post_target(state, request.headers(), slug)?;
        (target.host.clone(), target.holding_slug.clone())
    };
    let key = require_key(request.headers())?;
    let headers = request.headers().clone();
    let body = input_object(request).await?;
    let target = lookup(&state.targets, &headers, slug)?;
    target
        .backend
        .create_master(
            InitialStockHttpRequest {
                host: &host,
                holding_slug: &holding,
                headers: &headers,
            },
            kind,
            body,
            &key,
        )
        .await
}

async fn post_master_products(
    State(state): State<Arc<InitialStockState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    match post_master(&state, &slug, MasterKind::Products, request).await {
        Ok(data) => bounded(
            InitialStockHttpResponse { data }.value(),
            StatusCode::CREATED,
        ),
        Err(error) => error_response(error),
    }
}

async fn post_master_warehouses(
    State(state): State<Arc<InitialStockState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    match post_master(&state, &slug, MasterKind::Warehouses, request).await {
        Ok(data) => bounded(
            InitialStockHttpResponse { data }.value(),
            StatusCode::CREATED,
        ),
        Err(error) => error_response(error),
    }
}

async fn post_flow(
    State(state): State<Arc<InitialStockState>>,
    Path((slug, count_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let (host, holding) = {
            let target = initial_post_target(&state, request.headers(), &slug)?;
            (target.host.clone(), target.holding_slug.clone())
        };
        if count_id == "masters" {
            return Err(initial_missing());
        }
        let key = require_key(request.headers())?;
        let headers = request.headers().clone();
        let body = input_object(request).await?;
        let target = lookup(&state.targets, &headers, &slug)?;
        target
            .backend
            .assign_flow(
                InitialStockHttpRequest {
                    host: &host,
                    holding_slug: &holding,
                    headers: &headers,
                },
                &count_id,
                body,
                &key,
            )
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(InitialStockHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn post_action(
    State(state): State<Arc<InitialStockState>>,
    Path((slug, count_id, segment)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let (host, holding) = {
            let target = initial_post_target(&state, request.headers(), &slug)?;
            (target.host.clone(), target.holding_slug.clone())
        };
        let action = CountAction::parse(&segment).ok_or_else(initial_missing)?;
        if count_id == "masters" {
            return Err(initial_missing());
        }
        // The retained route requires the key on every POST branch, even
        // though the native transition transport does not consume it.
        let _key = require_key(request.headers())?;
        let headers = request.headers().clone();
        let body = input_object(request).await?;
        let target = lookup(&state.targets, &headers, &slug)?;
        target
            .backend
            .count_action(
                InitialStockHttpRequest {
                    host: &host,
                    holding_slug: &holding,
                    headers: &headers,
                },
                &count_id,
                action,
                body,
            )
            .await?
            .ok_or_else(count_unavailable)
    }
    .await;
    match result {
        Ok(data) => bounded(InitialStockHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn get_profiles(
    State(state): State<Arc<PostingSubtreeState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = lookup(&state.targets, request.headers(), &slug)?;
        target
            .backend
            .profiles(PostingSubtreeHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(PostingSubtreeHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn get_existing(
    State(state): State<Arc<PostingSubtreeState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = lookup(&state.targets, request.headers(), &slug)?;
        target
            .backend
            .existing(PostingSubtreeHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(PostingSubtreeHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

fn posting_post_target<'a>(
    state: &'a PostingSubtreeState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PostingSubtreeTarget, BusinessError> {
    let target = lookup(&state.targets, headers, slug)?;
    check_origin(headers, &target.origin)?;
    Ok(target)
}

macro_rules! posting_write {
    ($name:ident, $method:ident) => {
        async fn $name(
            State(state): State<Arc<PostingSubtreeState>>,
            Path(slug): Path<String>,
            request: Request,
        ) -> Response {
            let result = async {
                let (host, holding) = {
                    let target = posting_post_target(&state, request.headers(), &slug)?;
                    (target.host.clone(), target.holding_slug.clone())
                };
                let key = require_key(request.headers())?;
                let headers = request.headers().clone();
                let body = input_object(request).await?;
                let target = lookup(&state.targets, &headers, &slug)?;
                target
                    .backend
                    .$method(
                        PostingSubtreeHttpRequest {
                            host: &host,
                            holding_slug: &holding,
                            headers: &headers,
                        },
                        body,
                        &key,
                    )
                    .await
            }
            .await;
            match result {
                Ok(data) => bounded(
                    PostingSubtreeHttpResponse { data }.value(),
                    StatusCode::CREATED,
                ),
                Err(error) => error_response(error),
            }
        }
    };
}

posting_write!(post_chart, create_chart);
posting_write!(post_account, create_account);
posting_write!(post_period, create_period);
posting_write!(post_rate, confirm_rate);
posting_write!(post_existing_confirm, confirm_existing);

async fn post_profile(
    state: &PostingSubtreeState,
    slug: &str,
    review_id: Option<&str>,
    request: Request,
) -> Result<Value, BusinessError> {
    let (host, holding, available) = {
        let target = posting_post_target(state, request.headers(), slug)?;
        (
            target.host.clone(),
            target.holding_slug.clone(),
            target.backend.accounting_available(),
        )
    };
    let key = require_key(request.headers())?;
    let headers = request.headers().clone();
    let body = input_object(request).await?;
    if !available {
        return Err(profile_unavailable());
    }
    let input = profile_input(&body, review_id.is_some()).ok_or_else(profile_invalid)?;
    let target = lookup(&state.targets, &headers, slug)?;
    target
        .backend
        .accounting_profile(
            PostingSubtreeHttpRequest {
                host: &host,
                holding_slug: &holding,
                headers: &headers,
            },
            review_id,
            &input,
            &key,
        )
        .await?
        .ok_or_else(profile_unavailable)
}

async fn post_profile_create(
    State(state): State<Arc<PostingSubtreeState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    match post_profile(&state, &slug, None, request).await {
        Ok(data) => bounded(
            PostingSubtreeHttpResponse { data }.value(),
            StatusCode::CREATED,
        ),
        Err(error) => error_response(error),
    }
}

async fn post_profile_review(
    State(state): State<Arc<PostingSubtreeState>>,
    Path((slug, profile_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    match post_profile(&state, &slug, Some(&profile_id), request).await {
        Ok(data) => bounded(PostingSubtreeHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Forward,
        Unavailable,
        Conflict,
    }

    #[derive(Default)]
    struct InitialProbe {
        mode: Mode,
        calls: Mutex<Vec<String>>,
    }

    impl InitialProbe {
        fn new(mode: Mode) -> Self {
            Self {
                mode,
                calls: Mutex::new(Vec::new()),
            }
        }

        fn note(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }

        fn optional(&self, data: Value) -> Result<Option<Value>, BusinessError> {
            match self.mode {
                Mode::Forward => Ok(Some(data)),
                Mode::Unavailable => Ok(None),
                Mode::Conflict => Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Changed. Reload and retry.",
                )),
            }
        }
    }

    impl Default for Mode {
        fn default() -> Self {
            Self::Forward
        }
    }

    impl InitialStockBackend for InitialProbe {
        fn workspace<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            selection: &'a Selection,
        ) -> InitialStockFuture<'a, Value> {
            self.note(format!(
                "workspace:{}/{}/{}",
                selection.warehouse_id.as_deref().unwrap_or("-"),
                selection.product_id.as_deref().unwrap_or("-"),
                selection.count_date.as_deref().unwrap_or("-")
            ));
            let warehouse = selection.warehouse_id.clone();
            let product = selection.product_id.clone();
            let date = selection.count_date.clone();
            Box::pin(async move {
                Ok(json!({"warehouseId": warehouse, "productId": product, "countDate": date}))
            })
        }

        fn record<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            count_id: &'a str,
        ) -> InitialStockFuture<'a, Value> {
            self.note(format!("record:{count_id}"));
            let count_id = count_id.to_owned();
            Box::pin(async move { Ok(json!({"id": count_id, "status": "draft"})) })
        }

        fn flow<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            count_id: &'a str,
        ) -> InitialStockFuture<'a, Value> {
            self.note(format!("flow:{count_id}"));
            let count_id = count_id.to_owned();
            Box::pin(async move { Ok(json!({"recordId": count_id, "version": 0})) })
        }

        fn create_master<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            kind: MasterKind,
            input: Value,
            key: &'a str,
        ) -> InitialStockFuture<'a, Value> {
            self.note(format!("master:{}:{key}", kind.as_str()));
            Box::pin(async move { Ok(json!({"kind": kind.as_str(), "echo": input, "key": key})) })
        }

        fn create_count<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            input: Value,
            key: &'a str,
        ) -> InitialStockFuture<'a, Option<Value>> {
            self.note(format!("create:{key}"));
            let data = json!({"id": "count-1", "status": "draft", "echo": input, "key": key});
            Box::pin(async move { self.optional(data) })
        }

        fn assign_flow<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            count_id: &'a str,
            input: Value,
            key: &'a str,
        ) -> InitialStockFuture<'a, Value> {
            self.note(format!("assign:{count_id}:{key}"));
            Box::pin(async move { Ok(json!({"id": count_id, "echo": input, "key": key})) })
        }

        fn count_action<'a>(
            &'a self,
            _: InitialStockHttpRequest<'a>,
            count_id: &'a str,
            action: CountAction,
            input: Value,
        ) -> InitialStockFuture<'a, Option<Value>> {
            self.note(format!("action:{}:{}", count_id, action.as_str()));
            let data = json!({"id": count_id, "action": action.as_str(), "echo": input});
            Box::pin(async move { self.optional(data) })
        }
    }

    #[derive(Default)]
    struct PostingProbe {
        mode: Mode,
        available: bool,
        calls: Mutex<Vec<String>>,
    }

    impl PostingProbe {
        fn new(mode: Mode, available: bool) -> Self {
            Self {
                mode,
                available,
                calls: Mutex::new(Vec::new()),
            }
        }

        fn note(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }

        fn optional(&self, data: Value) -> Result<Option<Value>, BusinessError> {
            match self.mode {
                Mode::Forward => Ok(Some(data)),
                Mode::Unavailable => Ok(None),
                Mode::Conflict => Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Changed. Reload and retry.",
                )),
            }
        }

        fn write<'a>(
            &self,
            name: &'static str,
            input: Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.note(format!("{name}:{key}"));
            let mode = self.mode;
            Box::pin(async move {
                if mode == Mode::Conflict {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "CONFLICT",
                        "Changed. Reload and retry.",
                    ));
                }
                Ok(json!({"name": name, "echo": input, "key": key}))
            })
        }
    }

    impl PostingSubtreeBackend for PostingProbe {
        fn profiles<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.note("profiles".into());
            Box::pin(async { Ok(json!({"profiles": []})) })
        }

        fn existing<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.note("existing".into());
            Box::pin(async { Ok(json!({"configured": false})) })
        }

        fn create_chart<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
            input: Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.write("chart", input, key)
        }

        fn create_account<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
            input: Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.write("account", input, key)
        }

        fn create_period<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
            input: Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.write("period", input, key)
        }

        fn confirm_rate<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
            input: Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.write("rate", input, key)
        }

        fn confirm_existing<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
            input: Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Value> {
            self.write("existing-confirm", input, key)
        }

        fn accounting_available(&self) -> bool {
            self.available
        }

        fn accounting_profile<'a>(
            &'a self,
            _: PostingSubtreeHttpRequest<'a>,
            review_id: Option<&'a str>,
            input: &'a Value,
            key: &'a str,
        ) -> PostingSubtreeFuture<'a, Option<Value>> {
            self.note(format!("profile:{}:{key}", review_id.unwrap_or("-")));
            let review_id = review_id.map(ToOwned::to_owned);
            let input = input.clone();
            let key = key.to_owned();
            Box::pin(async move {
                self.optional(json!({"review": review_id, "input": input, "key": key}))
            })
        }
    }

    const HOST: &str = "Host: acme.example.test\r\n";
    const ORIGIN: &str = "Origin: https://acme.example.test\r\n";
    const EVIL_ORIGIN: &str = "Origin: https://evil.example.test\r\n";
    const INITIAL: &str = "/api/v1/holdings/acme/production/initial-physical-stock";
    const POSTING: &str = "/api/v1/holdings/acme/production/posting-setup";
    const INITIAL_MISSING_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Manufacturing initial physical stock route not found."}}"#;
    const SELECTION_BODY: &str = r#"{"error":{"code":"VALIDATION_FAILED","message":"Use one exact warehouse, product and count date selection."}}"#;
    const FLOW_QUERY_BODY: &str = r#"{"error":{"code":"VALIDATION_FAILED","message":"The record Flow does not accept a selection query."}}"#;
    const KEY_BODY: &str =
        r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#;
    const INVALID_JSON_BODY: &str =
        r#"{"error":{"code":"INVALID_JSON","message":"Use valid JSON."}}"#;
    const COUNT_503_BODY: &str = r#"{"error":{"code":"NATIVE_INVENTORY_COUNT_UNAVAILABLE","message":"The native stock Count command is unavailable."}}"#;
    const PROFILE_503_BODY: &str = r#"{"error":{"code":"NATIVE_MANUFACTURING_UNAVAILABLE","message":"The native Manufacturing profile command is unavailable."}}"#;
    const PROFILE_422_BODY: &str = r#"{"error":{"code":"MANUFACTURING_ACCOUNTING_REQUEST_INVALID","message":"Review the accounting profile details."}}"#;

    async fn serve_initial(
        mode: Mode,
    ) -> (
        Arc<InitialProbe>,
        std::net::SocketAddr,
        tokio::task::JoinHandle<()>,
    ) {
        let probe = Arc::new(InitialProbe::new(mode));
        let router = initial_stock_router(vec![InitialStockTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (
            probe,
            addr,
            tokio::spawn(async move {
                let _ = serve(listener, router).await;
            }),
        )
    }

    async fn serve_posting(
        mode: Mode,
        available: bool,
    ) -> (
        Arc<PostingProbe>,
        std::net::SocketAddr,
        tokio::task::JoinHandle<()>,
    ) {
        let probe = Arc::new(PostingProbe::new(mode, available));
        let router = posting_setup_subtree_router(vec![PostingSubtreeTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (
            probe,
            addr,
            tokio::spawn(async move {
                let _ = serve(listener, router).await;
            }),
        )
    }

    async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status: u16 = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (
            status,
            text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned(),
        )
    }

    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n")
    }

    fn post(path: &str, key: Option<&str>, origin: &str, body: &str) -> String {
        let key_line = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\n{HOST}{origin}{key_line}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn initial_reads_dispatch_with_selection_rules() {
        let (probe, addr, server) = serve_initial(Mode::Forward).await;
        let bare = call(
            addr,
            get(&format!(
                "{INITIAL}?warehouseId=wh-1&productId=prod-1&countDate=2026-09-02"
            )),
        )
        .await;
        let record = call(addr, get(&format!("{INITIAL}/count-1"))).await;
        let flow = call(addr, get(&format!("{INITIAL}/count-1/flow"))).await;
        server.abort();
        assert_eq!(
            bare,
            (
                200,
                r#"{"data":{"countDate":"2026-09-02","productId":"prod-1","warehouseId":"wh-1"}}"#
                    .to_owned()
            )
        );
        assert_eq!(
            record,
            (
                200,
                r#"{"data":{"id":"count-1","status":"draft"}}"#.to_owned()
            )
        );
        assert_eq!(
            flow,
            (
                200,
                r#"{"data":{"recordId":"count-1","version":0}}"#.to_owned()
            )
        );
        assert_eq!(
            *probe.calls.lock().unwrap(),
            vec![
                "workspace:wh-1/prod-1/2026-09-02".to_owned(),
                "record:count-1".to_owned(),
                "flow:count-1".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn initial_read_guards_match_the_route() {
        let (_probe, addr, server) = serve_initial(Mode::Forward).await;
        let masters = call(addr, get(&format!("{INITIAL}/masters"))).await;
        let record_query = call(addr, get(&format!("{INITIAL}/count-1?warehouseId=wh-1"))).await;
        let flow_query = call(addr, get(&format!("{INITIAL}/count-1/flow?x=1"))).await;
        let bare_bad = call(
            addr,
            get(&format!("{INITIAL}?warehouseId=wh-1&warehouseId=wh-2")),
        )
        .await;
        let bare_unknown = call(addr, get(&format!("{INITIAL}?countId=count-1"))).await;
        let deep = call(addr, get(&format!("{INITIAL}/count-1/flow/extra"))).await;
        server.abort();
        assert_eq!(masters, (404, INITIAL_MISSING_BODY.to_owned()));
        assert_eq!(record_query, (422, SELECTION_BODY.to_owned()));
        assert_eq!(flow_query, (422, FLOW_QUERY_BODY.to_owned()));
        assert_eq!(bare_bad, (422, SELECTION_BODY.to_owned()));
        assert_eq!(bare_unknown, (422, SELECTION_BODY.to_owned()));
        assert_eq!(deep.0, 404);
    }

    #[tokio::test]
    async fn initial_writes_dispatch_with_statuses() {
        let (probe, addr, server) = serve_initial(Mode::Forward).await;
        let create = call(
            addr,
            post(
                INITIAL,
                Some("k-create"),
                ORIGIN,
                r#"{"expectedVersion":0}"#,
            ),
        )
        .await;
        let product = call(
            addr,
            post(
                &format!("{INITIAL}/masters/products"),
                Some("k-product"),
                ORIGIN,
                r#"{"sku":"S1"}"#,
            ),
        )
        .await;
        let assign = call(
            addr,
            post(
                &format!("{INITIAL}/count-1/flow"),
                Some("k-assign"),
                ORIGIN,
                r#"{"stepKey":"draft"}"#,
            ),
        )
        .await;
        let action = call(
            addr,
            post(
                &format!("{INITIAL}/count-1/post"),
                Some("k-action"),
                ORIGIN,
                r#"{"expectedVersion":3}"#,
            ),
        )
        .await;
        server.abort();
        assert_eq!(create.0, 201, "{create:?}");
        assert_eq!(product.0, 201, "{product:?}");
        assert_eq!(assign.0, 200, "{assign:?}");
        assert_eq!(action.0, 200, "{action:?}");
        assert_eq!(
            action.1,
            r#"{"data":{"action":"post","echo":{"expectedVersion":3},"id":"count-1"}}"#
        );
        assert_eq!(
            *probe.calls.lock().unwrap(),
            vec![
                "create:k-create".to_owned(),
                "master:products:k-product".to_owned(),
                "assign:count-1:k-assign".to_owned(),
                "action:count-1:post".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn initial_write_guards_and_unavailable_match_the_route() {
        let (probe, addr, server) = serve_initial(Mode::Unavailable).await;
        let no_key = call(addr, post(INITIAL, None, ORIGIN, "{}")).await;
        let evil = call(addr, post(INITIAL, Some("k1"), EVIL_ORIGIN, "{}")).await;
        let unknown_action = call(
            addr,
            post(
                &format!("{INITIAL}/count-1/update"),
                Some("k1"),
                ORIGIN,
                "{}",
            ),
        )
        .await;
        let masters_flow = call(
            addr,
            post(&format!("{INITIAL}/masters/flow"), Some("k1"), ORIGIN, "{}"),
        )
        .await;
        let malformed = call(addr, post(INITIAL, Some("k1"), ORIGIN, "not-json")).await;
        let create = call(addr, post(INITIAL, Some("k1"), ORIGIN, "{}")).await;
        let action = call(
            addr,
            post(
                &format!("{INITIAL}/count-1/submit"),
                Some("k1"),
                ORIGIN,
                "{}",
            ),
        )
        .await;
        let action_no_key = call(
            addr,
            post(&format!("{INITIAL}/count-1/submit"), None, ORIGIN, "{}"),
        )
        .await;
        server.abort();
        assert_eq!(no_key, (422, KEY_BODY.to_owned()));
        assert_eq!(action_no_key, (422, KEY_BODY.to_owned()));
        assert_eq!(evil.0, 403, "{evil:?}");
        assert_eq!(unknown_action, (404, INITIAL_MISSING_BODY.to_owned()));
        assert_eq!(masters_flow, (404, INITIAL_MISSING_BODY.to_owned()));
        assert_eq!(malformed, (422, INVALID_JSON_BODY.to_owned()));
        assert_eq!(create, (503, COUNT_503_BODY.to_owned()));
        assert_eq!(action, (503, COUNT_503_BODY.to_owned()));
        // Guards and missing-path checks never reached a backend write.
        assert_eq!(
            *probe.calls.lock().unwrap(),
            vec!["create:k1".to_owned(), "action:count-1:submit".to_owned()]
        );
    }

    #[tokio::test]
    async fn posting_reads_and_writes_dispatch_with_statuses() {
        let (probe, addr, server) = serve_posting(Mode::Forward, true).await;
        let profiles = call(addr, get(&format!("{POSTING}/profiles"))).await;
        let existing = call(addr, get(&format!("{POSTING}/existing"))).await;
        let chart = call(
            addr,
            post(
                &format!("{POSTING}/charts"),
                Some("k-chart"),
                ORIGIN,
                r#"{"name":"THB"}"#,
            ),
        )
        .await;
        let confirm = call(
            addr,
            post(
                &format!("{POSTING}/existing/confirm"),
                Some("k-confirm"),
                ORIGIN,
                r#"{"reason":"existing mapping"}"#,
            ),
        )
        .await;
        let key64 = "a".repeat(64);
        let create_body = format!(
            r#"{{"contextKey":"{key64}","input":{{"chartId":"c1","inventoryAccountId":"inv","wipAccountId":"wip","laborAccountId":"labor","overheadAccountId":"overhead","scrapAccountId":"scrap"}}}}"#
        );
        let created = call(
            addr,
            post(
                &format!("{POSTING}/profiles"),
                Some("k-profile"),
                ORIGIN,
                &create_body,
            ),
        )
        .await;
        let review_body = format!(
            r#"{{"contextKey":"{key64}","input":{{"expectedVersion":2,"action":"approve","reason":"Independent review"}}}}"#
        );
        let reviewed = call(
            addr,
            post(
                &format!("{POSTING}/profiles/profile-1/decide"),
                Some("k-review"),
                ORIGIN,
                &review_body,
            ),
        )
        .await;
        // Retained fallback: a create-shaped body on the decide path is
        // forwarded as a review of that path id.
        let fallback = call(
            addr,
            post(
                &format!("{POSTING}/profiles/profile-2/decide"),
                Some("k-fallback"),
                ORIGIN,
                &create_body,
            ),
        )
        .await;
        server.abort();
        assert_eq!(profiles, (200, r#"{"data":{"profiles":[]}}"#.to_owned()));
        assert_eq!(
            existing,
            (200, r#"{"data":{"configured":false}}"#.to_owned())
        );
        assert_eq!(chart.0, 201, "{chart:?}");
        assert_eq!(confirm.0, 201, "{confirm:?}");
        assert_eq!(created.0, 201, "{created:?}");
        assert_eq!(reviewed.0, 200, "{reviewed:?}");
        assert_eq!(fallback.0, 200, "{fallback:?}");
        let reviewed_body: Value = serde_json::from_str(&reviewed.1).unwrap();
        assert_eq!(reviewed_body["data"]["review"], "profile-1");
        assert_eq!(reviewed_body["data"]["input"]["action"], "approve");
        let fallback_body: Value = serde_json::from_str(&fallback.1).unwrap();
        assert_eq!(fallback_body["data"]["review"], "profile-2");
        assert_eq!(fallback_body["data"]["input"]["chartId"], "c1");
        assert_eq!(
            *probe.calls.lock().unwrap(),
            vec![
                "profiles".to_owned(),
                "existing".to_owned(),
                "chart:k-chart".to_owned(),
                "existing-confirm:k-confirm".to_owned(),
                "profile:-:k-profile".to_owned(),
                "profile:profile-1:k-review".to_owned(),
                "profile:profile-2:k-fallback".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn posting_profile_availability_precedes_extraction() {
        let (_probe, addr, server) = serve_posting(Mode::Forward, false).await;
        let invalid_body = r#"{"contextKey":"x","input":{}}"#;
        let result = call(
            addr,
            post(
                &format!("{POSTING}/profiles"),
                Some("k1"),
                ORIGIN,
                invalid_body,
            ),
        )
        .await;
        server.abort();
        assert_eq!(result, (503, PROFILE_503_BODY.to_owned()));
    }

    #[tokio::test]
    async fn posting_write_guards_match_the_route() {
        let (probe, addr, server) = serve_posting(Mode::Unavailable, true).await;
        let no_key = call(addr, post(&format!("{POSTING}/charts"), None, ORIGIN, "{}")).await;
        let evil = call(
            addr,
            post(&format!("{POSTING}/charts"), Some("k1"), EVIL_ORIGIN, "{}"),
        )
        .await;
        let bad_profile = call(
            addr,
            post(
                &format!("{POSTING}/profiles"),
                Some("k1"),
                ORIGIN,
                r#"{"contextKey":"x","input":{}}"#,
            ),
        )
        .await;
        let key64 = "b".repeat(64);
        let good_profile = format!(
            r#"{{"contextKey":"{key64}","input":{{"chartId":"c1","inventoryAccountId":"inv","wipAccountId":"wip","laborAccountId":"labor","overheadAccountId":"overhead","scrapAccountId":"scrap"}}}}"#
        );
        let unconfigured = call(
            addr,
            post(
                &format!("{POSTING}/profiles"),
                Some("k1"),
                ORIGIN,
                &good_profile,
            ),
        )
        .await;
        let chart = call(
            addr,
            post(&format!("{POSTING}/charts"), Some("k1"), ORIGIN, "{}"),
        )
        .await;
        let prerequisites = call(addr, get(&format!("{POSTING}/prerequisites"))).await;
        server.abort();
        assert_eq!(no_key, (422, KEY_BODY.to_owned()));
        assert_eq!(evil.0, 403, "{evil:?}");
        assert_eq!(bad_profile, (422, PROFILE_422_BODY.to_owned()));
        assert_eq!(unconfigured, (503, PROFILE_503_BODY.to_owned()));
        assert_eq!(chart.0, 201, "{chart:?}");
        // prerequisites belongs to the exact native router, never this
        // catch-all slice (the retained TS catch-all 404s it too).
        assert_eq!(prerequisites.0, 404, "{prerequisites:?}");
        assert_eq!(
            *probe.calls.lock().unwrap(),
            vec!["profile:-:k1".to_owned(), "chart:k1".to_owned()]
        );
    }

    #[tokio::test]
    async fn posting_backend_error_propagates_exactly() {
        let (_probe, addr, server) = serve_posting(Mode::Conflict, true).await;
        let chart = call(
            addr,
            post(&format!("{POSTING}/charts"), Some("k1"), ORIGIN, "{}"),
        )
        .await;
        server.abort();
        assert_eq!(
            chart,
            (
                409,
                r#"{"error":{"code":"CONFLICT","message":"Changed. Reload and retry."}}"#
                    .to_owned()
            )
        );
    }

    #[test]
    fn duplicate_targets_and_bad_origins_are_configuration_errors() {
        let initial = || InitialStockTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(InitialProbe::new(Mode::Forward)),
        };
        assert!(initial_stock_router(vec![initial()]).is_ok());
        assert!(initial_stock_router(vec![initial(), initial()]).is_err());
        let posting = || PostingSubtreeTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "http://acme.example.test".into(),
            backend: Arc::new(PostingProbe::new(Mode::Forward, true)),
        };
        assert!(posting_setup_subtree_router(vec![posting()]).is_err());
    }

    #[test]
    fn envelopes_are_exactly_data() {
        assert_eq!(
            InitialStockHttpResponse {
                data: json!({"id": "c1"})
            }
            .value(),
            json!({"data": {"id": "c1"}})
        );
        assert_eq!(
            PostingSubtreeHttpResponse {
                data: json!({"id": "c1"})
            }
            .value(),
            json!({"data": {"id": "c1"}})
        );
    }
}
