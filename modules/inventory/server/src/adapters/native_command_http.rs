//! Native axum command ingress for the Inventory owner-write slice.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    /// Optional workflow-compatible receipt envelope. The kind still selects
    /// the owner statement; these fields carry the caller replay identity so
    /// the ledger is written under the caller Idempotency-Key.
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub authority: Option<Value>,
}

impl NativeCommand {
    /// Whether this command carries any receipt fact.
    pub fn has_envelope(&self) -> bool {
        self.operation.is_some()
            || self.record_id.is_some()
            || self.request_hash.is_some()
            || self.result.is_some()
            || self.authority.is_some()
    }
}

/// Validated caller envelope carried by one native command.
#[derive(Clone, Debug)]
pub struct NativeEnvelope {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

pub fn envelope(command: &NativeCommand) -> Result<NativeEnvelope, BusinessError> {
    let operation = command
        .operation
        .as_deref()
        .filter(|value| !value.is_empty() && value.len() <= 180)
        .filter(|value| {
            value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
        .ok_or_else(invalid)?
        .to_owned();
    let record_id = command
        .record_id
        .as_deref()
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .filter(|value| !value.bytes().any(|byte| byte.is_ascii_control()))
        .ok_or_else(invalid)?
        .to_owned();
    let request_hash = command
        .request_hash
        .as_deref()
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(invalid)?
        .to_owned();
    let result = command.result.clone().ok_or_else(invalid)?;
    if serde_json::to_string(&result)
        .map(|text| text.len() > 64 * 1024)
        .unwrap_or(true)
    {
        return Err(invalid());
    }
    let authority = command.authority.clone().ok_or_else(invalid)?;
    if !authority.is_object()
        || serde_json::to_string(&authority)
            .map(|text| text.len() > 16 * 1024)
            .unwrap_or(true)
    {
        return Err(invalid());
    }
    Ok(NativeEnvelope {
        operation,
        record_id,
        request_hash,
        result,
        authority,
    })
}

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;
pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a str,
}
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;
}
pub struct NativeCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommandHttpBackend>,
}
struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INVENTORY_NATIVE_COMMAND_INVALID",
        "Use one bounded native Inventory command.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn status(k: FailureKind) -> StatusCode {
    match k {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn error_response(e: BusinessError) -> Response {
    (
        status(e.kind),
        Json(serde_json::json!({"error":{"code":e.code,"message":e.message}})),
    )
        .into_response()
}
fn bounded(body: Value) -> Response {
    let mut r = (StatusCode::OK, Json(body)).into_response();
    for (n, v) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        r.headers_mut().insert(n, HeaderValue::from_static(v));
    }
    r
}
fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut v = headers.get_all(name).iter();
    let first = v.next();
    if v.next().is_some() {
        return Err(invalid());
    }
    first.map(|x| x.to_str().map_err(|_| invalid())).transpose()
}
fn valid_origin(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        let (h, _) = match rest.rsplit_once(':') {
            Some((h, _)) => (h, Some(())),
            None => (rest, None),
        };
        !h.is_empty()
            && !h
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCommandHttpTarget, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)?;
    let t = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique(headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(t)
}
fn decode(raw: Value) -> Result<NativeCommand, BusinessError> {
    let c: NativeCommand = serde_json::from_value(raw).map_err(|_| invalid())?;
    if c.kind.is_empty()
        || c.kind.len() > 120
        || c.values.len() > 64
        || !crate::adapters::native_command_sql::supported(&c.kind)
    {
        return Err(invalid());
    }
    if c.has_envelope() {
        envelope(&c)?;
    }
    Ok(c)
}
async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        t.backend
            .execute(NativeCommandHttpRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}
async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.companies.get(&company_id).ok_or_else(missing)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

/// Plan an owner-owned read (or an allow-listed attachment version-step
/// write, resolved only from the separate writes registry) on the caller's
/// already-open unit. No SQL is accepted from the wire: the kind is resolved
/// against the native registries and the exact SQL is returned for the
/// caller to prepare and run. Reads carry no write ledger and never
/// execute here; discrimination is exclusive by registry.
async fn plan_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let statement = crate::adapters::native_command_sql::read_statement(&command.kind)
            .or_else(|| crate::adapters::native_command_sql::write_statement(&command.kind))
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        Ok(serde_json::json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

async fn company_plan_read(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let statement = crate::adapters::native_command_sql::read_statement(&command.kind)
            .or_else(|| crate::adapters::native_command_sql::write_statement(&command.kind))
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        Ok(serde_json::json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

/// Plan a caller-unit command assertion. The owner returns the fixed
/// `command_assertions` INSERT for the guard kind and the caller's key/step;
/// the caller executes it on its already-open unit. No SQL crosses the wire.
async fn plan_guard(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&body).map_err(|_| invalid())?;
        if !command.kind.starts_with("inventory_guard_") {
            return Err(invalid());
        }
        let guard = crate::adapters::native_command_sql::guard_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != guard.bind_count {
            return Err(invalid());
        }
        let step = command
            .operation
            .as_deref()
            .filter(|value| !value.is_empty() && value.len() <= 180)
            .filter(|value| {
                value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            })
            .ok_or_else(invalid)?;
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            guard.condition
        );
        let mut values = Vec::with_capacity(command.values.len() + 2);
        values.push(Value::String(key.as_str().to_owned()));
        values.push(Value::String(step.to_owned()));
        values.extend(command.values.iter().cloned());
        Ok(serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

/// Plan a fixed caller-unit lock. The owner returns the registered statement
/// and the caller executes it on its already-open unit, preserving the caller's
/// transaction and lock order.
async fn plan_lock(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&body).map_err(|_| invalid())?;
        if !command.kind.starts_with("inventory_lock_") {
            return Err(invalid());
        }
        let lock = crate::adapters::native_command_sql::lock_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        Ok(serde_json::json!({
            "statements": [{ "sql": lock.sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

pub fn native_company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    let pairs = companies
        .into_iter()
        .map(|c| (c, backend.clone()))
        .collect::<BTreeMap<_, _>>();
    if pairs.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use at least one Company target.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/inventory/native-command",
            post(company_write),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/command-plan",
            post(company_plan_read),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: pairs,
        })))
}

pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut cfg = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || !valid_slug(&t.holding_slug)
            || !valid_origin(&t.origin)
            || cfg
                .insert((t.host.clone(), t.holding_slug.clone()), t)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if cfg.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/native-command",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/guard-plan",
            post(plan_guard),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(AppState {
            targets: cfg,
            companies: BTreeMap::new(),
        })))
}
