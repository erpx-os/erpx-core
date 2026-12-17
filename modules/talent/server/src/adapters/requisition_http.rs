//! Native Talent requisition HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded
//! requisition path, one strict JSON command and business-error mapping. Normal
//! Account session resolution, selected Company/branch/department scope,
//! purchase admission and the serializable owner unit remain composition
//! responsibilities behind [`TalentRequisitionHttpBackend`].
use crate::domain::requisition::{request_invalid, requisition_not_found};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;

pub type TalentRequisitionHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum TalentRequisitionHttpCommand {
    Workspace,
    Detail {
        requisition_id: String,
    },
    Create {
        body: Value,
        idempotency_key: String,
    },
    Change {
        requisition_id: String,
        body: Value,
        idempotency_key: String,
    },
}

pub struct TalentRequisitionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: TalentRequisitionHttpCommand,
}

#[derive(Clone, Debug)]
pub struct TalentRequisitionHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl TalentRequisitionHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub struct TalentRequisitionPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: String,
    pub values: Vec<Value>,
    pub sql: String,
    pub guard: bool,
    pub write: bool,
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or purchase.
pub trait TalentRequisitionHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: TalentRequisitionHttpRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse>;

    fn plan_execute<'a>(
        &'a self,
        _request: TalentRequisitionPlanRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        Box::pin(async move { Err(plan_unavailable()) })
    }
}

pub struct TalentRequisitionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn TalentRequisitionHttpBackend>,
}

struct TalentRequisitionHttpState {
    targets: BTreeMap<(String, String), TalentRequisitionHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "TALENT_REQUISITION_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_COMMAND_PLAN_UNAVAILABLE",
        "The Talent command plan execution is unavailable.",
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
    state: &'a TalentRequisitionHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TalentRequisitionHttpTarget, BusinessError> {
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
                "Idempotency-Key is required for this Talent requisition command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

pub fn talent_requisition_http_router(
    targets: Vec<TalentRequisitionHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/talent/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/talent/requisitions",
            get(read_workspace).post(create_requisition),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/talent/requisitions/{requisition_id}",
            get(read_detail).post(change_requisition),
        )
        .with_state(Arc::new(TalentRequisitionHttpState {
            targets: configured,
        })))
}

/// One owner plan request. `kind` is an owner allow-listed discriminator;
/// `values` are positional arguments, never SQL text. `guard` selects the
/// assertion registry instead of the read registry; `write` selects the
/// write registry instead of both (the two discriminators are exclusive).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnerReadCommand {
    kind: String,
    values: Vec<Value>,
    #[serde(default)]
    guard: bool,
    #[serde(default)]
    write: bool,
}

/// Execute an owner-owned caller-unit read, assertion or write. No SQL is
/// accepted from the wire: the allow-listed `kind` resolves to the exact
/// statement in the native Talent registry for the selected branch (read,
/// guard or write), and the backend executes it with the full payload on its
/// owner unit. Unknown targets stay not-found; unknown kinds and wrong bind
/// counts stay malformed before any execution.
async fn plan_read(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        ensure_no_query(&request)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let command: OwnerReadCommand = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let (sql, binds) = if command.write {
            if command.guard {
                return Err(malformed());
            }
            let statement = crate::adapters::native_talent_write_sql::write_statement(&command.kind)
                .ok_or_else(malformed)?;
            (statement.sql.to_owned(), statement.bind_count)
        } else if command.guard {
            match crate::adapters::native_talent_read_sql::guard_condition(&command.kind) {
                Some(guard) => (guard.condition.to_owned(), guard.bind_count),
                None => crate::adapters::native_talent_read_sql::witness_guard_condition(
                    &command.kind,
                )
                .ok_or_else(malformed)?,
            }
        } else {
            let statement = crate::adapters::native_talent_read_sql::read_statement(&command.kind)
                .ok_or_else(malformed)?;
            (statement.sql.to_owned(), statement.bind_count)
        };
        if command.values.len() != binds {
            return Err(malformed());
        }
        target
            .backend
            .plan_execute(TalentRequisitionPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: command.kind,
                values: command.values,
                sql,
                guard: command.guard,
                write: command.write,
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
    State(state): State<Arc<TalentRequisitionHttpState>>,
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
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Workspace,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_detail(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path((slug, requisition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&requisition_id) {
            return Err(requisition_not_found());
        }
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Detail { requisition_id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn create_requisition(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Create {
                    body,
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

async fn change_requisition(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path((slug, requisition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&requisition_id) {
            return Err(requisition_not_found());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Change {
                    requisition_id,
                    body,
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
    use serde_json::json;
    use std::sync::Mutex;

    type Seen = Arc<Mutex<Option<(String, Vec<Value>, String, bool, bool)>>>;

    struct Probe {
        seen: Seen,
    }

    impl TalentRequisitionHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            _request: TalentRequisitionHttpRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            Box::pin(async move { Err(malformed()) })
        }

        fn plan_execute<'a>(
            &'a self,
            request: TalentRequisitionPlanRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            *self.seen.lock().unwrap() = Some((
                request.kind,
                request.values,
                request.sql,
                request.guard,
                request.write,
            ));
            Box::pin(async move {
                Ok(TalentRequisitionHttpResponse {
                    data: json!({"rows": [{"id": "app-1"}]}),
                    context: json!({"holding": "acme"}),
                })
            })
        }
    }

    struct Noop;

    impl TalentRequisitionHttpBackend for Noop {
        fn execute<'a>(
            &'a self,
            _request: TalentRequisitionHttpRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            Box::pin(async move { Err(malformed()) })
        }
    }

    fn target(backend: Arc<dyn TalentRequisitionHttpBackend>) -> TalentRequisitionHttpTarget {
        TalentRequisitionHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    async fn serve_router(router: Router) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (port, server)
    }

    async fn http(port: u16, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(body: &str, host: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/talent/command-plan HTTP/1.1\r\n\
             Host: {host}\r\nAccept: application/json\r\nConnection: close\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n\
             {body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn command_plan_executes_through_backend_with_full_payload() {
        let seen: Seen = Arc::new(Mutex::new(None));
        let probe = Probe { seen: seen.clone() };
        let router = talent_requisition_http_router(vec![target(Arc::new(probe))]).unwrap();
        let (port, server) = serve_router(router).await;
        let body = r#"{"kind":"talent_rd_offers","values":["app-1"]}"#;
        let (status, reply) = http(port, post(body, "acme.example.test")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(reply["data"]["rows"][0]["id"], "app-1");
        assert_eq!(reply["context"]["holding"], "acme");
        let recorded = seen.lock().unwrap().clone().expect("backend executed");
        assert_eq!(recorded.0, "talent_rd_offers");
        assert_eq!(recorded.1, vec![json!("app-1")]);
        assert_eq!(
            recorded.2, "SELECT * FROM talent_offers WHERE application_id=?"
        );
        assert!(!recorded.3 && !recorded.4);
    }

    #[tokio::test]
    async fn command_plan_guard_and_write_payloads_reach_the_backend() {
        let seen: Seen = Arc::new(Mutex::new(None));
        let probe = Probe { seen: seen.clone() };
        let router = talent_requisition_http_router(vec![target(Arc::new(probe))]).unwrap();
        let (port, server) = serve_router(router).await;
        let guard_body = r#"{"kind":"talent_gd_hire_not_consumed","values":["handoff-1"],"guard":true}"#;
        let (status, _) = http(port, post(guard_body, "acme.example.test")).await;
        assert_eq!(status, 200);
        let recorded = seen.lock().unwrap().clone().expect("guard executed");
        assert_eq!(recorded.0, "talent_gd_hire_not_consumed");
        assert!(recorded.2.starts_with("NOT EXISTS"));
        assert!(recorded.3 && !recorded.4);
        let write_body = r#"{"kind":"talent_write_attachment_version_candidate","values":[1,"cand-1",1],"write":true}"#;
        let (status, _) = http(port, post(write_body, "acme.example.test")).await;
        server.abort();
        assert_eq!(status, 200);
        let recorded = seen.lock().unwrap().clone().expect("write executed");
        assert_eq!(recorded.0, "talent_write_attachment_version_candidate");
        assert!(recorded.2.starts_with("UPDATE talent_candidates"));
        assert!(!recorded.3 && recorded.4);
    }

    #[tokio::test]
    async fn command_plan_rejects_before_execution_and_preserves_not_found() {
        let seen: Seen = Arc::new(Mutex::new(None));
        let probe = Probe { seen: seen.clone() };
        let router = talent_requisition_http_router(vec![target(Arc::new(probe))]).unwrap();
        let (port, server) = serve_router(router).await;
        for (body, host, want) in [
            (
                r#"{"kind":"SELECT * FROM talent_offers","values":[]}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_rd_offers","values":[]}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_gd_hire_not_consumed","values":["h"],"guard":true,"write":true}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
                "other.example.test",
                404,
            ),
        ] {
            let (status, _) = http(port, post(body, host)).await;
            assert_eq!(status, want, "{body} {host}");
        }
        server.abort();
        assert!(seen.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn command_plan_without_executor_fails_closed_unavailable() {
        let router = talent_requisition_http_router(vec![target(Arc::new(Noop))]).unwrap();
        let (port, server) = serve_router(router).await;
        let body = r#"{"kind":"talent_rd_offers","values":["app-1"]}"#;
        let (status, reply) = http(port, post(body, "acme.example.test")).await;
        let (missing_status, _) = http(port, post(body, "other.example.test")).await;
        server.abort();
        assert_eq!(status, 503);
        assert_eq!(reply["error"]["code"], "TALENT_COMMAND_PLAN_UNAVAILABLE");
        assert_eq!(missing_status, 404);
    }
}
