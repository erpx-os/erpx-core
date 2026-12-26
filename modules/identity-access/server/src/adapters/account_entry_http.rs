//! Native Account entry HTTP ingress for the product-owned account routes:
//! `POST /api/v1/join`, `GET|POST /api/v1/account/quick-access/{area}`,
//! `GET|POST /api/v1/account/iam/{...path}`,
//! `GET /api/v1/account/work-context` and
//! `GET|POST /api/v1/front-access/quick-access`.
//!
//! Transport facts only, mirroring the retained TypeScript route files in
//! `products/account/ui/src/routes/api/v1/...` and
//! `platform/workplace/src/routes/api/v1/...`: registered Host targets,
//! origin guards, bounded bodies, strict command-body shapes and the exact
//! error codes/messages those routes emit. Session resolution, verified
//! email, Holding binding, workspace/work-role scope, the session
//! preference transaction and every owner unit stay behind the per-family
//! backend traits; this router never mints an actor. Composition mounts
//! these routers and binds the real backends (lead integration).
use crate::adapters::native_r3_quick_access_ports::{
    AccountQuickAccessArea, parse_account_quick_access_area, safe_return_path,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::any, routing::get, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use url::Url;

pub type AccountEntryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

const JOIN_BODY_LIMIT: usize = 24_000;
const COMMAND_BODY_LIMIT: usize = 192_000;
const AUTH_BODY_LIMIT: usize = 256 * 1024;
const KEY_BODY_LIMIT: usize = 180;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn internal_error() -> BusinessError {
    BusinessError::invalid("INTERNAL_ERROR", "The request could not be completed.")
}

fn status(kind: FailureKind, code: &str) -> StatusCode {
    // Public-boundary codes the retained TypeScript handlers emitted
    // directly with their own HTTP status (same pattern as the profile
    // and L15 preference command routers).
    match code {
        "INPUT_TOO_LARGE" | "REQUEST_BODY_TOO_LARGE" => return StatusCode::PAYLOAD_TOO_LARGE,
        // The native MFA owner (`account_security_http::failed`) maps
        // these two codes ahead of the kind fallback; the IAM backend
        // surfaces them through this router on the same terms.
        "JSON_CONTENT_TYPE_REQUIRED" => return StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "IAM_RATE_LIMIT" => return StatusCode::TOO_MANY_REQUESTS,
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(validation_failed("Duplicate header."));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| validation_failed("Invalid header value."))
        })
        .transpose()
}

fn valid_command_key(key: &str) -> bool {
    // `serviceCommandBody`: /^[a-zA-Z0-9:_.-]{8,180}$/
    (8..=KEY_BODY_LIMIT).contains(&key.chars().count())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn valid_port(digits: &str) -> bool {
    !digits.is_empty()
        && digits.chars().count() <= 5
        && digits.bytes().all(|b| b.is_ascii_digit())
        && digits.parse::<u16>().is_ok_and(|value| value > 0)
}

fn registered_origin_ok(origin: &str, host: &str) -> bool {
    if host.is_empty()
        || host
            .bytes()
            .any(|b| matches!(b, b'/' | b' ' | b'?' | b'#' | b'@'))
    {
        return false;
    }
    let Some(rest) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    if let Some((name, port)) = host.split_once(':') {
        return !name.is_empty() && !port.contains(':') && valid_port(port) && rest == host;
    }
    if rest == host {
        return true;
    }
    rest.strip_prefix(host)
        .is_some_and(|port| port.strip_prefix(':').is_some_and(valid_port))
}

fn query_pairs(request: &Request) -> Result<Vec<(String, String)>, BusinessError> {
    let query = request.uri().query().unwrap_or_default();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut pairs = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = match part.split_once('=') {
            Some((k, v)) => (percent_decode(k)?, percent_decode(v)?),
            None => (percent_decode(part)?, String::new()),
        };
        pairs.push((key, value));
    }
    Ok(pairs)
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(validation_failed("Invalid query encoding."));
                }
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .map_err(|_| validation_failed("Invalid query encoding."))?;
                let byte = u8::from_str_radix(hex, 16)
                    .map_err(|_| validation_failed("Invalid query encoding."))?;
                out.push(byte);
                index += 3;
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
    String::from_utf8(out).map_err(|_| validation_failed("Invalid query encoding."))
}

/// `URLSearchParams.get`: the first occurrence wins.
fn first_query<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn received_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn expected_object(value: &Value) -> Result<&Map<String, Value>, BusinessError> {
    match value {
        Value::Object(map) => Ok(map),
        other => Err(validation_failed(match received_type(other) {
            "null" => "Expected object, received null.",
            "boolean" => "Expected object, received boolean.",
            "number" => "Expected object, received number.",
            "string" => "Expected object, received string.",
            "array" => "Expected object, received array.",
            _ => "Expected object, received object.",
        })),
    }
}

fn required_string(
    map: &Map<String, Value>,
    key: &str,
    minimum: usize,
    maximum: Option<usize>,
) -> Result<String, BusinessError> {
    let Some(value) = map.get(key) else {
        return Err(validation_failed("Required"));
    };
    let Value::String(text) = value else {
        return Err(validation_failed(match received_type(value) {
            "null" => "Expected string, received null.",
            "boolean" => "Expected string, received boolean.",
            "number" => "Expected string, received number.",
            "array" => "Expected string, received array.",
            _ => "Expected string, received object.",
        }));
    };
    let length = utf16_len(text);
    if length < minimum {
        return Err(validation_failed(
            "String must contain at least 1 character(s)",
        ));
    }
    if let Some(maximum) = maximum
        && length > maximum {
            return Err(validation_failed(match maximum {
                50 => "String must contain at most 50 character(s)",
                128 => "String must contain at most 128 character(s)",
                200 => "String must contain at most 200 character(s)",
                2000 => "String must contain at most 2000 character(s)",
                _ => "String must contain at most 2000 character(s)",
            }));
        }
    Ok(text.clone())
}

fn required_version(map: &Map<String, Value>) -> Result<i64, BusinessError> {
    let Some(value) = map.get("expectedVersion") else {
        return Err(validation_failed("Required"));
    };
    let Some(number) = value.as_number() else {
        return Err(validation_failed(match received_type(value) {
            "null" => "Expected number, received null.",
            "boolean" => "Expected number, received boolean.",
            "string" => "Expected number, received string.",
            "array" => "Expected number, received array.",
            _ => "Expected number, received object.",
        }));
    };
    if number.is_f64() && number.as_f64().is_some_and(|f| f.fract() != 0.0) {
        return Err(validation_failed("Expected integer, received float"));
    }
    let Some(version) = number.as_i64() else {
        return Err(validation_failed("Expected integer, received float"));
    };
    if version < 0 {
        return Err(validation_failed(
            "Number must be greater than or equal to 0",
        ));
    }
    Ok(version)
}

/// The shared picker shape: `pinnedIds` is required and nullable, at most
/// six strings of 1..200 UTF-16 units. The account quick-access schema
/// also requires uniqueness; the Front schema does not.
fn required_pinned_ids(
    map: &Map<String, Value>,
    unique: bool,
) -> Result<Option<Vec<String>>, BusinessError> {
    let Some(value) = map.get("pinnedIds") else {
        return Err(validation_failed("Required"));
    };
    if value.is_null() {
        return Ok(None);
    }
    let Value::Array(items) = value else {
        return Err(validation_failed(match received_type(value) {
            "boolean" => "Expected array, received boolean.",
            "number" => "Expected array, received number.",
            "string" => "Expected array, received string.",
            _ => "Expected array, received object.",
        }));
    };
    if items.len() > 6 {
        return Err(validation_failed("Array must contain at most 6 element(s)"));
    }
    let mut ids: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(text) = item else {
            return Err(validation_failed(match received_type(item) {
                "null" => "Expected string, received null.",
                "boolean" => "Expected string, received boolean.",
                "number" => "Expected string, received number.",
                "array" => "Expected string, received array.",
                _ => "Expected string, received object.",
            }));
        };
        let length = utf16_len(text);
        if length == 0 {
            return Err(validation_failed(
                "String must contain at least 1 character(s)",
            ));
        }
        if length > 200 {
            return Err(validation_failed(
                "String must contain at most 200 character(s)",
            ));
        }
        if unique && ids.iter().any(|id| id == text) {
            return Err(validation_failed("Choose each shortcut once."));
        }
        ids.push(text.clone());
    }
    Ok(Some(ids))
}

fn respond_data(data: Value, cache_control: Option<&'static str>) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
    if let Some(value) = cache_control {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    }
    response
}

fn respond_result(
    result: Result<Value, BusinessError>,
    cache_control: Option<&'static str>,
) -> Response {
    match result {
        Ok(data) => respond_data(data, cache_control),
        Err(error) => error_response(error),
    }
}

// ---------------------------------------------------------------------------
// POST /api/v1/join
// ---------------------------------------------------------------------------

/// Verified-email check, Holding binding and member acceptance stay with
/// the composition backend (manage-erpx `acceptMember` unit).
pub trait AccountJoinBackend: Send + Sync {
    fn execute<'a>(&'a self, request: AccountJoinRequest<'a>) -> AccountEntryFuture<'a, Value>;
}

pub struct AccountJoinRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub holding: String,
    pub token: String,
}

pub struct AccountJoinTarget {
    pub host: String,
    pub origin: String,
    pub backend: Arc<dyn AccountJoinBackend>,
}

struct AccountJoinState {
    targets: BTreeMap<String, AccountJoinTarget>,
}

fn join_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_JOIN_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Account Host targets.",
    )
}

async fn join_handler(State(state): State<Arc<AccountJoinState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state.targets.get(host).ok_or_else(missing)?;
        // `betaBody`: a supplied Origin must match the public origin; a
        // missing Origin is allowed. The 24,000-byte bound precedes the
        // JSON parse, which precedes the session/verified checks.
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?
            && origin != target.origin
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let body = to_bytes(request.into_body(), JOIN_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("INPUT_TOO_LARGE", "Please shorten your request.")
            })?;
        let value: Value = serde_json::from_slice(&body)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let map = expected_object(&value)?;
        let holding = required_string(map, "holding", 0, Some(50))?;
        let token = required_string(map, "token", 0, None)?;
        if utf16_len(&token) != 64 {
            return Err(validation_failed(
                "String must contain exactly 64 character(s)",
            ));
        }
        let host = host.to_owned();
        target
            .backend
            .execute(AccountJoinRequest {
                host: &host,
                headers: &headers,
                holding,
                token,
            })
            .await
    }
    .await;
    // The retained route sets no cache header on success.
    respond_result(result, None)
}

/// Build the join router over exact distinct registered Account targets.
pub fn account_join_router(targets: Vec<AccountJoinTarget>) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(join_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route("/api/v1/join", post(join_handler))
        .with_state(Arc::new(AccountJoinState { targets: map })))
}

// ---------------------------------------------------------------------------
// GET|POST /api/v1/account/quick-access/{area}
// ---------------------------------------------------------------------------

/// Session, workspace choices, work-role options and the native session
/// preference transaction stay with the composition backend. The backend
/// contract preserves the retained order: session, host, then the
/// work-role `from` scope (already validated here for shape).
pub trait AccountQuickAccessBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: AccountQuickAccessRequest<'a>,
    ) -> AccountEntryFuture<'a, Value>;
}

pub struct AccountQuickAccessRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: AccountQuickAccessCommand,
}

#[derive(Clone, Debug)]
pub enum AccountQuickAccessCommand {
    Read {
        area: AccountQuickAccessArea,
        from: Option<String>,
    },
    Save {
        area: AccountQuickAccessArea,
        pinned_ids: Option<Vec<String>>,
        expected_version: i64,
        idempotency_key: String,
        from: Option<String>,
    },
}

pub struct AccountQuickAccessTarget {
    pub host: String,
    pub origin: String,
    pub backend: Arc<dyn AccountQuickAccessBackend>,
}

struct AccountQuickAccessState {
    targets: BTreeMap<String, AccountQuickAccessTarget>,
}

fn quick_access_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_QUICK_ACCESS_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Account Host targets.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

/// The retained route's work-role guard: the safe return path must name a
/// current Holding workspace, else the exact 422 below. Other areas never
/// read `from`.
fn validate_work_role_from(
    area: AccountQuickAccessArea,
    from: Option<&str>,
) -> Result<(), BusinessError> {
    if area != AccountQuickAccessArea::WorkRole {
        return Ok(());
    }
    let invalid = || validation_failed("Select a current workspace to save your shortcuts.");
    let Some(return_path) = safe_return_path(from) else {
        return Err(invalid());
    };
    let pathname = return_path.split(['?', '#']).next().unwrap_or(&return_path);
    let parts: Vec<&str> = pathname
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if parts.first() != Some(&"holdings") || parts.get(1).is_none_or(|slug| slug.is_empty()) {
        return Err(invalid());
    }
    Ok(())
}

async fn quick_access_read(
    State(state): State<Arc<AccountQuickAccessState>>,
    Path(area): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let area = parse_account_quick_access_area(&area)?;
        let pairs = query_pairs(&request)?;
        let from = first_query(&pairs, "from").map(str::to_owned);
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state.targets.get(host).ok_or_else(missing)?;
        validate_work_role_from(area, from.as_deref())?;
        let host = host.to_owned();
        target
            .backend
            .execute(AccountQuickAccessRequest {
                host: &host,
                headers: &headers,
                command: AccountQuickAccessCommand::Read { area, from },
            })
            .await
    }
    .await;
    respond_result(result, Some("private, no-store"))
}

async fn quick_access_save(
    State(state): State<Arc<AccountQuickAccessState>>,
    Path(area): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let area = parse_account_quick_access_area(&area)?;
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state.targets.get(host).ok_or_else(missing)?;
        // `serviceCommandBody`, in retained order: supplied-Origin guard,
        // key format, bounded body, JSON syntax, then the strict schema.
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?
            && origin != target.origin
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = match unique_header(&headers, HeaderName::from_static("idempotency-key"))? {
            Some(value) if valid_command_key(value) => value.to_owned(),
            _ => return Err(key_required()),
        };
        let pairs = query_pairs(&request)?;
        let from = first_query(&pairs, "from").map(str::to_owned);
        let body = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
            })?;
        let value: Value = serde_json::from_slice(&body)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide valid JSON."))?;
        let map = expected_object(&value)?;
        let pinned_ids = required_pinned_ids(map, true)?;
        let expected_version = required_version(map)?;
        if map
            .keys()
            .any(|key| key != "pinnedIds" && key != "expectedVersion")
        {
            return Err(validation_failed("Unrecognized key(s) in object."));
        }
        validate_work_role_from(area, from.as_deref())?;
        let host = host.to_owned();
        target
            .backend
            .execute(AccountQuickAccessRequest {
                host: &host,
                headers: &headers,
                command: AccountQuickAccessCommand::Save {
                    area,
                    pinned_ids,
                    expected_version,
                    idempotency_key: key,
                    from,
                },
            })
            .await
    }
    .await;
    respond_result(result, Some("private, no-store"))
}

/// Build the account quick-access router over exact distinct targets.
pub fn account_quick_access_router(
    targets: Vec<AccountQuickAccessTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(quick_access_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/account/quick-access/{area}",
            get(quick_access_read).post(quick_access_save),
        )
        .with_state(Arc::new(AccountQuickAccessState { targets: map })))
}

// ---------------------------------------------------------------------------
// GET|POST /api/v1/account/iam/{...path}
// ---------------------------------------------------------------------------

/// Session resolution, the Account security seed, the session-family
/// revoke transaction and the emergency-access units stay with the
/// composition backend. `MfaForward` returns the native MFA envelope
/// unchanged (the retained passthrough); every other command returns
/// the inner `data` payload.
pub trait AccountIamBackend: Send + Sync {
    fn execute<'a>(&'a self, request: AccountIamRequest<'a>) -> AccountEntryFuture<'a, Value>;
}

pub struct AccountIamRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: AccountIamCommand,
}

#[derive(Clone, Debug)]
pub enum AccountIamCommand {
    /// `mfa/enroll` / `mfa/verify` passthrough with the raw body. Only
    /// POST reaches the backend; other methods keep the native owner's
    /// empty 405 (see the handlers).
    MfaForward {
        path: String,
        body: Vec<u8>,
    },
    EmergencyActive,
    /// GET default on the Account audience: MFA flag, session list and
    /// the current session id.
    SecuritySeed,
    EmergencyActivate {
        input: Value,
        idempotency_key: String,
    },
    EmergencyRevoke {
        input: Value,
        idempotency_key: String,
    },
    SessionsRevoke {
        id: String,
    },
}

pub struct AccountIamTarget {
    pub host: String,
    pub origin: String,
    /// `productHostForHost(host) === "account"` in the retained route.
    pub account_audience: bool,
    pub backend: Arc<dyn AccountIamBackend>,
}

struct AccountIamState {
    targets: BTreeMap<String, AccountIamTarget>,
}

fn iam_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_IAM_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Host targets.",
    )
}

fn iam_target<'a>(
    state: &'a AccountIamState,
    headers: &HeaderMap,
) -> Result<(&'a AccountIamTarget, String), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state.targets.get(host).ok_or_else(missing)?;
    Ok((target, host.to_owned()))
}

/// The retained `sameOrigin` guard: a supplied Origin must match the
/// public origin, with this route's own message. Session resolution
/// stays with the backend, after this guard.
fn iam_same_origin(target: &AccountIamTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the ERPX application to submit this request.",
        ));
    }
    Ok(())
}

fn iam_idempotency_key(headers: &HeaderMap) -> String {
    // `request.headers.get("Idempotency-Key") ?? ""`: the owner validates
    // the value; the route only defaults a missing header to empty.
    headers
        .get(HeaderName::from_static("idempotency-key"))
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

async fn iam_handle(
    state: &AccountIamState,
    is_post: bool,
    segments: Vec<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let joined = segments.join("/");
    // MFA passthrough first: no same-origin guard and no session check
    // in the route; the native MFA owner authenticates and validates.
    if joined == "mfa/enroll" || joined == "mfa/verify" {
        if !is_post {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }
        let target_check = iam_target(state, &headers);
        return match target_check {
            Err(error) => error_response(error),
            Ok((target, host)) => {
                let body = match to_bytes(request.into_body(), AUTH_BODY_LIMIT).await {
                    Ok(body) => body,
                    Err(_) => {
                        return error_response(BusinessError::invalid(
                            "REQUEST_BODY_TOO_LARGE",
                            "The Account security request is too large.",
                        ));
                    }
                };
                let result = target
                    .backend
                    .execute(AccountIamRequest {
                        host: &host,
                        headers: &headers,
                        command: AccountIamCommand::MfaForward {
                            path: joined,
                            body: body.to_vec(),
                        },
                    })
                    .await;
                match result {
                    Ok(envelope) => (StatusCode::OK, Json(envelope)).into_response(),
                    Err(error) => error_response(error),
                }
            }
        };
    }
    if !is_post {
        let result = async move {
            let (target, host) = iam_target(state, &headers)?;
            iam_same_origin(target, &headers)?;
            if joined == "emergency/active" {
                return target
                    .backend
                    .execute(AccountIamRequest {
                        host: &host,
                        headers: &headers,
                        command: AccountIamCommand::EmergencyActive,
                    })
                    .await;
            }
            if !target.account_audience {
                return Err(missing());
            }
            target
                .backend
                .execute(AccountIamRequest {
                    host: &host,
                    headers: &headers,
                    command: AccountIamCommand::SecuritySeed,
                })
                .await
        }
        .await;
        return respond_result(result, Some("no-store"));
    }
    let result = async move {
        let (target, host) = iam_target(state, &headers)?;
        iam_same_origin(target, &headers)?;
        // The retained handler parses the JSON body before dispatch;
        // a syntax failure surfaces through the generic 500 mapping.
        let body = to_bytes(request.into_body(), AUTH_BODY_LIMIT)
            .await
            .map_err(|_| internal_error())?;
        let input: Value = serde_json::from_slice(&body).map_err(|_| internal_error())?;
        let key = iam_idempotency_key(&headers);
        let command = match joined.as_str() {
            "emergency/activate" => AccountIamCommand::EmergencyActivate {
                input,
                idempotency_key: key,
            },
            "emergency/revoke" => AccountIamCommand::EmergencyRevoke {
                input,
                idempotency_key: key,
            },
            "sessions/revoke" => {
                let map = expected_object(&input)?;
                let id = required_string(map, "id", 1, None)?;
                if !target.account_audience {
                    return Err(missing());
                }
                AccountIamCommand::SessionsRevoke { id }
            }
            _ => {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Account action not found.",
                ));
            }
        };
        target
            .backend
            .execute(AccountIamRequest {
                host: &host,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    respond_result(result, None)
}

async fn iam_get_root(State(state): State<Arc<AccountIamState>>, request: Request) -> Response {
    iam_handle(&state, false, Vec::new(), request).await
}

async fn iam_post_root(State(state): State<Arc<AccountIamState>>, request: Request) -> Response {
    iam_handle(&state, true, Vec::new(), request).await
}

async fn iam_get_path(
    State(state): State<Arc<AccountIamState>>,
    Path(path): Path<String>,
    request: Request,
) -> Response {
    let segments = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    iam_handle(&state, false, segments, request).await
}

async fn iam_post_path(
    State(state): State<Arc<AccountIamState>>,
    Path(path): Path<String>,
    request: Request,
) -> Response {
    let segments = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    iam_handle(&state, true, segments, request).await
}

/// Build the Account IAM catch-all router over exact distinct targets.
/// The MFA passthrough, emergency branches, Account-audience seed and
/// session revoke dispatch mirror the retained catch-all handler.
pub fn account_iam_router(targets: Vec<AccountIamTarget>) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(iam_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route("/api/v1/account/iam", get(iam_get_root).post(iam_post_root))
        .route(
            "/api/v1/account/iam/{*path}",
            get(iam_get_path).post(iam_post_path),
        )
        .with_state(Arc::new(AccountIamState { targets: map })))
}

// ---------------------------------------------------------------------------
// GET /api/v1/account/work-context
// ---------------------------------------------------------------------------

/// The work-context application (session, workspace choices, platform
/// context, account access and work selection) stays with the
/// composition backend. The backend resolves the Holding id for the
/// company cookie, or returns `cookie: None` when the Holding is
/// inactive/removed (the retained route swallows only that case).
pub trait AccountWorkContextBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: AccountWorkContextRequest<'a>,
    ) -> AccountEntryFuture<'a, AccountWorkContextResponse>;
}

pub struct AccountWorkContextRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub from: String,
    pub company_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AccountWorkContextResponse {
    pub data: Value,
    pub cookie: Option<WorkContextCookie>,
}

#[derive(Clone, Debug)]
pub struct WorkContextCookie {
    pub holding_id: String,
    pub company_id: String,
}

pub struct AccountWorkContextTarget {
    pub host: String,
    pub origin: String,
    pub backend: Arc<dyn AccountWorkContextBackend>,
}

struct AccountWorkContextState {
    targets: BTreeMap<String, AccountWorkContextTarget>,
}

fn work_context_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_WORK_CONTEXT_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Host targets.",
    )
}

fn query_string(
    value: Option<&str>,
    minimum: usize,
    maximum: usize,
    required: bool,
) -> Result<Option<String>, BusinessError> {
    let Some(text) = value else {
        if required {
            return Err(validation_failed("Required"));
        }
        return Ok(None);
    };
    let length = utf16_len(text);
    if length < minimum {
        return Err(validation_failed(
            "String must contain at least 1 character(s)",
        ));
    }
    if length > maximum {
        return Err(validation_failed(match maximum {
            128 => "String must contain at most 128 character(s)",
            _ => "String must contain at most 2000 character(s)",
        }));
    }
    Ok(Some(text.to_owned()))
}

async fn work_context_handler(
    State(state): State<Arc<AccountWorkContextState>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state.targets.get(host).ok_or_else(missing)?;
        let pairs = query_pairs(&request)?;
        let from = query_string(first_query(&pairs, "from"), 1, 2000, true)?
            .ok_or_else(|| validation_failed("Required"))?;
        let company_id = query_string(first_query(&pairs, "companyId"), 1, 128, false)?;
        let secure = target.origin.starts_with("https://");
        let host = host.to_owned();
        let outcome = target
            .backend
            .execute(AccountWorkContextRequest {
                host: &host,
                headers: &headers,
                from,
                company_id,
            })
            .await?;
        Ok::<_, BusinessError>((outcome, secure))
    }
    .await;
    match result {
        Ok((outcome, secure)) => {
            let mut response = respond_data(outcome.data, Some("private, no-store"));
            if let Some(cookie) = outcome.cookie {
                let secure_part = if secure { " Secure;" } else { "" };
                if let Ok(value) = HeaderValue::from_str(&format!(
                    "erpx_company_{}={}; HttpOnly; SameSite=Lax;{secure_part} Path=/; Max-Age=31536000; Priority=High",
                    cookie.holding_id, cookie.company_id
                )) {
                    response.headers_mut().insert(header::SET_COOKIE, value);
                }
            }
            response
        }
        Err(error) => error_response(error),
    }
}

/// Build the work-context router over exact distinct targets. The
/// company cookie `Secure` flag follows the registered target origin
/// scheme (see the handler note in the lane report).
pub fn account_work_context_router(
    targets: Vec<AccountWorkContextTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(work_context_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route("/api/v1/account/work-context", get(work_context_handler))
        .with_state(Arc::new(AccountWorkContextState { targets: map })))
}

// ---------------------------------------------------------------------------
// GET|POST /api/v1/front-access/quick-access
// ---------------------------------------------------------------------------

/// The two Front apps accepted by the retained route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrontQuickAccessApp {
    Pms,
    Pos,
}

impl FrontQuickAccessApp {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pms => "pms",
            Self::Pos => "pos",
        }
    }
}

/// Session, Front company choices and the native session preference
/// transaction stay with the composition backend. The backend contract
/// preserves the retained order: session before the key/body change,
/// and the available-ids scope only for a non-empty pin list.
pub trait FrontQuickAccessBackend: Send + Sync {
    fn execute<'a>(&'a self, request: FrontQuickAccessRequest<'a>)
    -> AccountEntryFuture<'a, Value>;
}

pub struct FrontQuickAccessRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: FrontQuickAccessCommand,
}

#[derive(Clone, Debug)]
pub enum FrontQuickAccessCommand {
    Read {
        app: FrontQuickAccessApp,
    },
    Save {
        app: FrontQuickAccessApp,
        pinned_ids: Option<Vec<String>>,
        expected_version: i64,
        idempotency_key: String,
    },
}

pub struct FrontQuickAccessTarget {
    pub host: String,
    pub origin: String,
    pub app: FrontQuickAccessApp,
    pub backend: Arc<dyn FrontQuickAccessBackend>,
}

struct FrontQuickAccessState {
    targets: BTreeMap<String, FrontQuickAccessTarget>,
}

fn front_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FRONT_QUICK_ACCESS_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Front Host targets.",
    )
}

fn front_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "This Front picker is unavailable.",
    )
}

fn front_target<'a>(
    state: &'a FrontQuickAccessState,
    headers: &HeaderMap,
) -> Result<&'a FrontQuickAccessTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(front_unavailable)?;
    state.targets.get(host).ok_or_else(front_unavailable)
}

async fn front_read(State(state): State<Arc<FrontQuickAccessState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = front_target(&state, &headers)?;
        let host = unique_header(&headers, header::HOST)?
            .unwrap_or_default()
            .to_owned();
        target
            .backend
            .execute(FrontQuickAccessRequest {
                host: &host,
                headers: &headers,
                command: FrontQuickAccessCommand::Read { app: target.app },
            })
            .await
    }
    .await;
    respond_result(result, Some("private, no-store"))
}

async fn front_save(State(state): State<Arc<FrontQuickAccessState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = front_target(&state, &headers)?;
        // The retained POST requires the exact public origin; a missing
        // Origin fails here too (unlike the supplied-only guards above).
        if unique_header(&headers, header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = match unique_header(&headers, HeaderName::from_static("idempotency-key"))? {
            Some(value) if !value.is_empty() => value.to_owned(),
            _ => {
                return Err(BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "An Idempotency-Key is required.",
                ));
            }
        };
        let body = to_bytes(request.into_body(), AUTH_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
            })?;
        let value: Value = serde_json::from_slice(&body).map_err(|_| internal_error())?;
        let map = expected_object(&value)?;
        let pinned_ids = required_pinned_ids(map, false)?;
        let expected_version = required_version(map)?;
        let host = unique_header(&headers, header::HOST)?
            .unwrap_or_default()
            .to_owned();
        target
            .backend
            .execute(FrontQuickAccessRequest {
                host: &host,
                headers: &headers,
                command: FrontQuickAccessCommand::Save {
                    app: target.app,
                    pinned_ids,
                    expected_version,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    respond_result(result, Some("private, no-store"))
}

/// Build the Front quick-access router over exact distinct targets.
pub fn front_quick_access_router(
    targets: Vec<FrontQuickAccessTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(front_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/front-access/quick-access",
            get(front_read).post(front_save),
        )
        .with_state(Arc::new(FrontQuickAccessState { targets: map })))
}

const LAUNCH_CREDENTIALS: [&str; 5] = ["code", "state", "token", "session_token", "_rsc"];
const LAUNCH_SELF_PATHS: [&str; 3] = ["/my-access", "/security", "/my-profile"];

fn bad_chars(value: &str, whitespace: bool) -> bool {
    value.chars().any(|c| {
        c == '\\'
            || (c as u32) <= 0x1f
            || (c as u32) == 0x7f
            || (whitespace && (c.is_whitespace() || c == '\u{feff}'))
    })
}

fn uri_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let byte = u8::from_str_radix(value.get(index + 1..index + 3)?, 16).ok()?;
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn strip_credentials(url: &mut Url) {
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| {
            let key: &str = key;
            !LAUNCH_CREDENTIALS.contains(&key)
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(kept.iter().map(|(key, value)| (key.as_str(), value.as_str())));
}

fn account_workspace_target(value: &str) -> Option<String> {
    if value.is_empty()
        || utf16_len(value) > 2000
        || !value.starts_with('/')
        || value.starts_with("//")
        || bad_chars(value, true)
    {
        return None;
    }
    let decoded = uri_decode(value)?;
    if decoded.starts_with("//") || bad_chars(&decoded, false) {
        return None;
    }
    let mut url = Url::parse(&format!("https://account.invalid{value}")).ok()?;
    if url.scheme() != "https" || url.host_str() != Some("account.invalid") {
        return None;
    }
    let pathname = url.path().to_owned();
    if !LAUNCH_SELF_PATHS.contains(&pathname.as_str())
        || value.split(['?', '#']).next() != Some(pathname.as_str())
    {
        return None;
    }
    strip_credentials(&mut url);
    let mut target = pathname;
    if let Some(query) = url.query().filter(|query| !query.is_empty()) {
        target.push('?');
        target.push_str(query);
    }
    if let Some(fragment) = url.fragment().filter(|fragment| !fragment.is_empty()) {
        target.push('#');
        target.push_str(fragment);
    }
    Some(target)
}

fn safe_product_return_path(value: &str) -> String {
    if value.is_empty()
        || utf16_len(value) > 4096
        || !value.starts_with('/')
        || value.starts_with("//")
        || bad_chars(value, true)
    {
        return "/".to_owned();
    }
    let Some(decoded) = uri_decode(value) else {
        return "/".to_owned();
    };
    if decoded.starts_with("//") || bad_chars(&decoded, false) {
        return "/".to_owned();
    }
    let Ok(mut url) = Url::parse(&format!("https://product.invalid{value}")) else {
        return "/".to_owned();
    };
    if url.scheme() != "https" || url.host_str() != Some("product.invalid") {
        return "/".to_owned();
    }
    let pathname = uri_decode(url.path()).unwrap_or_default();
    if ["sso", "api/auth", "login", "product-entry"]
        .iter()
        .any(|prefix| {
            pathname == format!("/{prefix}") || pathname.starts_with(&format!("/{prefix}/"))
        })
    {
        return "/".to_owned();
    }
    strip_credentials(&mut url);
    let mut out = url.path().to_owned();
    if let Some(query) = url.query().filter(|query| !query.is_empty()) {
        out.push('?');
        out.push_str(query);
    }
    out
}

fn account_workspace_login_return(value: &str) -> Option<String> {
    let mut target = account_workspace_target(value);
    if target.is_none() && value.starts_with("/account/launch?") && utf16_len(value) <= 4096 {
        let url = Url::parse(&format!("https://account.invalid{value}")).ok()?;
        uri_decode(value)?;
        if url.path() != "/account/launch"
            || url.fragment().is_some_and(|fragment| !fragment.is_empty())
        {
            return None;
        }
        let mut next: Option<String> = None;
        let mut count = 0;
        for (key, val) in url.query_pairs() {
            let key: &str = &key;
            if key != "next" {
                return None;
            }
            count += 1;
            next = Some(val.into_owned());
        }
        if count != 1 {
            return None;
        }
        target = account_workspace_target(&next?);
    }
    let target = target?;
    let encoded: String = url::form_urlencoded::byte_serialize(target.as_bytes()).collect();
    let next = safe_product_return_path(&format!("/account/launch?next={encoded}"));
    if next == "/" {
        None
    } else {
        Some(next)
    }
}

pub trait AccountLaunchBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: AccountLaunchRequest<'a>,
    ) -> AccountEntryFuture<'a, ()>;
}

pub struct AccountLaunchRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct AccountLaunchTarget {
    pub host: String,
    pub origin: String,
    pub backend: Arc<dyn AccountLaunchBackend>,
}

struct AccountLaunchState {
    targets: BTreeMap<String, AccountLaunchTarget>,
}

fn launch_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_LAUNCH_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Account Host targets.",
    )
}

fn launch_headers(response: &mut Response) {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
}

fn launch_plain(status: StatusCode, body: &'static str) -> Response {
    let mut response = (status, body).into_response();
    launch_headers(&mut response);
    response
}

fn launch_redirect(location: &str) -> Option<Response> {
    let mut response = StatusCode::SEE_OTHER.into_response();
    launch_headers(&mut response);
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(location).ok()?,
    );
    Some(response)
}

async fn launch_handler(
    State(state): State<Arc<AccountLaunchState>>,
    request: Request,
) -> Response {
    let not_found = || launch_plain(StatusCode::NOT_FOUND, "Not found");
    let invalid = || {
        launch_plain(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid account destination",
        )
    };
    let headers = request.headers().clone();
    let method_ok = matches!(request.method().as_str(), "GET" | "HEAD");
    let Some(host) = unique_header(&headers, header::HOST)
        .ok()
        .flatten()
        .filter(|value| !value.is_empty())
    else {
        return not_found();
    };
    let Some(target) = state.targets.get(host) else {
        return not_found();
    };
    let uri = request.uri();
    if uri.path() != "/account/launch" {
        return not_found();
    }
    if let Some(authority) = uri.authority().map(|authority| authority.as_str()) {
        if authority != host {
            return not_found();
        }
        if let Some(scheme) = uri.scheme()
            && format!("{}://{authority}", scheme.as_str()) != target.origin
        {
            return not_found();
        }
    }
    if !method_ok {
        let mut response = launch_plain(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
        response.headers_mut().insert(
            HeaderName::from_static("allow"),
            HeaderValue::from_static("GET"),
        );
        return response;
    }
    let pairs = match query_pairs(&request) {
        Ok(pairs) => pairs,
        Err(_) => return invalid(),
    };
    if pairs.len() != 1 || pairs[0].0.as_str() != "next" {
        return invalid();
    }
    let Some(destination) = account_workspace_target(&pairs[0].1) else {
        return invalid();
    };
    let host = host.to_owned();
    match target
        .backend
        .execute(AccountLaunchRequest {
            host: &host,
            headers: &headers,
        })
        .await
    {
        Ok(()) => launch_redirect(&format!("{}{destination}", target.origin))
            .unwrap_or_else(invalid),
        Err(error)
            if error.kind == FailureKind::Unauthenticated
                || error.message == "UNAUTHENTICATED" =>
        {
            match account_workspace_login_return(&destination) {
                Some(next) => {
                    let encoded: String =
                        url::form_urlencoded::byte_serialize(next.as_bytes()).collect();
                    launch_redirect(&format!("{}/login?next={encoded}", target.origin))
                        .unwrap_or_else(invalid)
                }
                None => invalid(),
            }
        }
        Err(error) => {
            let mut response = error_response(error);
            launch_headers(&mut response);
            response
        }
    }
}

pub fn account_launch_router(
    targets: Vec<AccountLaunchTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(launch_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route("/account/launch", any(launch_handler))
        .with_state(Arc::new(AccountLaunchState { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower::ServiceExt;

    fn object(body: &str) -> Map<String, Value> {
        serde_json::from_str::<Value>(body)
            .unwrap()
            .as_object()
            .unwrap()
            .clone()
    }

    #[test]
    fn pinned_ids_mirror_the_account_and_front_schemas() {
        let body = object(r#"{"pinnedIds":["a","a"],"expectedVersion":0}"#);
        // Account schema: uniqueness refine.
        let error = required_pinned_ids(&body, true).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(error.message, "Choose each shortcut once.");
        // Front schema: no uniqueness refine.
        assert_eq!(
            required_pinned_ids(&body, false).unwrap(),
            Some(vec!["a".to_owned(), "a".to_owned()])
        );
        assert_eq!(
            required_pinned_ids(&object(r#"{"pinnedIds":null}"#), true).unwrap(),
            None
        );
        let missing = required_pinned_ids(&object("{}"), true).unwrap_err();
        assert_eq!(missing.message, "Required");
        let too_many = required_pinned_ids(
            &object(r#"{"pinnedIds":["1","2","3","4","5","6","7"]}"#),
            true,
        )
        .unwrap_err();
        assert_eq!(too_many.message, "Array must contain at most 6 element(s)");
    }

    #[test]
    fn version_and_origin_rules_are_exact() {
        assert_eq!(
            required_version(&object(r#"{"expectedVersion":3}"#)).unwrap(),
            3
        );
        let float = required_version(&object(r#"{"expectedVersion":1.5}"#)).unwrap_err();
        assert_eq!(float.message, "Expected integer, received float");
        let negative = required_version(&object(r#"{"expectedVersion":-1}"#)).unwrap_err();
        assert_eq!(
            negative.message,
            "Number must be greater than or equal to 0"
        );
        assert!(registered_origin_ok(
            "https://account.example.test",
            "account.example.test"
        ));
        assert!(registered_origin_ok(
            "https://account.example.test:8443",
            "account.example.test"
        ));
        assert!(!registered_origin_ok(
            "https://other.example.test",
            "account.example.test"
        ));
        assert!(!registered_origin_ok(
            "https://account.example.test/evil",
            "account.example.test"
        ));
        assert!(!registered_origin_ok("https://account.example.test", ""));
        assert!(registered_origin_ok(
            "https://account.erpx.localhost:3443",
            "account.erpx.localhost:3443"
        ));
        assert!(registered_origin_ok(
            "http://account.erpxbrowser.test:3102",
            "account.erpxbrowser.test:3102"
        ));
        assert!(registered_origin_ok(
            "http://acme.erpxbrowser.test:3103",
            "acme.erpxbrowser.test:3103"
        ));
        for (origin, host) in [
            ("https://account.example.test", "account.example.test:3102"),
            (
                "https://account.example.test:3103",
                "account.example.test:3102",
            ),
            (
                "https://account.example.test:3102/evil",
                "account.example.test:3102",
            ),
            (
                "https://account.example.test:3102:9999",
                "account.example.test:3102",
            ),
            (
                "https://account.example.test:3102:3103",
                "account.example.test:3102:3103",
            ),
            ("https://account.example.test:0", "account.example.test:0"),
            (
                "https://account.example.test:65536",
                "account.example.test:65536",
            ),
            (
                "https://account.example.test:3102",
                "account.example.test:",
            ),
            ("https://account.example.test:3102", ":3102"),
            ("https://account.example.test:0", "account.example.test"),
            (
                "https://account.example.test:65536",
                "account.example.test",
            ),
        ] {
            assert!(
                !registered_origin_ok(origin, host),
                "origin={origin} host={host}"
            );
        }
        assert!(valid_command_key("save-account-0001"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("bad key with spaces"));
    }

    #[test]
    fn status_overrides_match_retained_public_codes() {
        assert_eq!(
            status(FailureKind::InvalidInput, "INPUT_TOO_LARGE"),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(
            status(FailureKind::InvalidInput, "INTERNAL_ERROR"),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            status(FailureKind::Forbidden, "ORIGIN_FORBIDDEN"),
            StatusCode::FORBIDDEN
        );
    }

    struct LaunchStub {
        error: Option<BusinessError>,
        calls: Arc<AtomicUsize>,
    }

    impl AccountLaunchBackend for LaunchStub {
        fn execute<'a>(
            &'a self,
            _request: AccountLaunchRequest<'a>,
        ) -> AccountEntryFuture<'a, ()> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                match &self.error {
                    Some(error) => Err(error.clone()),
                    None => Ok(()),
                }
            })
        }
    }

    fn launch_router(error: Option<BusinessError>) -> (Router, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let router = account_launch_router(vec![AccountLaunchTarget {
            host: "account.example.test".to_owned(),
            origin: "https://account.example.test".to_owned(),
            backend: Arc::new(LaunchStub {
                error,
                calls: Arc::clone(&calls),
            }),
        }])
        .unwrap();
        (router, calls)
    }

    fn launch_request(uri: &str) -> Request {
        Request::builder()
            .uri(uri)
            .header(header::HOST, "account.example.test")
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[test]
    fn account_workspace_target_admits_only_self_paths_and_strips_credentials() {
        for path in LAUNCH_SELF_PATHS {
            let expected = format!("{path}?tag=one&tag=two#details");
            assert_eq!(
                account_workspace_target(&format!(
                    "{path}?code=private&state=secret&token=secret&session_token=secret&_rsc=private&tag=one&tag=two#details"
                ))
                .as_deref(),
                Some(expected.as_str())
            );
        }
        for value in [
            "/",
            "/my-profile/other",
            "/my-profile/",
            "/holdings/acme/people-organization/profiles/user/overview",
            "/api/v1/account/profile",
            "/sso/callback",
            "/account/launch?next=/security",
            "https://evil.test/my-access",
            "//evil.test/my-access",
            "/x/../my-access",
            "/%6dy-access",
            "/my-access%2fother",
            "/my-access?x=%00",
            "/security?x=%5c",
            "/my-access?bad=%zz",
        ] {
            assert_eq!(account_workspace_target(value), None, "value={value}");
        }
    }

    #[test]
    fn account_workspace_login_return_preserves_clean_target() {
        let next =
            account_workspace_login_return("/security?code=secret&tag=one&tag=two#sessions");
        assert_eq!(
            next.as_deref(),
            Some("/account/launch?next=%2Fsecurity%3Ftag%3Done%26tag%3Dtwo%23sessions")
        );
        assert_eq!(
            account_workspace_login_return(next.as_deref().unwrap()),
            next
        );
        for value in [
            "/holdings/acme/work",
            "/platform/users",
            "https://evil.test/security",
            "/account/launch?next=/security&next=/my-access",
            "/account/launch?next=/api/v1/account/profile",
            "/account/launch?next=/security#override",
            "/account/launch?next=/security&code=private",
        ] {
            assert_eq!(
                account_workspace_login_return(value),
                None,
                "value={value}"
            );
        }
    }

    #[tokio::test]
    async fn account_workspace_signed_in_redirects_to_clean_self_target() {
        let (router, calls) = launch_router(None);
        let response = router
            .oneshot(launch_request(
                "/account/launch?next=%2Fsecurity%3Fcode%3Dsecret%26tag%3Done%26tag%3Dtwo%23sessions",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            "https://account.example.test/security?tag=one&tag=two#sessions"
        );
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response
                .headers()
                .get(HeaderName::from_static("referrer-policy"))
                .unwrap(),
            "no-referrer"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn account_workspace_head_mirrors_get_redirect() {
        let (router, calls) = launch_router(None);
        let response = router
            .oneshot(
                Request::builder()
                    .method("HEAD")
                    .uri("/account/launch?next=%2Fsecurity")
                    .header(header::HOST, "account.example.test")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            "https://account.example.test/security"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn account_workspace_signed_out_redirects_through_login_bridge() {
        for error in [
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SESSION_REVOKED",
                "Sign in again",
            ),
            BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "UNAUTHENTICATED",
            ),
        ] {
            let (router, calls) = launch_router(Some(error));
            let response = router
                .oneshot(launch_request(
                    "/account/launch?next=%2Fmy-profile%3Ftoken%3Dsecret%26tag%3Done%26tag%3Dtwo%23profile",
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(
                response.headers().get(header::LOCATION).unwrap(),
                "https://account.example.test/login?next=%2Faccount%2Flaunch%3Fnext%3D%252Fmy-profile%253Ftag%253Done%2526tag%253Dtwo%2523profile"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn account_workspace_rejects_bad_destinations_and_methods_before_session() {
        let (router, calls) = launch_router(None);
        for uri in [
            "/account/launch?next=/my-access&next=/security",
            "/account/launch?next=/my-access&token=secret",
            "/account/launch?next=/api/v1/account/profile",
            "/account/launch?next=//evil.test/security",
            "/account/launch",
        ] {
            let response = router
                .clone()
                .oneshot(launch_request(uri))
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "uri={uri}"
            );
        }
        let mutation = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/account/launch?next=/my-access")
                    .header(header::HOST, "account.example.test")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(mutation.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            mutation
                .headers()
                .get(HeaderName::from_static("allow"))
                .unwrap(),
            "GET"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn account_workspace_denies_foreign_hosts_and_propagates_session_denial() {
        let (router, calls) = launch_router(Some(BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "Denied",
        )));
        let foreign = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("https://evil.test/account/launch?next=/my-access")
                    .header(header::HOST, "account.example.test")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(foreign.status(), StatusCode::NOT_FOUND);
        let wrong_host = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("https://account.example.test/account/launch?next=/my-access")
                    .header(header::HOST, "evil.test")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong_host.status(), StatusCode::NOT_FOUND);
        let denied = router
            .oneshot(launch_request("/account/launch?next=/my-access"))
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        assert!(denied.headers().get(header::LOCATION).is_none());
        assert_eq!(
            denied.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            denied
                .headers()
                .get(HeaderName::from_static("referrer-policy"))
                .unwrap(),
            "no-referrer"
        );
        assert_eq!(
            denied
                .headers()
                .get(HeaderName::from_static("x-content-type-options"))
                .unwrap(),
            "nosniff"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(account_launch_router(vec![AccountLaunchTarget {
            host: "account.example.test".to_owned(),
            origin: "https://evil.test".to_owned(),
            backend: Arc::new(LaunchStub {
                error: None,
                calls: Arc::new(AtomicUsize::new(0)),
            }),
        }])
        .is_err());
    }
}
