//! Native Technology provisioning HTTP ingress.
//!
//! Transport facts only: registered Host/Holding targets, exact browser
//! origin on writes, bounded JSON, strict Idempotency-Key and the domain
//! parses from `domain::technology_provisioning`. Work scope, permission,
//! fresh MFA, the preview/apply/retry owner units stay behind
//! [`TechnologyHttpBackend`]; the router never mints authority.
//!
//! Covers the retained catch-all's provisioning family, its default read,
//! the Directory fields family and the Directory operations family:
//! `GET .../technology`, `POST .../technology/provisioning/{preview,apply,retry}`,
//! `POST .../technology/directory/fields/{preview,sync}`,
//! `POST .../technology/directory/{refresh,configure,preview,submit,apply,cancel,retry}`.
//! Sibling subpaths (`organization`, `gpo-rules`, `position-gpo`,
//! `provisioning/{id}/evidence`) keep their owners.
use crate::domain::directory_field_mapping::FieldSyncInput;
use crate::domain::directory_operation::DirectoryChangeInput;
use crate::domain::directory_operation_input::{
    ConfigureInput, OperationInput, RefreshInput, parse_change, parse_submit,
};
use crate::domain::technology_provisioning::{
    ApplyInput, ProvisioningInput, RetryInput, request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, routing::post, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;

pub type TechnologyHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One reviewed owner command. Every POST carries the Idempotency-Key the
/// retained route requires before dispatch, preview included.
#[derive(Clone, Debug)]
pub enum TechnologyHttpCommand {
    /// Default workspace read: applied packages plus provisioning operations.
    Overview,
    Preview {
        input: ProvisioningInput,
        idempotency_key: String,
    },
    Apply {
        input: ApplyInput,
        idempotency_key: String,
    },
    Retry {
        input: RetryInput,
        idempotency_key: String,
    },
    /// Directory field preview: plan only, no write (TS `previewOnly`).
    FieldsPreview {
        input: FieldSyncInput,
        idempotency_key: String,
    },
    /// Directory field sync: the backend re-plans, checks the reviewed
    /// preview token, then previews and applies through its native ports.
    FieldsSync {
        input: FieldSyncInput,
        idempotency_key: String,
    },
    /// Directory connector refresh (TS `directory/refresh` dispatch).
    /// Carries the route-level Idempotency-Key like every retained POST.
    DirectoryRefresh {
        input: RefreshInput,
        idempotency_key: String,
    },
    /// Directory connector configure (TS `directory/configure` dispatch).
    DirectoryConfigure {
        input: ConfigureInput,
        idempotency_key: String,
    },
    /// Directory change preview: plan only, no write. The retained route
    /// requires the Idempotency-Key before dispatch even though the TS
    /// shim did not forward it to the native preview.
    DirectoryPreview {
        change: DirectoryChangeInput,
        idempotency_key: String,
    },
    /// Directory change submit (`submit`) or direct apply (`apply`):
    /// the backend checks the reviewed preview token in its unit.
    DirectorySubmit {
        change: DirectoryChangeInput,
        token: String,
        direct: bool,
        idempotency_key: String,
    },
    /// Directory operation retry (TS `directory/retry` dispatch).
    DirectoryRetry {
        input: OperationInput,
        idempotency_key: String,
    },
    /// Directory operation cancel (TS `directory/cancel` dispatch).
    DirectoryCancel {
        input: OperationInput,
        idempotency_key: String,
    },
}

pub struct TechnologyHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: TechnologyHttpCommand,
}

#[derive(Clone, Debug)]
pub struct TechnologyHttpResponse {
    pub data: Value,
}

/// Composition-owned Work scope, IT authority, fresh MFA and owner units.
pub trait TechnologyHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: TechnologyHttpRequest<'a>,
    ) -> TechnologyHttpFuture<'a, TechnologyHttpResponse>;
}

pub struct TechnologyHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn TechnologyHttpBackend>,
}

struct TechnologyHttpState {
    targets: BTreeMap<(String, String), TechnologyHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    request_invalid()
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "TECHNOLOGY_HTTP_CONFIGURATION_INVALID",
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
    state: &'a TechnologyHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TechnologyHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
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
                "Idempotency-Key is required for this Technology command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

/// The retained route allows a missing Origin but never a foreign one.
fn origin_allowed(request: &Request, target: &TechnologyHttpTarget) -> bool {
    match unique_header(request.headers(), header::ORIGIN) {
        Ok(None) => true,
        Ok(Some(origin)) => origin == target.origin,
        Err(_) => false,
    }
}

pub fn technology_http_router(targets: Vec<TechnologyHttpTarget>) -> Result<Router, BusinessError> {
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
        .route("/api/v1/holdings/{holding_slug}/technology", get(overview))
        .route(
            "/api/v1/holdings/{holding_slug}/technology/provisioning/preview",
            post(preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/provisioning/apply",
            post(apply),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/provisioning/retry",
            post(retry),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/fields/preview",
            post(fields_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/fields/sync",
            post(fields_sync),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory-operations/fields/preview",
            post(fields_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory-operations/fields/sync",
            post(fields_sync),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/refresh",
            post(directory_refresh),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/configure",
            post(directory_configure),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/preview",
            post(directory_preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/submit",
            post(directory_submit),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/apply",
            post(directory_apply),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/cancel",
            post(directory_cancel),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/technology/directory/retry",
            post(directory_retry),
        )
        .with_state(Arc::new(TechnologyHttpState {
            targets: configured,
        })))
}

async fn overview(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match target(&state, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let headers = request.headers().clone();
    match target
        .backend
        .execute(TechnologyHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            command: TechnologyHttpCommand::Overview,
        })
        .await
    {
        Ok(reply) => bounded(serde_json::json!({ "data": reply.data })),
        Err(error) => error_response(error),
    }
}

async fn preview(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = ProvisioningInput::parse(&body)?;
        target
            .backend
            .execute(TechnologyHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TechnologyHttpCommand::Preview {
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

async fn apply(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = ApplyInput::parse(&body)?;
        target
            .backend
            .execute(TechnologyHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TechnologyHttpCommand::Apply {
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
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = RetryInput::parse(&body)?;
        target
            .backend
            .execute(TechnologyHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TechnologyHttpCommand::Retry {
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

async fn fields(
    state: &TechnologyHttpState,
    slug: &str,
    request: Request,
    preview_only: bool,
) -> Response {
    let result = async {
        let target = target(state, request.headers(), slug)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = FieldSyncInput::parse(&body)?;
        let command = if preview_only {
            TechnologyHttpCommand::FieldsPreview {
                input,
                idempotency_key: key,
            }
        } else {
            TechnologyHttpCommand::FieldsSync {
                input,
                idempotency_key: key,
            }
        };
        target
            .backend
            .execute(TechnologyHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn fields_preview(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    fields(&state, &slug, request, true).await
}

async fn fields_sync(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    fields(&state, &slug, request, false).await
}

async fn directory(
    state: &TechnologyHttpState,
    slug: &str,
    request: Request,
    build: impl FnOnce(Value, String) -> Result<TechnologyHttpCommand, BusinessError>,
) -> Response {
    let result = async {
        let target = target(state, request.headers(), slug)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let command = build(body, key)?;
        target
            .backend
            .execute(TechnologyHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn directory_refresh(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory(&state, &slug, request, |body, key| {
        Ok(TechnologyHttpCommand::DirectoryRefresh {
            input: RefreshInput::parse(&body)?,
            idempotency_key: key,
        })
    })
    .await
}

async fn directory_configure(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory(&state, &slug, request, |body, key| {
        Ok(TechnologyHttpCommand::DirectoryConfigure {
            input: ConfigureInput::parse(&body)?,
            idempotency_key: key,
        })
    })
    .await
}

async fn directory_preview(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory(&state, &slug, request, |body, key| {
        Ok(TechnologyHttpCommand::DirectoryPreview {
            change: parse_change(&body)?,
            idempotency_key: key,
        })
    })
    .await
}

async fn directory_submit(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory_submit_inner(&state, &slug, request, false).await
}

async fn directory_apply(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory_submit_inner(&state, &slug, request, true).await
}

async fn directory_submit_inner(
    state: &TechnologyHttpState,
    slug: &str,
    request: Request,
    direct: bool,
) -> Response {
    directory(state, slug, request, move |body, key| {
        let (change, token) = parse_submit(&body)?;
        Ok(TechnologyHttpCommand::DirectorySubmit {
            change,
            token,
            direct,
            idempotency_key: key,
        })
    })
    .await
}

async fn directory_cancel(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory(&state, &slug, request, |body, key| {
        Ok(TechnologyHttpCommand::DirectoryCancel {
            input: OperationInput::parse(&body)?,
            idempotency_key: key,
        })
    })
    .await
}

async fn directory_retry(
    State(state): State<Arc<TechnologyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    directory(&state, &slug, request, |body, key| {
        Ok(TechnologyHttpCommand::DirectoryRetry {
            input: OperationInput::parse(&body)?,
            idempotency_key: key,
        })
    })
    .await
}
