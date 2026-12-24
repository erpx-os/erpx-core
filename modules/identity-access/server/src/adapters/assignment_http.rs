//! Native Identity Access assignment HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded
//! assignment path, one strict JSON command and business-error mapping. Normal
//! Account session resolution, selected Company/branch/department scope,
//! current IAM authority and the serializable owner unit remain composition
//! responsibilities behind [`IamAssignmentHttpBackend`].
//!
//! [`iam_platform_assignment_http_router`] is the Platform twin for the
//! revoke command under `/api/v1/platform/iam/...` with no Holding slug.
//! The registered Host is the Platform target and the exact browser
//! origin is required; the composition backend resolves the Platform
//! actor behind `execute_platform`.
use crate::domain::assignment::{AssignmentRevocation, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;
const SCOPE_HEADERS: [&str; 6] = [
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-company",
    "x-erpx-context-revision",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
];

pub type IamAssignmentHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum IamAssignmentHttpCommand {
    Workspace,
    Revoke {
        assignment_id: String,
        input: AssignmentRevocation,
        idempotency_key: String,
    },
}

pub struct IamAssignmentHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamAssignmentHttpCommand,
}

/// Platform ingress has no Holding slug: the registered Host identifies
/// the Platform Company and the backend resolves the Platform actor.
pub struct IamPlatformAssignmentHttpRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamAssignmentHttpCommand,
}

#[derive(Clone, Debug)]
pub struct IamAssignmentHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl IamAssignmentHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or role.
pub trait IamAssignmentHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: IamAssignmentHttpRequest<'a>,
    ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse>;

    /// The same command/response contract for the Platform namespace.
    /// Holding backends keep the fail-closed default; the Platform
    /// composition backend resolves the Platform actor itself.
    fn execute_platform<'a>(
        &'a self,
        _request: IamPlatformAssignmentHttpRequest<'a>,
    ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
        Box::pin(async { Err(missing()) })
    }
}

pub struct IamAssignmentHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamAssignmentHttpBackend>,
}

/// Registered Platform Host target. There is no Holding slug in the
/// path; the composition backend supplies the Platform actor.
pub struct IamPlatformAssignmentHttpTarget {
    pub host: String,
    /// Exact browser origin for this registered Platform Host, for
    /// example `https://erpx-internal.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamAssignmentHttpBackend>,
}

struct IamAssignmentHttpState {
    targets: BTreeMap<(String, String), IamAssignmentHttpTarget>,
}

struct IamPlatformAssignmentHttpState {
    targets: BTreeMap<String, IamPlatformAssignmentHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_ASSIGNMENT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn platform_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_PLATFORM_ASSIGNMENT_HTTP_CONFIGURATION_INVALID",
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
fn ensure_unique_scope_headers(
    headers: &HeaderMap,
    names: &[&'static str],
) -> Result<(), BusinessError> {
    for &name in names {
        unique_header(headers, HeaderName::from_static(name))?;
    }
    Ok(())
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
    state: &'a IamAssignmentHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a IamAssignmentHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn platform_target<'a>(
    state: &'a IamPlatformAssignmentHttpState,
    headers: &HeaderMap,
) -> Result<&'a IamPlatformAssignmentHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state.targets.get(host).ok_or_else(missing)?;
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(target)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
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
                "Idempotency-Key is required for this assignment command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

pub fn iam_assignment_http_router(
    targets: Vec<IamAssignmentHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/iam/assignments",
            get(read_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/assignments/{assignment_id}/revoke",
            post(revoke),
        )
        .with_state(Arc::new(IamAssignmentHttpState {
            targets: configured,
        })))
}

/// Platform namespace ingress for the assignment revoke command. The
/// path carries no Holding slug and the exact browser origin is
/// required. The holding workspace read has no Platform twin: the
/// Platform console reads assignments through the overview snapshot.
pub fn iam_platform_assignment_http_router(
    targets: Vec<IamPlatformAssignmentHttpTarget>,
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
            "/api/v1/platform/iam/assignments/{assignment_id}/revoke",
            post(platform_revoke),
        )
        .with_state(Arc::new(IamPlatformAssignmentHttpState {
            targets: configured,
        })))
}

async fn platform_revoke(
    State(state): State<Arc<IamPlatformAssignmentHttpState>>,
    Path(assignment_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = platform_target(&state, request.headers())?;
        ensure_no_query(&request)?;
        if !valid_id(&assignment_id) {
            return Err(missing());
        }
        ensure_unique_scope_headers(
            request.headers(),
            &[
                "x-erpx-workspace-branch",
                "x-erpx-workspace-department",
                "x-erpx-context-company",
                "x-erpx-context-revision",
                "x-erpx-context-assignment",
                "x-erpx-context-assignment-version",
                "x-erpx-platform-assignment",
            ],
        )?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AssignmentRevocation = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute_platform(IamPlatformAssignmentHttpRequest {
                host: &target.host,
                headers: &headers,
                command: IamAssignmentHttpCommand::Revoke {
                    assignment_id,
                    input,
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

async fn read_workspace(
    State(state): State<Arc<IamAssignmentHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(IamAssignmentHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamAssignmentHttpCommand::Workspace,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn revoke(
    State(state): State<Arc<IamAssignmentHttpState>>,
    Path((slug, assignment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&assignment_id) {
            return Err(missing());
        }
        ensure_unique_scope_headers(request.headers(), &SCOPE_HEADERS)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AssignmentRevocation = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(IamAssignmentHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamAssignmentHttpCommand::Revoke {
                    assignment_id,
                    input,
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
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use tower::ServiceExt as _;

    struct Stub;

    impl IamAssignmentHttpBackend for Stub {
        fn execute<'a>(
            &'a self,
            request: IamAssignmentHttpRequest<'a>,
        ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
            Box::pin(async move {
                let data = match &request.command {
                    IamAssignmentHttpCommand::Workspace => {
                        serde_json::json!({"probe": "workspace"})
                    }
                    IamAssignmentHttpCommand::Revoke { assignment_id, .. } => {
                        serde_json::json!({"id": assignment_id})
                    }
                };
                Ok(IamAssignmentHttpResponse {
                    data,
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }
    }

    fn stub_router() -> Router {
        iam_assignment_http_router(vec![IamAssignmentHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Stub),
        }])
        .unwrap()
    }

    async fn call(request: Request<Body>) -> (StatusCode, HeaderMap, String) {
        let response = stub_router().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn request(
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &'static str,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "acme.example.test");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body)).unwrap()
    }

    const WORKSPACE: &str = "/api/v1/holdings/acme/iam/assignments";
    const REVOKE: &str = "/api/v1/holdings/acme/iam/assignments/assignment-1/revoke";
    const MALFORMED: &str = "{\"error\":{\"code\":\"IAM_ASSIGNMENT_REQUEST_INVALID\",\"message\":\"Review the assignment request and try again.\"}}";

    #[tokio::test]
    async fn wrong_methods_and_trailing_slash_keep_empty_axum_rejections() {
        let (status, headers, body) = call(request("POST", WORKSPACE, &[], "{}")).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(body, "");
        assert_eq!(headers[header::ALLOW], "GET,HEAD");

        let (status, headers, body) = call(request("GET", REVOKE, &[], "")).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(body, "");
        assert_eq!(headers[header::ALLOW], "POST");

        let (status, _, body) = call(request("GET", &format!("{WORKSPACE}/"), &[], "")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "");
    }

    #[tokio::test]
    async fn errors_pin_exact_bytes_for_unknown_and_malformed_targets() {
        let (status, _, body) = call(request(
            "GET",
            "/api/v1/holdings/other/iam/assignments",
            &[],
            "",
        ))
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}"
        );

        let duplicate_host = Request::builder()
            .method("GET")
            .uri(WORKSPACE)
            .header(header::HOST, "acme.example.test")
            .header(header::HOST, "acme.example.test")
            .body(Body::empty())
            .unwrap();
        let (status, _, body) = call(duplicate_host).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, MALFORMED);

        let (status, _, body) = call(request(
            "POST",
            REVOKE,
            &[
                ("content-type", "application/json"),
                ("idempotency-key", "assignment-key-1"),
            ],
            "{\"expectedVersion\":1,\"reason\":\"Withdraw\",\"extra\":true}",
        ))
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, MALFORMED);
    }

    #[tokio::test]
    async fn revoke_rejects_duplicate_scope_headers_before_the_backend() {
        for (name, values) in [
            ("x-erpx-workspace-department", ["sales", "people"]),
            ("x-erpx-workspace-department", ["sales", "sales"]),
            ("x-erpx-workspace-branch", ["main", "north"]),
            ("x-erpx-context-company", ["co-1", "co-2"]),
            ("x-erpx-context-revision", ["7", "8"]),
            ("x-erpx-context-assignment", ["grant-a", "grant-b"]),
            ("x-erpx-context-assignment-version", ["3", "4"]),
        ] {
            let request = Request::builder()
                .method("POST")
                .uri(REVOKE)
                .header(header::HOST, "acme.example.test")
                .header("content-type", "application/json")
                .header("idempotency-key", "assignment-key-1")
                .header(name, values[0])
                .header(name, values[1])
                .body(Body::from("{\"expectedVersion\":1,\"reason\":\"Withdraw\"}"))
                .unwrap();
            let (status, _, body) = call(request).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
            assert_eq!(body, MALFORMED, "{name}");
        }

        let (status, _, _) = call(request(
            "POST",
            REVOKE,
            &[
                ("content-type", "application/json"),
                ("idempotency-key", "assignment-key-1"),
                ("x-erpx-workspace-branch", "main"),
                ("x-erpx-workspace-department", "sales"),
                ("x-erpx-context-company", "co-1"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment", "grant-a"),
                ("x-erpx-context-assignment-version", "3"),
            ],
            "{\"expectedVersion\":1,\"reason\":\"Withdraw\"}",
        ))
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn successes_pin_json_private_headers_and_reject_oversized_bodies() {
        let (status, headers, body) = call(request("GET", WORKSPACE, &[], "")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"data": {"probe": "workspace"}, "context": {"userId": "actor"}})
        );

        let oversized = request(
            "POST",
            REVOKE,
            &[
                ("content-type", "application/json"),
                ("idempotency-key", "assignment-key-2"),
            ],
            "",
        );
        let oversized = oversized.map(|_| Body::from("x".repeat(BODY_LIMIT + 1)));
        let (status, _, body) = call(oversized).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, MALFORMED);
    }

    struct PlatformProbe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl IamAssignmentHttpBackend for PlatformProbe {
        fn execute<'a>(
            &'a self,
            _request: IamAssignmentHttpRequest<'a>,
        ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
            Box::pin(async { Err(missing()) })
        }

        fn execute_platform<'a>(
            &'a self,
            request: IamPlatformAssignmentHttpRequest<'a>,
        ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
            Box::pin(async move {
                if let IamAssignmentHttpCommand::Revoke {
                    assignment_id,
                    input,
                    idempotency_key,
                } = &request.command
                {
                    self.seen.lock().unwrap().push(format!(
                        "revoke|{}|{}|{}|{}|{}",
                        request.host,
                        assignment_id,
                        input.expected_version,
                        input.reason,
                        idempotency_key
                    ));
                }
                Ok(IamAssignmentHttpResponse {
                    data: serde_json::json!({"revoked": true}),
                    context: serde_json::json!({"userId": "platform-actor"}),
                })
            })
        }
    }

    fn platform_router(backend: Arc<dyn IamAssignmentHttpBackend>) -> Router {
        iam_platform_assignment_http_router(vec![IamPlatformAssignmentHttpTarget {
            host: "platform.example.test".into(),
            origin: "https://platform.example.test".into(),
            backend,
        }])
        .unwrap()
    }

    async fn call_router(
        router: Router,
        request: Request<Body>,
    ) -> (StatusCode, HeaderMap, String) {
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn platform_request(
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &'static str,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "platform.example.test");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body)).unwrap()
    }

    const PREVOKE: &str = "/api/v1/platform/iam/assignments/assignment-1/revoke";
    const NOT_FOUND_BODY: &str = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";
    const ORIGIN_BODY: &str =
        "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}";
    const KEY_BODY: &str = "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Idempotency-Key is required for this assignment command.\"}}";
    const REVOKE_BODY: &str = "{\"expectedVersion\":2,\"reason\":\"Withdraw\"}";

    #[test]
    fn platform_configuration_requires_exact_distinct_hosts() {
        let target = |host: &str, origin: &str| IamPlatformAssignmentHttpTarget {
            host: host.into(),
            origin: origin.into(),
            backend: Arc::new(Stub),
        };
        assert!(iam_platform_assignment_http_router(vec![]).is_ok());
        assert!(
            iam_platform_assignment_http_router(vec![target(
                "platform.example.test",
                "https://platform.example.test",
            )])
            .is_ok()
        );
        for targets in [
            vec![
                target("platform.example.test", "https://platform.example.test"),
                target("platform.example.test", "https://platform.example.test"),
            ],
            vec![target(
                "platform.example.test",
                "https://other.example.test",
            )],
            vec![target(
                "platform.example.test",
                "http://platform.example.test",
            )],
            vec![target("", "https://platform.example.test")],
        ] {
            let error = iam_platform_assignment_http_router(targets).unwrap_err();
            assert_eq!(
                error.code,
                "IAM_PLATFORM_ASSIGNMENT_HTTP_CONFIGURATION_INVALID"
            );
            assert_eq!(
                error.message,
                "Use exact distinct registered Platform Host targets."
            );
        }
    }

    #[tokio::test]
    async fn platform_revoke_forwards_exact_command_and_headers() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = platform_router(Arc::new(PlatformProbe { seen: seen.clone() }));
        let (status, headers, body) = call_router(
            router.clone(),
            platform_request(
                "POST",
                PREVOKE,
                &[
                    ("origin", "https://platform.example.test"),
                    ("content-type", "application/json"),
                    ("idempotency-key", "platform-revoke-key-1"),
                ],
                REVOKE_BODY,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            serde_json::json!({"data": {"revoked": true}, "context": {"userId": "platform-actor"}})
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["revoke|platform.example.test|assignment-1|2|Withdraw|platform-revoke-key-1",]
        );

        let (status, _, _) = call_router(
            router.clone(),
            platform_request(
                "POST",
                PREVOKE,
                &[
                    ("origin", "https://platform.example.test"),
                    ("content-type", "application/json"),
                    ("idempotency-key", "platform-revoke-key-1"),
                    ("x-erpx-workspace-branch", "main"),
                    ("x-erpx-workspace-department", "sales"),
                    ("x-erpx-platform-assignment", "grant-a"),
                ],
                REVOKE_BODY,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(seen.lock().unwrap().len(), 2);

        let (status, headers, body) =
            call_router(router, platform_request("GET", PREVOKE, &[], "")).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(body, "");
        assert_eq!(headers[header::ALLOW], "POST");
    }

    #[tokio::test]
    async fn platform_revoke_rejections_never_reach_the_backend() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = platform_router(Arc::new(PlatformProbe { seen: seen.clone() }));
        let ok_headers: &[(&str, &str)] = &[
            ("origin", "https://platform.example.test"),
            ("content-type", "application/json"),
            ("idempotency-key", "platform-revoke-key-1"),
        ];

        let unknown_host = Request::builder()
            .method("POST")
            .uri(PREVOKE)
            .header(header::HOST, "unknown.example.test")
            .header("origin", "https://unknown.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", "platform-revoke-key-1")
            .body(Body::from(REVOKE_BODY))
            .unwrap();
        let (status, _, body) = call_router(router.clone(), unknown_host).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, NOT_FOUND_BODY);

        for headers in [
            vec![
                ("content-type", "application/json"),
                ("idempotency-key", "platform-revoke-key-1"),
            ],
            vec![
                ("origin", "https://other.example.test"),
                ("content-type", "application/json"),
                ("idempotency-key", "platform-revoke-key-1"),
            ],
        ] {
            let (status, _, body) = call_router(
                router.clone(),
                platform_request("POST", PREVOKE, &headers, REVOKE_BODY),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body, ORIGIN_BODY);
        }

        let (status, _, body) = call_router(
            router.clone(),
            platform_request(
                "POST",
                "/api/v1/platform/iam/assignments/bad%20id/revoke",
                ok_headers,
                REVOKE_BODY,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, NOT_FOUND_BODY);

        let (status, _, body) = call_router(
            router.clone(),
            platform_request(
                "POST",
                &format!("{PREVOKE}?unexpected=1"),
                ok_headers,
                REVOKE_BODY,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, MALFORMED);

        let (status, _, body) = call_router(
            router.clone(),
            platform_request(
                "POST",
                PREVOKE,
                &[
                    ("origin", "https://platform.example.test"),
                    ("content-type", "application/json"),
                ],
                REVOKE_BODY,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, KEY_BODY);

        let (status, _, body) = call_router(
            router.clone(),
            platform_request(
                "POST",
                PREVOKE,
                ok_headers,
                "{\"expectedVersion\":2,\"reason\":\"Withdraw\",\"extra\":true}",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, MALFORMED);

        let oversized = platform_request("POST", PREVOKE, ok_headers, "").map(|_| {
            Body::from(format!(
                "{{\"expectedVersion\":2,\"reason\":\"{}\"}}",
                "x".repeat(BODY_LIMIT)
            ))
        });
        let (status, _, body) = call_router(router.clone(), oversized).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, MALFORMED);

        for (name, values) in [
            ("x-erpx-workspace-department", ["sales", "people"]),
            ("x-erpx-workspace-department", ["sales", "sales"]),
            ("x-erpx-workspace-branch", ["main", "north"]),
            ("x-erpx-context-revision", ["7", "8"]),
            ("x-erpx-platform-assignment", ["grant-a", "grant-b"]),
        ] {
            let request = Request::builder()
                .method("POST")
                .uri(PREVOKE)
                .header(header::HOST, "platform.example.test")
                .header("origin", "https://platform.example.test")
                .header("content-type", "application/json")
                .header("idempotency-key", "platform-revoke-key-1")
                .header(name, values[0])
                .header(name, values[1])
                .body(Body::from(REVOKE_BODY))
                .unwrap();
            let (status, _, body) = call_router(router.clone(), request).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
            assert_eq!(body, MALFORMED, "{name}");
        }

        assert!(seen.lock().unwrap().is_empty());

        // A holding-only backend keeps the fail-closed Platform default.
        let (status, _, body) = call_router(
            platform_router(Arc::new(Stub)),
            platform_request("POST", PREVOKE, ok_headers, REVOKE_BODY),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, NOT_FOUND_BODY);
    }
}
