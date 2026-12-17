//! Native Identity Access user-administration HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded
//! user-administration path, one strict JSON command and business-error
//! mapping. Normal Account session resolution, selected Company scope,
//! current IAM authority, fresh-MFA proof and the serializable owner unit
//! remain composition responsibilities behind [`IamUserAccessHttpBackend`].
//!
//! [`iam_platform_user_access_http_router`] is the Platform twin for
//! suspend, restore and sessions under `/api/v1/platform/iam/...` with
//! no Holding slug. The registered Host is the Platform target and the
//! exact browser origin is required on every route; the composition
//! backend resolves the Platform actor behind `execute_platform`.
use crate::domain::user_access::{VersionedUserCommand, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;

pub type IamUserAccessHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum IamUserAccessHttpCommand {
    Suspend {
        user_id: String,
        input: VersionedUserCommand,
        idempotency_key: String,
    },
    Restore {
        user_id: String,
        input: VersionedUserCommand,
        idempotency_key: String,
    },
    Sessions {
        user_id: String,
        idempotency_key: String,
    },
}

pub struct IamUserAccessHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamUserAccessHttpCommand,
}

/// Platform ingress has no Holding slug: the registered Host identifies
/// the Platform Company and the backend resolves the Platform actor.
pub struct IamPlatformUserAccessHttpRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamUserAccessHttpCommand,
}

#[derive(Clone, Debug)]
pub struct IamUserAccessHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl IamUserAccessHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, fresh-MFA and owner-unit
/// adapter. The router never mints a session, actor, Company or permission.
pub trait IamUserAccessHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: IamUserAccessHttpRequest<'a>,
    ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse>;

    /// The same command/response contract for the Platform namespace.
    /// Holding backends keep the fail-closed default; the Platform
    /// composition backend resolves the Platform actor itself.
    fn execute_platform<'a>(
        &'a self,
        _request: IamPlatformUserAccessHttpRequest<'a>,
    ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
        Box::pin(async { Err(missing()) })
    }
}

pub struct IamUserAccessHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamUserAccessHttpBackend>,
}

/// Registered Platform Host target. There is no Holding slug in the
/// path; the composition backend supplies the Platform actor.
pub struct IamPlatformUserAccessHttpTarget {
    pub host: String,
    /// Exact browser origin for this registered Platform Host, for
    /// example `https://erpx-internal.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamUserAccessHttpBackend>,
}

struct IamUserAccessHttpState {
    targets: BTreeMap<(String, String), IamUserAccessHttpTarget>,
}

struct IamPlatformUserAccessHttpState {
    targets: BTreeMap<String, IamPlatformUserAccessHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_USER_ACCESS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn platform_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_PLATFORM_USER_ACCESS_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Platform Host targets.",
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
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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
    state: &'a IamUserAccessHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a IamUserAccessHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn platform_target<'a>(
    state: &'a IamPlatformUserAccessHttpState,
    headers: &HeaderMap,
) -> Result<&'a IamPlatformUserAccessHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state.targets.get(host).ok_or_else(missing)?;
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(target)
}
/// Retained `sameOrigin` rule: an absent Origin is allowed (non-browser
/// callers), a present Origin must equal the registered Holding origin.
fn require_origin(
    target: &IamUserAccessHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(())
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
/// The retained sessions route tolerates an empty or `{}` body; any JSON
/// object body is accepted and its fields are not authority.
async fn optional_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Ok(());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if value.is_object() {
        Ok(())
    } else {
        Err(malformed())
    }
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this user access command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

/// Holding ingress for the user-administration commands. The Platform
/// twin is [`iam_platform_user_access_http_router`].
pub fn iam_user_access_http_router(
    targets: Vec<IamUserAccessHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/iam/users/{user_id}/suspend",
            post(suspend),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/users/{user_id}/restore",
            post(restore),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/users/{user_id}/sessions",
            post(sessions),
        )
        .with_state(Arc::new(IamUserAccessHttpState {
            targets: configured,
        })))
}

/// Platform namespace ingress for the same three user-administration
/// commands. Paths carry no Holding slug and the exact browser origin
/// is required on every command, including sessions.
pub fn iam_platform_user_access_http_router(
    targets: Vec<IamPlatformUserAccessHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_origin(&target.origin)
            || target.origin.strip_prefix("https://") != Some(target.host.as_str())
            || configured.insert(target.host.clone(), target).is_some()
        {
            return Err(platform_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/platform/iam/users/{user_id}/suspend",
            post(platform_suspend),
        )
        .route(
            "/api/v1/platform/iam/users/{user_id}/restore",
            post(platform_restore),
        )
        .route(
            "/api/v1/platform/iam/users/{user_id}/sessions",
            post(platform_sessions),
        )
        .with_state(Arc::new(IamPlatformUserAccessHttpState {
            targets: configured,
        })))
}

async fn platform_versioned_command(
    state: Arc<IamPlatformUserAccessHttpState>,
    user_id: String,
    request: Request,
    restore: bool,
) -> Response {
    let result = async move {
        let target = platform_target(&state, request.headers())?;
        ensure_no_query(&request)?;
        if !valid_id(&user_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: VersionedUserCommand = serde_json::from_value(body).map_err(|_| malformed())?;
        let command = if restore {
            IamUserAccessHttpCommand::Restore {
                user_id,
                input,
                idempotency_key: key,
            }
        } else {
            IamUserAccessHttpCommand::Suspend {
                user_id,
                input,
                idempotency_key: key,
            }
        };
        target
            .backend
            .execute_platform(IamPlatformUserAccessHttpRequest {
                host: &target.host,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn platform_suspend(
    State(state): State<Arc<IamPlatformUserAccessHttpState>>,
    Path(user_id): Path<String>,
    request: Request,
) -> Response {
    platform_versioned_command(state, user_id, request, false).await
}

async fn platform_restore(
    State(state): State<Arc<IamPlatformUserAccessHttpState>>,
    Path(user_id): Path<String>,
    request: Request,
) -> Response {
    platform_versioned_command(state, user_id, request, true).await
}

async fn platform_sessions(
    State(state): State<Arc<IamPlatformUserAccessHttpState>>,
    Path(user_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = platform_target(&state, request.headers())?;
        ensure_no_query(&request)?;
        if !valid_id(&user_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        optional_body(request).await?;
        target
            .backend
            .execute_platform(IamPlatformUserAccessHttpRequest {
                host: &target.host,
                headers: &headers,
                command: IamUserAccessHttpCommand::Sessions {
                    user_id,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn versioned_command(
    state: Arc<IamUserAccessHttpState>,
    slug: String,
    user_id: String,
    request: Request,
    restore: bool,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        require_origin(target, request.headers())?;
        ensure_no_query(&request)?;
        if !valid_id(&user_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: VersionedUserCommand = serde_json::from_value(body).map_err(|_| malformed())?;
        let command = if restore {
            IamUserAccessHttpCommand::Restore {
                user_id,
                input,
                idempotency_key: key,
            }
        } else {
            IamUserAccessHttpCommand::Suspend {
                user_id,
                input,
                idempotency_key: key,
            }
        };
        target
            .backend
            .execute(IamUserAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn suspend(
    State(state): State<Arc<IamUserAccessHttpState>>,
    Path((slug, user_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    versioned_command(state, slug, user_id, request, false).await
}

async fn restore(
    State(state): State<Arc<IamUserAccessHttpState>>,
    Path((slug, user_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    versioned_command(state, slug, user_id, request, true).await
}

async fn sessions(
    State(state): State<Arc<IamUserAccessHttpState>>,
    Path((slug, user_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        require_origin(target, request.headers())?;
        ensure_no_query(&request)?;
        if !valid_id(&user_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        optional_body(request).await?;
        target
            .backend
            .execute(IamUserAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamUserAccessHttpCommand::Sessions {
                    user_id,
                    idempotency_key: key,
                },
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
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl IamUserAccessHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: IamUserAccessHttpRequest<'a>,
        ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
            Box::pin(async move {
                let seen = match &request.command {
                    IamUserAccessHttpCommand::Suspend {
                        user_id,
                        input,
                        idempotency_key,
                    } => format!(
                        "suspend|{}|{}|{}|{}|{}",
                        request.host,
                        request.holding_slug,
                        user_id,
                        input.expected_version,
                        idempotency_key
                    ),
                    IamUserAccessHttpCommand::Restore {
                        user_id,
                        input,
                        idempotency_key,
                    } => format!(
                        "restore|{}|{}|{}|{}|{}",
                        request.host,
                        request.holding_slug,
                        user_id,
                        input.expected_version,
                        idempotency_key
                    ),
                    IamUserAccessHttpCommand::Sessions {
                        user_id,
                        idempotency_key,
                    } => format!(
                        "sessions|{}|{}|{}|{}",
                        request.host, request.holding_slug, user_id, idempotency_key
                    ),
                };
                self.seen.lock().unwrap().push(seen);
                Ok(IamUserAccessHttpResponse {
                    data: serde_json::json!({"suspended": true}),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }

        fn execute_platform<'a>(
            &'a self,
            request: IamPlatformUserAccessHttpRequest<'a>,
        ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
            Box::pin(async move {
                let seen = match &request.command {
                    IamUserAccessHttpCommand::Suspend {
                        user_id,
                        input,
                        idempotency_key,
                    } => format!(
                        "platform-suspend|{}|{}|{}|{}",
                        request.host, user_id, input.expected_version, idempotency_key
                    ),
                    IamUserAccessHttpCommand::Restore {
                        user_id,
                        input,
                        idempotency_key,
                    } => format!(
                        "platform-restore|{}|{}|{}|{}",
                        request.host, user_id, input.expected_version, idempotency_key
                    ),
                    IamUserAccessHttpCommand::Sessions {
                        user_id,
                        idempotency_key,
                    } => format!(
                        "platform-sessions|{}|{}|{}",
                        request.host, user_id, idempotency_key
                    ),
                };
                self.seen.lock().unwrap().push(seen);
                Ok(IamUserAccessHttpResponse {
                    data: serde_json::json!({"suspended": true}),
                    context: serde_json::json!({"userId": "platform-actor"}),
                })
            })
        }
    }

    struct Noop;

    impl IamUserAccessHttpBackend for Noop {
        fn execute<'a>(
            &'a self,
            _request: IamUserAccessHttpRequest<'a>,
        ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ))
            })
        }
    }

    fn target() -> IamUserAccessHttpTarget {
        IamUserAccessHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Noop),
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        assert!(iam_user_access_http_router(vec![target()]).is_ok());
        assert!(iam_user_access_http_router(vec![target(), target()]).is_err());
        assert!(
            iam_user_access_http_router(vec![IamUserAccessHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            iam_user_access_http_router(vec![IamUserAccessHttpTarget {
                holding_slug: "Acme".into(),
                ..target()
            }])
            .is_err()
        );
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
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
        (
            status,
            serde_json::from_str(text.split("\r\n\r\n").nth(1).unwrap_or(""))
                .unwrap_or(serde_json::Value::Null),
        )
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, text, body)
    }

    fn post(path: &str, host: &str, key: Option<&str>, body: &str) -> String {
        let key_header = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\n\
             Content-Type: application/json\r\n{key_header}Content-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn router_forwards_user_commands_and_rejects_malformed_input() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = iam_user_access_http_router(vec![IamUserAccessHttpTarget {
            backend: Arc::new(Probe { seen: seen.clone() }),
            ..target()
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let body = r#"{"expectedVersion":3,"reason":"Administrator action"}"#;
        let (status, value) = http(
            addr,
            post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                Some("command-1"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(value["data"]["suspended"], true);
        assert_eq!(value["context"]["userId"], "actor");

        let (status, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/iam/users/target/restore",
                "acme.example.test",
                Some("command-2"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 200);

        let (status, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/iam/users/target/sessions",
                "acme.example.test",
                Some("command-3"),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 200);

        // Missing Idempotency-Key never reaches the owner backend.
        let (status, value) = http(
            addr,
            post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                None,
                body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

        // Unknown fields fail the strict command shape before the backend.
        let (status, value) = http(
            addr,
            post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                Some("command-4"),
                r#"{"expectedVersion":3,"reason":"Administrator action","extra":1}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(value["error"]["code"], "IAM_USER_ACCESS_REQUEST_INVALID");

        // Unknown Host is not a registered target.
        let (status, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "elsewhere.example.test",
                Some("command-5"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);

        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert_eq!(seen[0], "suspend|acme.example.test|acme|target|3|command-1");
        assert_eq!(seen[1], "restore|acme.example.test|acme|target|3|command-2");
        assert_eq!(seen[2], "sessions|acme.example.test|acme|target|command-3");
    }

    #[tokio::test]
    async fn router_pins_exact_bodies_and_origin_forbidden() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = iam_user_access_http_router(vec![IamUserAccessHttpTarget {
            backend: Arc::new(Probe { seen: seen.clone() }),
            ..target()
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let raw_post = |path: &str,
                        host: &str,
                        origin: Option<&str>,
                        key: Option<&str>,
                        body: &str| {
            let origin_header = origin
                .map(|value| format!("Origin: {value}\r\n"))
                .unwrap_or_default();
            let key_header = key
                .map(|value| format!("Idempotency-Key: {value}\r\n"))
                .unwrap_or_default();
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\n\
                 Content-Type: application/json\r\n{origin_header}{key_header}Content-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let body = r#"{"expectedVersion":3,"reason":"Administrator action"}"#;
        let success_body = r#"{"context":{"userId":"actor"},"data":{"suspended":true}}"#;

        // Success with the exact registered Origin pins the exact bytes.
        let (status, text, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("command-1"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(value, success_body);
        assert!(
            text.to_lowercase()
                .contains("cache-control: private, no-store"),
            "{text}"
        );

        // Mismatched Origin is ORIGIN_FORBIDDEN before key/body/backend.
        let (status, _, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                Some("https://elsewhere.example.test"),
                Some("command-2"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            value,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        assert_eq!(seen.lock().unwrap().len(), 1);

        // Sessions tolerates an empty body; exact success bytes again.
        let (status, _, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/sessions",
                "acme.example.test",
                None,
                Some("command-3"),
                "",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(value, success_body);

        // Missing Idempotency-Key pins the exact 422 body.
        let (status, _, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                None,
                None,
                body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            value,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required for this user access command."}}"#
        );

        // Unknown body field pins the exact strict-shape 422 body.
        let (status, _, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "acme.example.test",
                None,
                Some("command-4"),
                r#"{"expectedVersion":3,"reason":"Administrator action","extra":1}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            value,
            r#"{"error":{"code":"IAM_USER_ACCESS_REQUEST_INVALID","message":"Review the user access request and try again."}}"#
        );

        // Unknown Host pins the exact 404 body.
        let (status, _, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/suspend",
                "elsewhere.example.test",
                None,
                Some("command-5"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            value,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[0], "suspend|acme.example.test|acme|target|3|command-1");
        assert_eq!(seen[1], "sessions|acme.example.test|acme|target|command-3");

        // A backend BusinessError passes through with exact status and bytes.
        let failing = iam_user_access_http_router(vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, failing).await;
        });
        let (status, _, value) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/iam/users/target/restore",
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("command-6"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            value,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
    }

    fn platform_target() -> IamPlatformUserAccessHttpTarget {
        IamPlatformUserAccessHttpTarget {
            host: "platform.example.test".into(),
            origin: "https://platform.example.test".into(),
            backend: Arc::new(Noop),
        }
    }

    fn platform_raw_post(
        path: &str,
        host: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &str,
    ) -> String {
        let origin_header = origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default();
        let key_header = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\n\
             Content-Type: application/json\r\n{origin_header}{key_header}Content-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    const PHOST: &str = "platform.example.test";
    const PORIGIN: &str = "https://platform.example.test";

    #[test]
    fn platform_configuration_requires_exact_distinct_hosts() {
        assert!(iam_platform_user_access_http_router(vec![]).is_ok());
        assert!(iam_platform_user_access_http_router(vec![platform_target()]).is_ok());
        for targets in [
            vec![platform_target(), platform_target()],
            vec![IamPlatformUserAccessHttpTarget {
                origin: "https://other.example.test".into(),
                ..platform_target()
            }],
            vec![IamPlatformUserAccessHttpTarget {
                origin: "http://platform.example.test".into(),
                ..platform_target()
            }],
            vec![IamPlatformUserAccessHttpTarget {
                host: "".into(),
                ..platform_target()
            }],
        ] {
            let error = iam_platform_user_access_http_router(targets).unwrap_err();
            assert_eq!(
                error.code,
                "IAM_PLATFORM_USER_ACCESS_HTTP_CONFIGURATION_INVALID"
            );
            assert_eq!(
                error.message,
                "Use exact distinct registered Platform Host targets."
            );
        }
    }

    #[tokio::test]
    async fn platform_router_forwards_user_commands_with_exact_origin() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = iam_platform_user_access_http_router(vec![IamPlatformUserAccessHttpTarget {
            backend: Arc::new(Probe { seen: seen.clone() }),
            ..platform_target()
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let body = r#"{"expectedVersion":3,"reason":"Administrator action"}"#;
        let success_body = r#"{"context":{"userId":"platform-actor"},"data":{"suspended":true}}"#;
        for (path, key, payload) in [
            (
                "/api/v1/platform/iam/users/target/suspend",
                "command-1",
                body,
            ),
            (
                "/api/v1/platform/iam/users/target/restore",
                "command-2",
                body,
            ),
            (
                "/api/v1/platform/iam/users/target/sessions",
                "command-3",
                "{}",
            ),
            (
                "/api/v1/platform/iam/users/target/sessions",
                "command-4",
                "",
            ),
        ] {
            let (status, text, value) = http_raw(
                addr,
                platform_raw_post(path, PHOST, Some(PORIGIN), Some(key), payload),
            )
            .await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(value, success_body, "{path}");
            assert!(
                text.to_lowercase()
                    .contains("cache-control: private, no-store"),
                "{text}"
            );
        }

        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![
                "platform-suspend|platform.example.test|target|3|command-1",
                "platform-restore|platform.example.test|target|3|command-2",
                "platform-sessions|platform.example.test|target|command-3",
                "platform-sessions|platform.example.test|target|command-4",
            ]
        );
    }

    #[tokio::test]
    async fn platform_router_rejections_never_reach_the_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = iam_platform_user_access_http_router(vec![IamPlatformUserAccessHttpTarget {
            backend: Arc::new(Probe { seen: seen.clone() }),
            ..platform_target()
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let body = r#"{"expectedVersion":3,"reason":"Administrator action"}"#;
        let suspend = "/api/v1/platform/iam/users/target/suspend";
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let origin_forbidden =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
        let malformed = r#"{"error":{"code":"IAM_USER_ACCESS_REQUEST_INVALID","message":"Review the user access request and try again."}}"#;

        // Platform requires the exact Origin: absent is forbidden here,
        // unlike the retained holding sameOrigin rule.
        for origin in [None, Some("https://elsewhere.example.test")] {
            let (status, _, value) = http_raw(
                addr,
                platform_raw_post(suspend, PHOST, origin, Some("command-1"), body),
            )
            .await;
            assert_eq!(status, 403);
            assert_eq!(value, origin_forbidden);
        }

        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(
                suspend,
                "elsewhere.example.test",
                Some("https://elsewhere.example.test"),
                Some("command-2"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(value, not_found);

        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(suspend, PHOST, Some(PORIGIN), None, body),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            value,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required for this user access command."}}"#
        );

        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(
                suspend,
                PHOST,
                Some(PORIGIN),
                Some("command-3"),
                r#"{"expectedVersion":3,"reason":"Administrator action","extra":1}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(value, malformed);

        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(
                "/api/v1/platform/iam/users/target/suspend?unexpected=1",
                PHOST,
                Some(PORIGIN),
                Some("command-4"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(value, malformed);

        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(
                "/api/v1/platform/iam/users/bad%20id/suspend",
                PHOST,
                Some(PORIGIN),
                Some("command-5"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(value, not_found);

        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(
                "/api/v1/platform/iam/users/target/sessions",
                PHOST,
                Some(PORIGIN),
                Some("command-6"),
                "[1,2]",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(value, malformed);

        assert!(seen.lock().unwrap().is_empty());

        // A holding-only backend keeps the fail-closed Platform default.
        let failing = iam_platform_user_access_http_router(vec![platform_target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, failing).await;
        });
        let (status, _, value) = http_raw(
            addr,
            platform_raw_post(suspend, PHOST, Some(PORIGIN), Some("command-7"), body),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(value, not_found);
    }
}
