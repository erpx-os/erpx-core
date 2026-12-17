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

// ---------------------------------------------------------------------------
// Organization-workspace `gpo-rules` wire contract. The retained TS
// transport translated this contract onto the native Position GPO commands;
// these routes own that translation natively so the catch-all can be
// deleted. Payloads and errors mirror the TS projection exactly.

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

fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        number => number.to_string(),
    }
}

fn rule_position_in(body: &Value) -> Result<String, BusinessError> {
    let target = body.get("target");
    let kind = target.and_then(|value| value.get("kind")).and_then(Value::as_str);
    let id = target.and_then(|value| value.get("id")).and_then(Value::as_str);
    match (kind, id) {
        (Some("position"), Some(id)) if !id.is_empty() => Ok(id.to_owned()),
        _ => Err(gpo_target_invalid()),
    }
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

fn project_preview(value: &Value, position_id: &str) -> Value {
    let position = value.get("position").cloned().unwrap_or(Value::Null);
    let position_id_value = position.get("id").and_then(Value::as_str);
    let position_title = position
        .get("title")
        .map(js_string)
        .unwrap_or_default();
    let holders = value
        .get("holders")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|holder| {
                    let account = holder.get("account_id").and_then(Value::as_str);
                    serde_json::json!({
                        "personId": holder.get("person_id").map(js_string).unwrap_or_default(),
                        "engagementId": holder.get("engagement_id").map(js_string).unwrap_or_default(),
                        "name": holder.get("name").map(js_string).unwrap_or_default(),
                        "accountIds": match account {
                            Some(account) if !account.is_empty() => serde_json::json!([account]),
                            _ => serde_json::json!([]),
                        },
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let changes = value.get("changes").cloned().unwrap_or(Value::Null);
    let list = |key: &str, source: &Value| {
        source
            .get(key)
            .and_then(Value::as_array)
            .map(|rows| rows.iter().map(js_string).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0);
    let positions = match position_id_value {
        Some(id) if !id.is_empty() => {
            serde_json::json!([{"id": id, "title": position_title.clone()}])
        }
        _ => serde_json::json!([]),
    };
    serde_json::json!({
        "token": value.get("token").map(js_string).unwrap_or_default(),
        "expiresAt": now_ms + 600_000,
        "target": {"kind": "position", "id": position_id},
        "targetName": position_title,
        "positions": positions,
        "holders": holders,
        "changes": {
            "add": list("membersToAdd", &changes),
            "remove": list("membersToRemoveFromPreviousGroup", &changes),
            "retained": list("sharedMappings", value),
        },
        "inheritedByFuturePositions": false,
        "endpointStatus": "unconfirmed",
    })
}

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
    let rules = reply
        .data
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rule = wanted
        .and_then(|id| rules.iter().find(|candidate| candidate.get("id").and_then(Value::as_str) == Some(id)));
    let rule = rule.ok_or_else(gpo_rule_changed)?;
    rule_position_in(rule)
}

async fn gpo_rules_overview(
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
        // Read-only preview: no Idempotency-Key is required (see `preview`).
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
        let token = body
            .get("previewToken")
            .and_then(Value::as_str)
            .ok_or_else(gpo_preview_required)?
            .to_owned();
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
        // Read-only preview: no Idempotency-Key is required (see `preview`).
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let position_id = resolve_rule_position(target, &headers, &body).await?;
        let json = serde_json::json!({
            "positionId": position_id,
            "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
            "reason": body.get("reason").cloned().unwrap_or(Value::Null),
        });
        let input = UnmapInput::parse(&json)?;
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
        let token = body
            .get("previewToken")
            .and_then(Value::as_str)
            .ok_or_else(gpo_preview_required)?
            .to_owned();
        let position_id = resolve_rule_position(target, &headers, &body).await?;
        let json = serde_json::json!({
            "positionId": position_id,
            "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
            "reason": body.get("reason").cloned().unwrap_or(Value::Null),
            "previewToken": token,
        });
        let input = UnmapPublishInput::parse(&json)?;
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
        let json = serde_json::json!({
            "positionId": position_id,
            "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
            "reason": body.get("reason").cloned().unwrap_or(Value::Null),
        });
        let input = ConfigRetryInput::parse(&json)?;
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
