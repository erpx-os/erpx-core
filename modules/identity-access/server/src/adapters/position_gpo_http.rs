//! Native Position GPO mapping/delivery HTTP ingress.
//!
//! Transport facts only: registered Host/Holding targets, exact browser origin,
//! bounded JSON commands, strict Idempotency-Key and business-error mapping.
//! Account session, current Work context, IT authority, fresh MFA, the
//! serializable owner unit and the Directory connector stay behind
//! [`PositionGpoHttpBackend`]; the router never mints authority.
use crate::domain::position_gpo::{
    ConfigRetryInput, JobRetryInput, NotRequiredInput, PositionGpoInput, PublishInput, UnmapInput,
    UnmapPublishInput, request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, routing::post, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};
use std::time::{SystemTime, UNIX_EPOCH};

const BODY_LIMIT: usize = 64 * 1024;

pub type PositionGpoHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One reviewed owner command. Read commands carry no Idempotency-Key.
#[derive(Clone, Debug)]
pub enum PositionGpoHttpCommand {
    Overview,
    /// Loopback-only Company-keyed system read (jobs/tests with no browser
    /// session). Only the composition backend's `SystemOverview` arm may
    /// serve it, and it must never reach the write commands below.
    SystemOverview {
        company_id: String,
    },
    Preview {
        input: PositionGpoInput,
    },
    Publish {
        input: PublishInput,
        idempotency_key: String,
    },
    UnmapPreview {
        input: UnmapInput,
    },
    Unmap {
        input: UnmapPublishInput,
        idempotency_key: String,
    },
    NotRequired {
        input: NotRequiredInput,
        idempotency_key: String,
    },
    Retry {
        input: JobRetryInput,
        idempotency_key: String,
    },
    RetryConfig {
        input: ConfigRetryInput,
        idempotency_key: String,
    },
}

pub struct PositionGpoHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: PositionGpoHttpCommand,
}

#[derive(Clone, Debug)]
pub struct PositionGpoHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
}

/// Composition-owned Account session, Work scope, IT authority and owner unit.
pub trait PositionGpoHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: PositionGpoHttpRequest<'a>,
    ) -> PositionGpoHttpFuture<'a, PositionGpoHttpResponse>;
}

pub struct PositionGpoHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PositionGpoHttpBackend>,
}

struct PositionGpoHttpState {
    targets: BTreeMap<(String, String), PositionGpoHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    request_invalid()
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "POSITION_GPO_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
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
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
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
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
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
    state: &'a PositionGpoHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PositionGpoHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}

async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}

fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this Position GPO command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

/// The browser route allows a missing Origin (same-origin navigation) but never
/// a foreign one, matching the previous Node route.
fn origin_allowed(request: &Request, target: &PositionGpoHttpTarget) -> bool {
    match unique_header(request.headers(), header::ORIGIN) {
        Ok(None) => true,
        Ok(Some(origin)) => origin == target.origin,
        Err(_) => false,
    }
}

pub fn position_gpo_http_router(
    targets: Vec<PositionGpoHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/technology/position-gpo",
            get(overview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/preview",
            post(preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/publish",
            post(publish),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/unmap-preview",
            post(unmap_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/unmap",
            post(unmap),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/not-required",
            post(not_required),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/retry",
            post(retry),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/position-gpo/retry-config",
            post(retry_config),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules",
            get(gpo_rules_overview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules/preview",
            post(gpo_rules_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules/publish",
            post(gpo_rules_publish),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules/remove-preview",
            post(gpo_rules_remove_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules/remove",
            post(gpo_rules_remove),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules/not-required",
            post(gpo_rules_not_required),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/gpo-rules/retry-config",
            post(gpo_rules_retry_config),
        )
        .with_state(Arc::new(PositionGpoHttpState {
            targets: configured,
        })))
}

struct PositionGpoSystemState {
    targets: BTreeMap<String, Arc<dyn PositionGpoHttpBackend>>,
    /// Test-profile fallback for unregistered fixture companies (pp
    /// company-route precedent); the backend re-checks the header Company.
    default: Option<Arc<dyn PositionGpoHttpBackend>>,
}

fn system_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "POSITION_GPO_SYSTEM_CONFIGURATION_INVALID",
        "Use exact distinct registered Companies.",
    )
}

async fn system_overview(
    State(state): State<Arc<PositionGpoSystemState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        ensure_no_query(&request)?;
        let target = state
            .targets
            .get(&company_id)
            .cloned()
            .or_else(|| state.default.clone())
            .ok_or_else(missing)?;
        let headers = request.headers().clone();
        target
            .execute(PositionGpoHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: PositionGpoHttpCommand::SystemOverview { company_id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({ "data": reply.data })),
        Err(error) => error_response(error),
    }
}

/// Company-keyed system overview route. No browser Origin/Host/cookie checks:
/// this is reachable only on the private native API (the PDA boundary admits
/// the path only on the loopback listener) and is used by system workers that
/// hold a Company id but no browser session. The backend re-checks the exact
/// Company target and `x-erpx-context-company` header before reading.
pub fn system_position_gpo_http_router(
    pairs: Vec<(String, Arc<dyn PositionGpoHttpBackend>)>,
) -> Result<Router, BusinessError> {
    system_position_gpo_http_router_with_default(pairs, None)
}

pub fn system_position_gpo_http_router_with_default(
    pairs: Vec<(String, Arc<dyn PositionGpoHttpBackend>)>,
    default: Option<Arc<dyn PositionGpoHttpBackend>>,
) -> Result<Router, BusinessError> {
    let mut configured: BTreeMap<String, Arc<dyn PositionGpoHttpBackend>> = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || configured.insert(company, backend).is_some() {
            return Err(system_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/technology/position-gpo",
            get(system_overview),
        )
        .with_state(Arc::new(PositionGpoSystemState {
            targets: configured,
            default,
        })))
}

async fn overview(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match target(&state, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    if let Err(error) = ensure_no_query(&request) {
        return error_response(error);
    }
    let headers = request.headers().clone();
    match target
        .backend
        .execute(PositionGpoHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            command: PositionGpoHttpCommand::Overview,
        })
        .await
    {
        Ok(reply) => bounded(serde_json::json!({ "data": reply.data })),
        Err(error) => error_response(error),
    }
}

async fn preview(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        // Preview is read-only evidence: the TS transport sends no key, so a
        // missing Idempotency-Key must not fail the reviewed preview.
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = PositionGpoInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Preview { input },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn publish(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = PublishInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Publish {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn unmap_preview(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        // Read-only preview: no Idempotency-Key is required (see `preview`).
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = UnmapInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::UnmapPreview { input },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn unmap(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = UnmapPublishInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Unmap {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn not_required(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = NotRequiredInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::NotRequired {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn retry(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = JobRetryInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Retry {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn retry_config(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = ConfigRetryInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::RetryConfig {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

// Landing body for modules/identity-access/server/src/adapters/position_gpo_http.rs
// (r59z09 stripped final: r58y05 draft lines 17-464 verbatim; //! header dropped).
// Append after retry_config (HEAD f5ae59463f EOF :648, blob 1b71a42d840f).
// Requires: import `use std::time::{SystemTime, UNIX_EPOCH};` after HEAD :19 and
// the 7 routes from draft/router-snippet-final.rs after HEAD :297-300.
// Validator is Option A-dual (validator-only); handlers pass acks verbatim.
fn gpo_target_invalid() -> BusinessError {
    BusinessError::invalid(
        "GPO_TARGET_INVALID",
        "GPO rules can only target a Position.",
    )
}

fn gpo_preview_required() -> BusinessError {
    BusinessError::invalid(
        "GPO_PREVIEW_REQUIRED",
        "A reviewed preview token is required.",
    )
}

fn gpo_rule_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GPO_RULE_CHANGED",
        "Reload the current GPO rule before reviewing this change.",
    )
}

/// ECMAScript Number::toString for a JSON number (JS parses JSON as f64, so
/// integers above 2^53 round first; -0 and 0.0 both render as "0").
fn js_number_string(number: &serde_json::Number) -> String {
    let value = number.as_f64().unwrap_or(0.0);
    if value == 0.0 {
        return "0".to_owned();
    }
    let abs = value.abs();
    if abs >= 1e21 || abs < 1e-6 {
        let text = format!("{:e}", value);
        return match text.split_once('e') {
            Some((mantissa, exponent)) if !exponent.starts_with('-') => {
                format!("{mantissa}e+{exponent}")
            }
            _ => text,
        };
    }
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// JS `String(value)` exact for JSON values: arrays join with "," (null
/// elements become empty, nested arrays recurse), objects are "[object Object]".
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => js_number_string(number),
        Value::Array(rows) => rows
            .iter()
            .map(|row| match row {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// JS `String(value ?? '')`: null/absent becomes empty; scalars stringify.
fn js_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(other) => js_string(other),
    }
}

/// JS `String(value)` for `map(String)` sites: null becomes "null".
fn js_value(value: &Value) -> String {
    js_string(value)
}

/// JS truthiness for JSON values: false, 0, -0, "" and null are falsy;
/// every array/object (even empty) is truthy.
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => {
            number.as_f64().map_or(false, |value| value != 0.0)
        }
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn position_of_target(target: Option<&Value>) -> Result<String, BusinessError> {
    let kind = target.and_then(|value| value.get("kind")).and_then(Value::as_str);
    let id = target.and_then(|value| value.get("id")).and_then(Value::as_str);
    match (kind, id) {
        (Some("position"), Some(id)) if !id.is_empty() => Ok(id.to_owned()),
        _ => Err(gpo_target_invalid()),
    }
}

fn rule_position_in(body: &Value) -> Result<String, BusinessError> {
    position_of_target(body.get("target"))
}

fn preview_token_of(body: &Value) -> Result<String, BusinessError> {
    body.get("previewToken")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(gpo_preview_required)
}

fn native_rule_json(body: &Value, position_id: &str) -> Value {
    serde_json::json!({
        "positionId": position_id,
        "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
        "connectionId": body.get("connectionId").cloned().unwrap_or(Value::Null),
        "gpoId": body.get("gpoId").cloned().unwrap_or(Value::Null),
        "userFilterGroupId": body.get("userFilterGroupId").cloned().unwrap_or(Value::Null),
        "computerTargetOuId": body.get("computerTargetOuId").cloned().unwrap_or(Value::Null),
        "reason": body.get("reason").cloned().unwrap_or(Value::Null),
    })
}

fn string_array(value: Option<&Value>) -> Vec<Value> {
    value.and_then(Value::as_array).map_or_else(Vec::new, |rows| {
        rows.iter().map(js_value).map(Value::String).collect()
    })
}

/// TS `projectPreview` (native-position-gpo.ts:373-401), quirk-exact:
/// expiry is synthesized (+600_000 ms), future-inheritance is always false,
/// and remove-preview inputs lack `position`/`changes`, so those fields
/// project empty while token/holders/sharedMappings still flow.
fn project_preview(value: &Value, position_id: &str) -> Value {
    let position = value.get("position").cloned().unwrap_or(Value::Null);
    let positions = match position.get("id") {
        Some(id) if js_truthy(position.get("id")) => serde_json::json!([{
            "id": id.clone(),
            "title": js_text(position.get("title")),
        }]),
        _ => serde_json::json!([]),
    };
    let holders = value
        .get("holders")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |rows| {
            rows.iter()
                .map(|holder| {
                    let account_ids = if js_truthy(holder.get("account_id")) {
                        serde_json::json!([holder.get("account_id").cloned().unwrap()])
                    } else {
                        serde_json::json!([])
                    };
                    serde_json::json!({
                        "personId": js_text(holder.get("person_id")),
                        "engagementId": js_text(holder.get("engagement_id")),
                        "name": js_text(holder.get("name")),
                        "accountIds": account_ids,
                    })
                })
                .collect()
        });
    let changes = value.get("changes");
    let expires_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64 + 600_000)
        .unwrap_or(600_000);
    serde_json::json!({
        "token": js_text(value.get("token")),
        "expiresAt": expires_at,
        "target": { "kind": "position", "id": position_id },
        "targetName": js_text(position.get("title")),
        "positions": positions,
        "holders": holders,
        "changes": {
            "add": string_array(changes.and_then(|v| v.get("membersToAdd"))),
            "remove": string_array(
                changes.and_then(|v| v.get("membersToRemoveFromPreviousGroup")),
            ),
            "retained": string_array(value.get("sharedMappings")),
        },
        "inheritedByFuturePositions": false,
        "endpointStatus": "unconfirmed",
    })
}

/// TS `rulePositionById` (native-position-gpo.ts:427-432): fresh overview,
/// strict id match, then Position-only target check.
async fn resolve_rule_position(
    target: &PositionGpoHttpTarget,
    headers: &HeaderMap,
    body: &Value,
) -> Result<String, BusinessError> {
    let reply = target
        .backend
        .execute(PositionGpoHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            command: PositionGpoHttpCommand::Overview,
        })
        .await?;
    let wanted = body.get("id").and_then(Value::as_str);
    let rule = reply
        .data
        .get("rules")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter().find(|row| {
                wanted.is_some() && row.get("id").and_then(Value::as_str) == wanted
            })
        });
    let Some(rule) = rule else {
        return Err(gpo_rule_changed());
    };
    position_of_target(rule.get("target"))
}

async fn gpo_rules_overview(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    // TS nativeGpoRulesOverview is the identity cast of the position-gpo
    // overview (native-position-gpo.ts:403-405).
    let target = match target(&state, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    if let Err(error) = ensure_no_query(&request) {
        return error_response(error);
    }
    let headers = request.headers().clone();
    match target
        .backend
        .execute(PositionGpoHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            command: PositionGpoHttpCommand::Overview,
        })
        .await
    {
        Ok(reply) => bounded(serde_json::json!({ "data": reply.data })),
        Err(error) => error_response(error),
    }
}

async fn gpo_rules_preview(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        // Read-only preview: no Idempotency-Key (see sibling `preview`).
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let position_id = rule_position_in(&body)?;
        let input = PositionGpoInput::parse(&native_rule_json(&body, &position_id))?;
        let reply = target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Preview { input },
            })
            .await?;
        Ok(PositionGpoHttpResponse {
            data: project_preview(&reply.data, &position_id),
        })
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn gpo_rules_publish(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        // TS order: previewToken type check before target check
        // (native-position-gpo.ts:413-424); token format is re-validated
        // by PublishInput::parse after reshaping.
        let token = preview_token_of(&body)?;
        let position_id = rule_position_in(&body)?;
        let mut json = native_rule_json(&body, &position_id);
        if let Some(object) = json.as_object_mut() {
            object.insert("previewToken".into(), Value::String(token));
        }
        let input = PublishInput::parse(&json)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Publish {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

fn removal_json(body: &Value, position_id: &str, token: Option<String>) -> Value {
    let mut json = serde_json::json!({
        "positionId": position_id,
        "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
        "reason": body.get("reason").cloned().unwrap_or(Value::Null),
    });
    if let (Some(token), Some(object)) = (token, json.as_object_mut()) {
        object.insert("previewToken".into(), Value::String(token));
    }
    json
}

async fn gpo_rules_remove_preview(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        // Read-only preview: no Idempotency-Key (see sibling `preview`).
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let position_id = resolve_rule_position(target, &headers, &body).await?;
        let input = UnmapInput::parse(&removal_json(&body, &position_id, None))?;
        let reply = target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::UnmapPreview { input },
            })
            .await?;
        Ok(PositionGpoHttpResponse {
            data: project_preview(&reply.data, &position_id),
        })
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn gpo_rules_remove(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        // TS order: previewToken check before overview lookup
        // (native-position-gpo.ts:447-460), so a tokenless remove on a
        // stale rule reports GPO_PREVIEW_REQUIRED, not GPO_RULE_CHANGED.
        let token = preview_token_of(&body)?;
        let position_id = resolve_rule_position(target, &headers, &body).await?;
        let input = UnmapPublishInput::parse(&removal_json(&body, &position_id, Some(token)))?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::Unmap {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn gpo_rules_not_required(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        // TS forwards the raw body verbatim (native-position-gpo.ts:474-476);
        // the body is already position-shaped.
        let input = NotRequiredInput::parse(&body)?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::NotRequired {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn gpo_rules_retry_config(
    State(state): State<Arc<PositionGpoHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let position_id = resolve_rule_position(target, &headers, &body).await?;
        let input = ConfigRetryInput::parse(&removal_json(&body, &position_id, None))?;
        target
            .backend
            .execute(PositionGpoHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: PositionGpoHttpCommand::RetryConfig {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}
