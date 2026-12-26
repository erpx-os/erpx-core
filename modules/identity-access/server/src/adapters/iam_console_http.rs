//! Native IAM console HTTP ingress (overview, my-access, audit,
//! inspector, matrix export, assignment grant, directory mapping,
//! migration prepare, emergency proposal, evidence binding).
//!
//! Transport facts only: registered Host/Holding targets, bounded
//! paths/queries/bodies, strict Idempotency-Key and origin checks,
//! and business-error mapping. Account session resolution, selected
//! Company scope, current IAM authority, fresh-MFA proof and the
//! serializable owner unit remain composition responsibilities
//! behind [`IamConsoleHttpBackend`]; this router never mints an
//! actor. The retained catch-all `iamApi` mounting stays in
//! composition and is deliberately not reproduced here.
//!
//! [`iam_platform_console_http_router`] is the Platform twin: the
//! same eleven commands under `/api/v1/platform/iam/...` with no
//! Holding slug. The registered Host is the Platform target and the
//! exact browser origin is required; the composition backend
//! resolves the Platform actor behind `execute_platform`.
use crate::domain::iam_console::{
    export_selection_required, input_invalid, validate_export_selection,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const BODY_LIMIT: usize = 128 * 1024;
const KEY_LIMIT: usize = 180;

pub type IamConsoleHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum IamConsoleHttpCommand {
    Overview,
    MyAccess,
    Audit {
        search: String,
        cursor: Option<String>,
    },
    Inspector {
        input: Value,
    },
    MatrixExport {
        assignment_ids: Vec<String>,
    },
    Grant {
        input: Value,
        idempotency_key: String,
    },
    Mapping {
        input: Value,
        idempotency_key: String,
    },
    Migration {
        input: Value,
        idempotency_key: String,
    },
    Emergency {
        input: Value,
        idempotency_key: String,
    },
    ReviewEvidence {
        review_id: String,
        input: Value,
        idempotency_key: String,
    },
    MigrationEvidence {
        migration_id: String,
        input: Value,
        idempotency_key: String,
    },
}

pub struct IamConsoleHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamConsoleHttpCommand,
}

/// Platform ingress has no Holding slug: the registered Host identifies
/// the Platform Company and the backend resolves the Platform actor.
pub struct IamPlatformConsoleHttpRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamConsoleHttpCommand,
}

#[derive(Clone, Debug, Default)]
pub struct IamConsoleHttpResponse {
    pub data: Value,
    pub context: Value,
    /// CSV body for matrix export; JSON `data` is unused then.
    pub csv: Option<String>,
}

impl IamConsoleHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
    pub fn json(data: Value) -> Self {
        Self {
            data,
            context: Value::Null,
            csv: None,
        }
    }
    pub fn csv(body: String) -> Self {
        Self {
            data: Value::Null,
            context: Value::Null,
            csv: Some(body),
        }
    }
}

/// Composition-owned session/scope/authority/owner-unit adapter.
pub trait IamConsoleHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: IamConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse>;

    /// The same command/response contract for the Platform namespace.
    /// Holding backends keep the fail-closed default; the Platform
    /// composition backend resolves the Platform actor itself.
    fn execute_platform<'a>(
        &'a self,
        _request: IamPlatformConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async { Err(missing()) })
    }
}

pub struct IamConsoleHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn IamConsoleHttpBackend>,
}

/// Registered Platform Host target. There is no Holding slug in the
/// path; the composition backend supplies the Platform actor.
pub struct IamPlatformConsoleHttpTarget {
    pub host: String,
    /// Exact browser origin for this registered Platform Host, for
    /// example `https://erpx-internal.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamConsoleHttpBackend>,
}

struct IamConsoleHttpState {
    targets: BTreeMap<(String, String), IamConsoleHttpTarget>,
}

struct IamPlatformConsoleHttpState {
    targets: BTreeMap<String, IamPlatformConsoleHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    input_invalid("IAM_CONSOLE_INPUT_INVALID", "Invalid IAM console request.")
}
fn key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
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
        "IAM_CONSOLE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn platform_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_PLATFORM_CONSOLE_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Platform Host targets.",
    )
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn valid_key(key: &str) -> bool {
    (8..=KEY_LIMIT).contains(&key.chars().count())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}
fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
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
fn bounded_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}
fn respond(result: Result<IamConsoleHttpResponse, BusinessError>) -> Response {
    match result {
        Ok(response) => {
            if let Some(csv) = response.csv {
                let mut out = (
                    StatusCode::OK,
                    [
                        (
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("text/csv; charset=utf-8"),
                        ),
                        (
                            header::CONTENT_DISPOSITION,
                            HeaderValue::from_static("attachment; filename=\"erpx-access.csv\""),
                        ),
                    ],
                    csv,
                )
                    .into_response();
                bounded_headers(&mut out);
                out
            } else {
                let mut out = (StatusCode::OK, Json(response.value())).into_response();
                bounded_headers(&mut out);
                out
            }
        }
        Err(error) => error_response(error),
    }
}
fn target<'a>(
    state: &'a IamConsoleHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a IamConsoleHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn require_origin(target: &IamConsoleHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn require_exact_origin(
    target: &IamConsoleHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn is_write(command: &IamConsoleHttpCommand) -> bool {
    matches!(
        command,
        IamConsoleHttpCommand::Grant { .. }
            | IamConsoleHttpCommand::Mapping { .. }
            | IamConsoleHttpCommand::Migration { .. }
            | IamConsoleHttpCommand::Emergency { .. }
            | IamConsoleHttpCommand::ReviewEvidence { .. }
            | IamConsoleHttpCommand::MigrationEvidence { .. }
    )
}
fn platform_target<'a>(
    state: &'a IamPlatformConsoleHttpState,
    headers: &HeaderMap,
) -> Result<&'a IamPlatformConsoleHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state.targets.get(host).ok_or_else(missing)?;
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(target)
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
                    return Err(malformed());
                }
                let hex =
                    std::str::from_utf8(&bytes[index + 1..index + 3]).map_err(|_| malformed())?;
                let byte = u8::from_str_radix(hex, 16).map_err(|_| malformed())?;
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
    String::from_utf8(out).map_err(|_| malformed())
}
fn single_query(pairs: &[(String, String)], key: &str) -> Result<Option<String>, BusinessError> {
    let mut found: Option<&String> = None;
    for (k, v) in pairs {
        if k == key {
            if found.is_some() {
                return Err(malformed());
            }
            found = Some(v);
        }
    }
    Ok(found.cloned())
}
fn host_of(headers: &HeaderMap) -> Result<&str, BusinessError> {
    unique_header(headers, header::HOST)?.ok_or_else(missing)
}

async fn run(
    state: &IamConsoleHttpState,
    slug: &str,
    headers: &HeaderMap,
    command: IamConsoleHttpCommand,
) -> Result<IamConsoleHttpResponse, BusinessError> {
    let found = target(state, headers, slug)?;
    if is_write(&command) {
        require_exact_origin(found, headers)?;
    } else {
        require_origin(found, headers)?;
    }
    let host = host_of(headers)?.to_owned();
    found
        .backend
        .execute(IamConsoleHttpRequest {
            host: &host,
            holding_slug: slug,
            headers,
            command,
        })
        .await
}

async fn platform_run(
    state: &IamPlatformConsoleHttpState,
    headers: &HeaderMap,
    command: IamConsoleHttpCommand,
) -> Result<IamConsoleHttpResponse, BusinessError> {
    let found = platform_target(state, headers)?;
    let host = host_of(headers)?.to_owned();
    found
        .backend
        .execute_platform(IamPlatformConsoleHttpRequest {
            host: &host,
            headers,
            command,
        })
        .await
}

async fn overview(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !query_pairs(&request)?.is_empty() {
            return Err(malformed());
        }
        run(&state, &slug, &headers, IamConsoleHttpCommand::Overview).await
    }
    .await;
    respond(result)
}

async fn my_access(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !query_pairs(&request)?.is_empty() {
            return Err(malformed());
        }
        run(&state, &slug, &headers, IamConsoleHttpCommand::MyAccess).await
    }
    .await;
    respond(result)
}

async fn audit(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let pairs = query_pairs(&request)?;
        let search = single_query(&pairs, "search")?.unwrap_or_default();
        let cursor = single_query(&pairs, "cursor")?;
        run(
            &state,
            &slug,
            &headers,
            IamConsoleHttpCommand::Audit { search, cursor },
        )
        .await
    }
    .await;
    respond(result)
}

async fn inspector(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let pairs = query_pairs(&request)?;
        let mut object = serde_json::Map::new();
        for (key, value) in &pairs {
            if object.contains_key(key) {
                return Err(malformed());
            }
            if value.is_empty() {
                continue;
            }
            object.insert(key.clone(), Value::String(value.clone()));
        }
        run(
            &state,
            &slug,
            &headers,
            IamConsoleHttpCommand::Inspector {
                input: Value::Object(object),
            },
        )
        .await
    }
    .await;
    respond(result)
}

async fn matrix_export(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let pairs = query_pairs(&request)?;
        let assignment_ids: Vec<String> = pairs
            .iter()
            .filter(|(key, _)| key == "assignment")
            .map(|(_, value)| value.clone())
            .collect();
        validate_export_selection(&assignment_ids).map_err(|_| export_selection_required())?;
        run(
            &state,
            &slug,
            &headers,
            IamConsoleHttpCommand::MatrixExport { assignment_ids },
        )
        .await
    }
    .await;
    respond(result)
}

async fn command_body(request: Request) -> Result<(HeaderMap, String, Value), Box<Response>> {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return Err(Box::new(error_response(malformed()))),
    };
    let key = match unique_header(&headers, HeaderName::from_static("idempotency-key")) {
        Ok(Some(key)) if valid_key(key) => key.to_owned(),
        Ok(_) => return Err(Box::new(error_response(key_required()))),
        Err(error) => return Err(Box::new(error_response(error))),
    };
    match unique_header(&headers, header::CONTENT_TYPE) {
        Ok(Some(value)) if value.starts_with("application/json") => {}
        _ => return Err(Box::new(error_response(malformed()))),
    }
    let value: Value = match serde_json::from_slice::<Value>(&body) {
        Ok(value) if value.is_object() => value,
        _ => return Err(Box::new(error_response(malformed()))),
    };
    Ok((headers, key, value))
}

macro_rules! post_command {
    ($name:ident, $build:expr) => {
        async fn $name(
            State(state): State<Arc<IamConsoleHttpState>>,
            Path(slug): Path<String>,
            request: Request,
        ) -> Response {
            let (headers, key, value) = match command_body(request).await {
                Ok(parts) => parts,
                Err(response) => return *response,
            };
            let build: fn(Value, String) -> IamConsoleHttpCommand = $build;
            match run(&state, &slug, &headers, build(value, key)).await {
                Ok(response) => respond(Ok(response)),
                Err(error) => respond(Err(error)),
            }
        }
    };
}

post_command!(grant, |input, key| IamConsoleHttpCommand::Grant {
    input,
    idempotency_key: key
});
post_command!(mapping, |input, key| IamConsoleHttpCommand::Mapping {
    input,
    idempotency_key: key
});
post_command!(migration, |input, key| IamConsoleHttpCommand::Migration {
    input,
    idempotency_key: key
});
post_command!(emergency, |input, key| IamConsoleHttpCommand::Emergency {
    input,
    idempotency_key: key
});

async fn review_evidence(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path((slug, review_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (headers, key, value) = match command_body(request).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    respond(
        run(
            &state,
            &slug,
            &headers,
            IamConsoleHttpCommand::ReviewEvidence {
                review_id,
                input: value,
                idempotency_key: key,
            },
        )
        .await,
    )
}

async fn migration_evidence(
    State(state): State<Arc<IamConsoleHttpState>>,
    Path((slug, migration_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (headers, key, value) = match command_body(request).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    respond(
        run(
            &state,
            &slug,
            &headers,
            IamConsoleHttpCommand::MigrationEvidence {
                migration_id,
                input: value,
                idempotency_key: key,
            },
        )
        .await,
    )
}

async fn platform_overview(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !query_pairs(&request)?.is_empty() {
            return Err(malformed());
        }
        platform_run(&state, &headers, IamConsoleHttpCommand::Overview).await
    }
    .await;
    respond(result)
}

async fn platform_my_access(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !query_pairs(&request)?.is_empty() {
            return Err(malformed());
        }
        platform_run(&state, &headers, IamConsoleHttpCommand::MyAccess).await
    }
    .await;
    respond(result)
}

async fn platform_audit(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let pairs = query_pairs(&request)?;
        let search = single_query(&pairs, "search")?.unwrap_or_default();
        let cursor = single_query(&pairs, "cursor")?;
        platform_run(
            &state,
            &headers,
            IamConsoleHttpCommand::Audit { search, cursor },
        )
        .await
    }
    .await;
    respond(result)
}

async fn platform_inspector(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let pairs = query_pairs(&request)?;
        let mut object = serde_json::Map::new();
        for (key, value) in &pairs {
            if object.contains_key(key) {
                return Err(malformed());
            }
            if value.is_empty() {
                continue;
            }
            object.insert(key.clone(), Value::String(value.clone()));
        }
        platform_run(
            &state,
            &headers,
            IamConsoleHttpCommand::Inspector {
                input: Value::Object(object),
            },
        )
        .await
    }
    .await;
    respond(result)
}

async fn platform_matrix_export(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let pairs = query_pairs(&request)?;
        let assignment_ids: Vec<String> = pairs
            .iter()
            .filter(|(key, _)| key == "assignment")
            .map(|(_, value)| value.clone())
            .collect();
        validate_export_selection(&assignment_ids).map_err(|_| export_selection_required())?;
        platform_run(
            &state,
            &headers,
            IamConsoleHttpCommand::MatrixExport { assignment_ids },
        )
        .await
    }
    .await;
    respond(result)
}

macro_rules! platform_post_command {
    ($name:ident, $build:expr) => {
        async fn $name(
            State(state): State<Arc<IamPlatformConsoleHttpState>>,
            request: Request,
        ) -> Response {
            let (headers, key, value) = match command_body(request).await {
                Ok(parts) => parts,
                Err(response) => return *response,
            };
            let build: fn(Value, String) -> IamConsoleHttpCommand = $build;
            match platform_run(&state, &headers, build(value, key)).await {
                Ok(response) => respond(Ok(response)),
                Err(error) => respond(Err(error)),
            }
        }
    };
}

platform_post_command!(platform_grant, |input, key| IamConsoleHttpCommand::Grant {
    input,
    idempotency_key: key
});
platform_post_command!(platform_mapping, |input, key| {
    IamConsoleHttpCommand::Mapping {
        input,
        idempotency_key: key,
    }
});
platform_post_command!(platform_migration, |input, key| {
    IamConsoleHttpCommand::Migration {
        input,
        idempotency_key: key,
    }
});
platform_post_command!(platform_emergency, |input, key| {
    IamConsoleHttpCommand::Emergency {
        input,
        idempotency_key: key,
    }
});

async fn platform_review_evidence(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    Path(review_id): Path<String>,
    request: Request,
) -> Response {
    let (headers, key, value) = match command_body(request).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    respond(
        platform_run(
            &state,
            &headers,
            IamConsoleHttpCommand::ReviewEvidence {
                review_id,
                input: value,
                idempotency_key: key,
            },
        )
        .await,
    )
}

async fn platform_migration_evidence(
    State(state): State<Arc<IamPlatformConsoleHttpState>>,
    Path(migration_id): Path<String>,
    request: Request,
) -> Response {
    let (headers, key, value) = match command_body(request).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    respond(
        platform_run(
            &state,
            &headers,
            IamConsoleHttpCommand::MigrationEvidence {
                migration_id,
                input: value,
                idempotency_key: key,
            },
        )
        .await,
    )
}

/// Platform namespace ingress for the same eleven console commands.
/// Paths carry no Holding slug and the exact browser origin is
/// required on every route.
pub fn iam_platform_console_http_router(
    targets: Vec<IamPlatformConsoleHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_origin(&target.origin)
            || target.origin.strip_prefix("https://") != Some(target.host.as_str())
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(platform_configuration_invalid());
        }
    }
    let state = Arc::new(IamPlatformConsoleHttpState { targets: map });
    Ok(Router::new()
        .route("/api/v1/platform/iam/overview", get(platform_overview))
        .route("/api/v1/platform/iam/my-access", get(platform_my_access))
        .route("/api/v1/platform/iam/audit", get(platform_audit))
        .route("/api/v1/platform/iam/inspector", get(platform_inspector))
        .route(
            "/api/v1/platform/iam/matrix/export",
            get(platform_matrix_export),
        )
        .route("/api/v1/platform/iam/assignments", post(platform_grant))
        .route("/api/v1/platform/iam/mappings", post(platform_mapping))
        .route("/api/v1/platform/iam/migrations", post(platform_migration))
        .route("/api/v1/platform/iam/emergency", post(platform_emergency))
        .route(
            "/api/v1/platform/iam/reviews/{review_id}/evidence",
            post(platform_review_evidence),
        )
        .route(
            "/api/v1/platform/iam/migrations/{migration_id}/evidence",
            post(platform_migration_evidence),
        )
        .with_state(state))
}

pub fn iam_console_http_router(
    targets: Vec<IamConsoleHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if map.is_empty() {
        return Err(configuration_invalid());
    }
    let state = Arc::new(IamConsoleHttpState { targets: map });
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/iam/overview",
            get(overview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/my-access",
            get(my_access),
        )
        .route("/api/v1/holdings/{holding_slug}/iam/audit", get(audit))
        .route(
            "/api/v1/holdings/{holding_slug}/iam/inspector",
            get(inspector),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/matrix/export",
            get(matrix_export),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/assignments",
            post(grant),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/mappings",
            post(mapping),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/migrations",
            post(migration),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/emergency",
            post(emergency),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/reviews/{review_id}/evidence",
            post(review_evidence),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/migrations/{migration_id}/evidence",
            post(migration_evidence),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ingress_helpers_validate_contract() {
        assert!(valid_slug("acme"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("http://acme.example.test/path"));
        assert!(valid_key("12345678"));
        assert!(!valid_key("short"));
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(percent_decode("a+b%20c").unwrap(), "a b c");
        assert!(percent_decode("%zz").is_err());
    }

    struct OkProbe;
    impl IamConsoleHttpBackend for OkProbe {
        fn execute<'a>(
            &'a self,
            request: IamConsoleHttpRequest<'a>,
        ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
            Box::pin(async move {
                if matches!(request.command, IamConsoleHttpCommand::MatrixExport { .. }) {
                    return Ok(IamConsoleHttpResponse::csv("\"User\"\r\n\"u1\"".into()));
                }
                Ok(IamConsoleHttpResponse {
                    data: serde_json::json!({"ok": true}),
                    context: serde_json::json!({"userId": "actor"}),
                    csv: None,
                })
            })
        }

        fn execute_platform<'a>(
            &'a self,
            request: IamPlatformConsoleHttpRequest<'a>,
        ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
            Box::pin(async move {
                if matches!(request.command, IamConsoleHttpCommand::MatrixExport { .. }) {
                    return Ok(IamConsoleHttpResponse::csv("\"User\"\r\n\"u1\"".into()));
                }
                Ok(IamConsoleHttpResponse {
                    data: serde_json::json!({"ok": true}),
                    context: serde_json::json!({"userId": "platform-actor"}),
                    csv: None,
                })
            })
        }
    }

    struct HoldingOnly;
    impl IamConsoleHttpBackend for HoldingOnly {
        fn execute<'a>(
            &'a self,
            _request: IamConsoleHttpRequest<'a>,
        ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
            Box::pin(async move {
                Ok(IamConsoleHttpResponse {
                    data: serde_json::json!({"ok": true}),
                    context: serde_json::json!({"userId": "actor"}),
                    csv: None,
                })
            })
        }
    }

    struct ErrProbe;
    impl IamConsoleHttpBackend for ErrProbe {
        fn execute<'a>(
            &'a self,
            _request: IamConsoleHttpRequest<'a>,
        ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                ))
            })
        }

        fn execute_platform<'a>(
            &'a self,
            _request: IamPlatformConsoleHttpRequest<'a>,
        ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                ))
            })
        }
    }

    async fn serve_probe() -> std::net::SocketAddr {
        use erpx_platform_runtime_server::public::http_support::serve;
        let router = iam_console_http_router(vec![
            IamConsoleHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(OkProbe),
            },
            IamConsoleHttpTarget {
                host: "denied.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://denied.example.test".into(),
                backend: Arc::new(ErrProbe),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn raw(addr: std::net::SocketAddr, request: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned();
        (status, text, body)
    }

    fn get(host: &str, path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    fn post(host: &str, path: &str, key: Option<&str>, body: &str) -> String {
        let key = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nContent-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn error_body(code: &str, message: &str) -> Value {
        serde_json::json!({"error": {"code": code, "message": message}})
    }

    #[tokio::test]
    async fn success_bodies_are_exact_for_reads_commands_and_csv() {
        let addr = serve_probe().await;
        let success = serde_json::json!({"data": {"ok": true}, "context": {"userId": "actor"}});

        let (status, _, body) = raw(
            addr,
            get("acme.example.test", "/api/v1/holdings/acme/iam/overview"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), success);

        let (status, text, body) = raw(
            addr,
            get(
                "acme.example.test",
                "/api/v1/holdings/acme/iam/matrix/export?assignment=a1",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(text.contains("text/csv; charset=utf-8"), "{text}");
        assert_eq!(body, "\"User\"\r\n\"u1\"");

        let (status, _, body) = raw(
            addr,
            post(
                "acme.example.test",
                "/api/v1/holdings/acme/iam/assignments",
                Some("console-key-1"),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), success);

        let (status, _, body) = raw(
            addr,
            post(
                "acme.example.test",
                "/api/v1/holdings/acme/iam/reviews/rev-1/evidence",
                Some("console-key-1"),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), success);
    }

    #[tokio::test]
    async fn error_bodies_are_exact_for_every_transport_branch() {
        let addr = serve_probe().await;
        let malformed = error_body("IAM_CONSOLE_INPUT_INVALID", "Invalid IAM console request.");

        let (status, _, body) = raw(
            addr,
            "GET /api/v1/holdings/acme/iam/overview HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            error_body("ORIGIN_FORBIDDEN", "Use the application origin.")
        );

        let (status, _, body) = raw(
            addr,
            get("acme.example.test", "/api/v1/holdings/other/iam/overview"),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            error_body("NOT_FOUND", "Not found.")
        );

        let (status, _, body) = raw(
            addr,
            get("denied.example.test", "/api/v1/holdings/acme/iam/overview"),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            error_body(
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission."
            )
        );

        let (status, _, body) = raw(
            addr,
            get(
                "acme.example.test",
                "/api/v1/holdings/acme/iam/matrix/export",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            error_body(
                "EXPORT_SELECTION_REQUIRED",
                "Select one to twelve assignments."
            )
        );

        let (status, _, body) = raw(
            addr,
            get(
                "acme.example.test",
                "/api/v1/holdings/acme/iam/audit?search=a&search=b",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), malformed);
    }

    #[tokio::test]
    async fn error_bodies_are_exact_for_command_key_and_body_branches() {
        let addr = serve_probe().await;
        let malformed = error_body("IAM_CONSOLE_INPUT_INVALID", "Invalid IAM console request.");
        let key_required = error_body("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.");
        let path = "/api/v1/holdings/acme/iam/assignments";

        let (status, _, body) = raw(addr, post("acme.example.test", path, None, "{}")).await;
        assert_eq!(status, 422);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), key_required);

        let (status, _, body) =
            raw(addr, post("acme.example.test", path, Some("short"), "{}")).await;
        assert_eq!(status, 422);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), key_required);

        let duplicate = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: console-key-1\r\nIdempotency-Key: console-key-2\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, body) = raw(addr, duplicate).await;
        assert_eq!(status, 422);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), malformed);

        let (status, _, body) = raw(
            addr,
            post("acme.example.test", path, Some("console-key-1"), "[1,2]"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), malformed);

        let wrong_type = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: text/plain\r\nIdempotency-Key: console-key-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, body) = raw(addr, wrong_type).await;
        assert_eq!(status, 422);
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), malformed);
    }

    const EXACT_SUCCESS: &str = r#"{"context":{"userId":"actor"},"data":{"ok":true}}"#;
    const EXACT_MALFORMED: &str = r#"{"error":{"code":"IAM_CONSOLE_INPUT_INVALID","message":"Invalid IAM console request."}}"#;
    const EXACT_KEY_REQUIRED: &str =
        r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#;
    const EXACT_EXPORT_REQUIRED: &str = r#"{"error":{"code":"EXPORT_SELECTION_REQUIRED","message":"Select one to twelve assignments."}}"#;
    const EXACT_NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;

    #[tokio::test]
    async fn exact_bytes_and_headers_for_remaining_reads_and_commands() {
        let addr = serve_probe().await;

        let (status, text, body) = raw(
            addr,
            get("acme.example.test", "/api/v1/holdings/acme/iam/my-access"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, EXACT_SUCCESS);
        let lowered = text.to_ascii_lowercase();
        for header in [
            "cache-control: private, no-store",
            "referrer-policy: no-referrer",
            "x-content-type-options: nosniff",
        ] {
            assert!(lowered.contains(header), "{header} in {text}");
        }

        for path in [
            "/api/v1/holdings/acme/iam/audit?search=needle&cursor=c1",
            "/api/v1/holdings/acme/iam/inspector?userId=&permission=finance.read",
        ] {
            let (status, _, body) = raw(addr, get("acme.example.test", path)).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, EXACT_SUCCESS, "{path}");
        }

        let twelve = (0..12)
            .map(|index| format!("assignment=a{index}"))
            .collect::<Vec<_>>()
            .join("&");
        let (status, text, body) = raw(
            addr,
            get(
                "acme.example.test",
                &format!("/api/v1/holdings/acme/iam/matrix/export?{twelve}"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, "\"User\"\r\n\"u1\"");
        let lowered = text.to_ascii_lowercase();
        assert!(
            lowered.contains("content-type: text/csv; charset=utf-8"),
            "{text}"
        );
        assert!(
            lowered.contains("content-disposition: attachment; filename=\"erpx-access.csv\""),
            "{text}"
        );

        for path in [
            "/api/v1/holdings/acme/iam/mappings",
            "/api/v1/holdings/acme/iam/migrations",
            "/api/v1/holdings/acme/iam/emergency",
            "/api/v1/holdings/acme/iam/migrations/mig-1/evidence",
        ] {
            let (status, _, body) = raw(
                addr,
                post("acme.example.test", path, Some("console-key-1"), "{}"),
            )
            .await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, EXACT_SUCCESS, "{path}");
        }

        let max_key = "k".repeat(180);
        let (status, _, body) = raw(
            addr,
            post(
                "acme.example.test",
                "/api/v1/holdings/acme/iam/assignments",
                Some(&max_key),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, EXACT_SUCCESS);
    }

    #[tokio::test]
    async fn exact_error_bytes_for_query_and_body_edges() {
        let addr = serve_probe().await;

        for path in [
            "/api/v1/holdings/acme/iam/overview?foo=bar",
            "/api/v1/holdings/acme/iam/my-access?foo=bar",
            "/api/v1/holdings/acme/iam/inspector?permission=a&permission=b",
            "/api/v1/holdings/acme/iam/audit?cursor=a&cursor=b",
            "/api/v1/holdings/acme/iam/audit?search=%zz",
        ] {
            let (status, _, body) = raw(addr, get("acme.example.test", path)).await;
            assert_eq!(status, 422, "{path}");
            assert_eq!(body, EXACT_MALFORMED, "{path}");
        }

        let thirteen = (0..13)
            .map(|index| format!("assignment=a{index}"))
            .collect::<Vec<_>>()
            .join("&");
        let (status, _, body) = raw(
            addr,
            get(
                "acme.example.test",
                &format!("/api/v1/holdings/acme/iam/matrix/export?{thirteen}"),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_EXPORT_REQUIRED);

        let path = "/api/v1/holdings/acme/iam/assignments";
        let (status, _, body) = raw(
            addr,
            post("acme.example.test", path, Some("console-key-1"), "{"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_MALFORMED);

        let no_type = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: console-key-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, body) = raw(addr, no_type).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_MALFORMED);

        let oversized = format!("{{\"k\":\"{}\"}}", "x".repeat(BODY_LIMIT));
        let (status, _, body) = raw(
            addr,
            post("acme.example.test", path, Some("console-key-1"), &oversized),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_MALFORMED);

        for key in ["bad key!", "k".repeat(181).as_str()] {
            let (status, _, body) =
                raw(addr, post("acme.example.test", path, Some(key), "{}")).await;
            assert_eq!(status, 422, "{key:?}");
            assert_eq!(body, EXACT_KEY_REQUIRED, "{key:?}");
        }

        let duplicate_origin = "GET /api/v1/holdings/acme/iam/overview HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n".to_owned();
        let (status, _, body) = raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_MALFORMED);

        let (status, _, body) = raw(
            addr,
            "GET /api/v1/holdings/acme/iam/overview HTTP/1.0\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, EXACT_NOT_FOUND);
    }

    #[test]
    fn status_mapping_and_key_boundaries_cover_every_kind() {
        for (kind, expected) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            assert_eq!(status(kind), expected, "{kind:?}");
        }
        assert!(valid_key(&"k".repeat(180)));
        assert!(!valid_key(&"k".repeat(181)));
        assert!(valid_key("a:b_c.d-e1"));
        assert!(!valid_key("bad key!"));
        assert!(!valid_key("1234567"));
    }

    #[test]
    fn router_configuration_errors_are_exact() {
        fn target(host: &str, slug: &str, origin: &str) -> IamConsoleHttpTarget {
            IamConsoleHttpTarget {
                host: host.into(),
                holding_slug: slug.into(),
                origin: origin.into(),
                backend: Arc::new(OkProbe),
            }
        }
        let cases: Vec<Vec<IamConsoleHttpTarget>> = vec![
            vec![],
            vec![
                target("acme.example.test", "acme", "https://acme.example.test"),
                target("acme.example.test", "acme", "https://acme.example.test"),
            ],
            vec![target(
                "acme.example.test",
                "Acme",
                "https://acme.example.test",
            )],
            vec![target(
                "acme.example.test",
                "acme",
                "http://acme.example.test",
            )],
            vec![target("", "acme", "https://acme.example.test")],
        ];
        for targets in cases {
            let error = iam_console_http_router(targets).err().unwrap();
            assert_eq!(error.code, "IAM_CONSOLE_CONFIGURATION_INVALID");
            assert_eq!(
                error.message,
                "Use exact distinct registered Holding targets."
            );
        }
    }

    const PLATFORM_SUCCESS: &str = r#"{"context":{"userId":"platform-actor"},"data":{"ok":true}}"#;
    const EXACT_ORIGIN_FORBIDDEN: &str =
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;

    fn platform_target(host: &str, origin: &str) -> IamPlatformConsoleHttpTarget {
        IamPlatformConsoleHttpTarget {
            host: host.into(),
            origin: origin.into(),
            backend: Arc::new(OkProbe),
        }
    }

    async fn serve_platform() -> std::net::SocketAddr {
        use erpx_platform_runtime_server::public::http_support::serve;
        let router = iam_platform_console_http_router(vec![
            platform_target(
                "erpx-internal.example.test",
                "https://erpx-internal.example.test",
            ),
            IamPlatformConsoleHttpTarget {
                host: "denied.example.test".into(),
                origin: "https://denied.example.test".into(),
                backend: Arc::new(ErrProbe),
            },
            IamPlatformConsoleHttpTarget {
                host: "holding-only.example.test".into(),
                origin: "https://holding-only.example.test".into(),
                backend: Arc::new(HoldingOnly),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    fn get_origin(host: &str, path: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn platform_router_configuration_errors_are_exact() {
        assert!(iam_platform_console_http_router(vec![]).is_ok());
        let cases: Vec<Vec<IamPlatformConsoleHttpTarget>> = vec![
            vec![
                platform_target(
                    "erpx-internal.example.test",
                    "https://erpx-internal.example.test",
                ),
                platform_target(
                    "erpx-internal.example.test",
                    "https://erpx-internal.example.test",
                ),
            ],
            vec![platform_target(
                "erpx-internal.example.test",
                "https://other.example.test",
            )],
            vec![platform_target(
                "erpx-internal.example.test",
                "http://erpx-internal.example.test",
            )],
            vec![platform_target("", "https://erpx-internal.example.test")],
        ];
        for targets in cases {
            let error = iam_platform_console_http_router(targets).err().unwrap();
            assert_eq!(
                error.code,
                "IAM_PLATFORM_CONSOLE_HTTP_CONFIGURATION_INVALID"
            );
            assert_eq!(
                error.message,
                "Use exact distinct registered Platform Host targets."
            );
        }
    }

    #[tokio::test]
    async fn platform_router_exact_success_for_all_eleven_routes() {
        let addr = serve_platform().await;
        let host = "erpx-internal.example.test";
        let base = "/api/v1/platform/iam";

        for path in [
            format!("{base}/overview"),
            format!("{base}/my-access"),
            format!("{base}/audit?search=needle&cursor=c1"),
            format!("{base}/inspector?userId=&permission=finance.read"),
        ] {
            let (status, text, body) = raw(addr, get_origin(host, &path)).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, PLATFORM_SUCCESS, "{path}");
            let lowered = text.to_ascii_lowercase();
            for header in [
                "cache-control: private, no-store",
                "referrer-policy: no-referrer",
                "x-content-type-options: nosniff",
            ] {
                assert!(lowered.contains(header), "{header} in {text}");
            }
        }

        let (status, text, body) = raw(
            addr,
            get_origin(host, &format!("{base}/matrix/export?assignment=a1")),
        )
        .await;
        assert_eq!(status, 200);
        assert!(
            text.to_ascii_lowercase()
                .contains("text/csv; charset=utf-8"),
            "{text}"
        );
        assert_eq!(body, "\"User\"\r\n\"u1\"");

        for path in [
            format!("{base}/assignments"),
            format!("{base}/mappings"),
            format!("{base}/migrations"),
            format!("{base}/emergency"),
            format!("{base}/reviews/rev-1/evidence"),
            format!("{base}/migrations/mig-1/evidence"),
        ] {
            let (status, _, body) = raw(addr, post(host, &path, Some("console-key-1"), "{}")).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, PLATFORM_SUCCESS, "{path}");
        }
    }

    #[tokio::test]
    async fn platform_router_requires_exact_origin_and_fails_closed() {
        let addr = serve_platform().await;
        let host = "erpx-internal.example.test";
        let path = "/api/v1/platform/iam/overview";

        // Missing Origin is forbidden on the Platform namespace.
        let (status, _, body) = raw(addr, get(host, path)).await;
        assert_eq!(status, 403);
        assert_eq!(body, EXACT_ORIGIN_FORBIDDEN);

        let (status, _, body) = raw(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://other.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body, EXACT_ORIGIN_FORBIDDEN);

        let (status, _, body) = raw(addr, get_origin("unknown.example.test", path)).await;
        assert_eq!(status, 404);
        assert_eq!(body, EXACT_NOT_FOUND);

        let (status, _, body) = raw(addr, get_origin("denied.example.test", path)).await;
        assert_eq!(status, 403);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            error_body(
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission."
            )
        );

        // A Holding-only backend keeps the fail-closed default.
        let (status, _, body) = raw(addr, get_origin("holding-only.example.test", path)).await;
        assert_eq!(status, 404);
        assert_eq!(body, EXACT_NOT_FOUND);
    }

    #[tokio::test]
    async fn platform_router_rejects_bad_queries_keys_and_bodies() {
        let addr = serve_platform().await;
        let host = "erpx-internal.example.test";
        let base = "/api/v1/platform/iam";

        for path in [
            format!("{base}/overview?foo=bar"),
            format!("{base}/my-access?foo=bar"),
            format!("{base}/audit?search=a&search=b"),
            format!("{base}/inspector?permission=a&permission=b"),
        ] {
            let (status, _, body) = raw(addr, get_origin(host, &path)).await;
            assert_eq!(status, 422, "{path}");
            assert_eq!(body, EXACT_MALFORMED, "{path}");
        }

        let (status, _, body) = raw(addr, get_origin(host, &format!("{base}/matrix/export"))).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_EXPORT_REQUIRED);

        let path = format!("{base}/assignments");
        let (status, _, body) = raw(addr, post(host, &path, None, "{}")).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_KEY_REQUIRED);

        let (status, _, body) = raw(addr, post(host, &path, Some("short"), "{}")).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_KEY_REQUIRED);

        let wrong_type = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nContent-Type: text/plain\r\nIdempotency-Key: console-key-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, body) = raw(addr, wrong_type).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_MALFORMED);

        let duplicate_origin = format!(
            "GET {base}/overview HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nOrigin: https://{host}\r\nConnection: close\r\n\r\n"
        );
        let (status, _, body) = raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(body, EXACT_MALFORMED);
    }

    #[tokio::test]
    async fn holding_permission_changes_require_exact_origin() {
        let addr = serve_probe().await;
        let path = "/api/v1/holdings/acme/iam/assignments";

        let no_origin = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: console-key-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, body) = raw(addr, no_origin).await;
        assert_eq!(status, 403);
        assert_eq!(body, EXACT_ORIGIN_FORBIDDEN);

        let wrong_origin = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: console-key-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, body) = raw(addr, wrong_origin).await;
        assert_eq!(status, 403);
        assert_eq!(body, EXACT_ORIGIN_FORBIDDEN);

        let (status, _, body) = raw(
            addr,
            post("acme.example.test", path, Some("console-key-1"), "{}"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, EXACT_SUCCESS);

        let (status, _, body) = raw(
            addr,
            get("acme.example.test", "/api/v1/holdings/acme/iam/overview"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, EXACT_SUCCESS);
    }
}
