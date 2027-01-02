//! Owner-local HTTP ingress for the browser flow paths.
//!
//! Routes are the exact browser paths of the retained workplace route
//! (`GET flows/{kind}/{id}`, `POST flows/{kind}/{id}` assign-primary):
//! transport mirrors that route — POST origin-if-present equality against
//! the registered Holding origin, a required Idempotency-Key on POST
//! (`422 COMMAND_KEY_REQUIRED`), `422 INVALID_JSON` on unparseable bodies,
//! zod-shaped `422 VALIDATION_FAILED` on invalid kind/input, and the
//! `{data}` envelope. Session, Company authority, per-kind purchase
//! guards and the command ledger stay behind [`FlowHttpBackend`]
//! (composition); see `flow_http_postgres` for the connection port.
use crate::domain::flow_http::{AssignFlowInput, parse_assign, parse_flow_kind};
use crate::domain::routing_attention::FlowKind;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type FlowHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum FlowHttpCommand {
    Resolve {
        kind: FlowKind,
        id: String,
    },
    Assign {
        kind: FlowKind,
        id: String,
        input: AssignFlowInput,
        key: String,
    },
}

pub struct FlowHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: FlowHttpCommand,
}

#[derive(Clone, Debug)]
pub struct FlowHttpResponse {
    pub data: Value,
    /// Retained-route `command:{id,version}` acknowledgement on the
    /// native special branches (field journal/invoice, service count).
    pub command: Option<Value>,
    /// Extra response headers from those branches
    /// (`X-ERPX-Native-Flow`, `X-ERPX-Native-Count`).
    pub headers: Vec<(&'static str, &'static str)>,
}

impl FlowHttpResponse {
    pub fn data(data: Value) -> Self {
        Self {
            data,
            command: None,
            headers: Vec::new(),
        }
    }

    pub fn value(self) -> Value {
        match self.command {
            Some(command) => serde_json::json!({"data": self.data, "command": command}),
            None => serde_json::json!({"data": self.data}),
        }
    }
}

pub trait FlowHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: FlowHttpRequest<'a>) -> FlowHttpFuture<'a, FlowHttpResponse>;
}

pub struct FlowHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FlowHttpBackend>,
}

struct FlowHttpState {
    targets: BTreeMap<(String, String), FlowHttpTarget>,
}

fn malformed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        "FLOW_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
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
        if rest.is_empty()
            || rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
        {
            return false;
        }
        match rest.rsplit_once(':') {
            None => true,
            Some((host, "3443")) => host.ends_with(".erpx.localhost"),
            Some(_) => false,
        }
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}
fn bounded(reply: FlowHttpResponse) -> Response {
    let FlowHttpResponse {
        data,
        command,
        headers: extra,
    } = reply;
    let body = match command {
        Some(command) => serde_json::json!({"data": data, "command": command}),
        None => serde_json::json!({"data": data}),
    };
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
    for (name, value) in extra {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            response.headers_mut().insert(name, value);
        }
    }
    response
}
fn target<'a>(
    state: &'a FlowHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FlowHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_origin(target: &FlowHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

pub fn flow_http_router(targets: Vec<FlowHttpTarget>) -> Result<Router, BusinessError> {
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
            "/api/v1/holdings/{holding_slug}/flows/{kind}/{id}",
            get(resolve_flow).post(assign_flow),
        )
        .with_state(Arc::new(FlowHttpState {
            targets: configured,
        })))
}

async fn resolve_flow(
    State(state): State<Arc<FlowHttpState>>,
    Path((slug, kind, id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let kind = parse_flow_kind(&kind)?;
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        target
            .backend
            .execute(FlowHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: FlowHttpCommand::Resolve { kind, id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

async fn assign_flow(
    State(state): State<Arc<FlowHttpState>>,
    Path((slug, kind, id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let kind = parse_flow_kind(&kind)?;
        let key = command_key(request.headers())?;
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        if body
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|value| value != id)
        {
            return Err(malformed());
        }
        let input = parse_assign(&body)?;
        target
            .backend
            .execute(FlowHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: FlowHttpCommand::Assign {
                    kind,
                    id,
                    input,
                    key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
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
    impl FlowHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: FlowHttpRequest<'a>,
        ) -> FlowHttpFuture<'a, FlowHttpResponse> {
            Box::pin(async move {
                match &request.command {
                    FlowHttpCommand::Resolve { kind, id } => {
                        self.seen
                            .lock()
                            .unwrap()
                            .push(format!("resolve:{}:{id}", kind.as_str()));
                        Ok(FlowHttpResponse::data(
                            serde_json::json!({"kind": kind.as_str(), "id": id}),
                        ))
                    }
                    FlowHttpCommand::Assign {
                        kind,
                        id,
                        input,
                        key,
                    } => {
                        self.seen.lock().unwrap().push(format!(
                            "assign:{}:{id}:{}:{}:{}:{}",
                            kind.as_str(),
                            input.step_key,
                            input.user_id,
                            input.record_version,
                            key
                        ));
                        Ok(if *kind == FlowKind::Journal {
                            FlowHttpResponse {
                                data: serde_json::json!({"id": id, "version": input.expected_version + 1}),
                                command: Some(serde_json::json!({"id": id, "version": input.expected_version + 1})),
                                headers: vec![("X-ERPX-Native-Flow", "field-journal")],
                            }
                        } else {
                            FlowHttpResponse::data(
                                serde_json::json!({"id": id, "version": input.expected_version + 1}),
                            )
                        })
                    }
                }
            })
        }
    }

    fn target(seen: Arc<Mutex<Vec<String>>>) -> FlowHttpTarget {
        FlowHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen }),
        }
    }
    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        let router = flow_http_router(vec![target(seen)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }
    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }
    fn post(path: &str, headers: &[(&str, &str)], body: &str) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in headers {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }
    const GOOD: &str = "{\"stepKey\":\"review\",\"userId\":\"u2\",\"expectedVersion\":4,\"recordVersion\":3,\"reason\":\"Approver left\"}";

    #[tokio::test]
    async fn resolve_and_assign_envelope_is_data_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/acme/flows/order/ord-1 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"kind": "order", "id": "ord-1"}})
        );
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/flows/leave/leave-1",
                &[("Idempotency-Key", "k1")],
                GOOD,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"id": "leave-1", "version": 5}})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["resolve:order:ord-1", "assign:leave:leave-1:review:u2:3:k1"]
        );
    }

    #[tokio::test]
    async fn special_assign_carries_command_and_native_header() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen).await;
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let raw = post(
            "/api/v1/holdings/acme/flows/journal/j1",
            &[("Idempotency-Key", "k1")],
            GOOD,
        );
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        assert!(text.contains("x-erpx-native-flow: field-journal"), "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            serde_json::json!({
                "data": {"id": "j1", "version": 5},
                "command": {"id": "j1", "version": 5}
            })
        );
    }

    #[tokio::test]
    async fn assign_failures_are_fail_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // Missing Idempotency-Key.
        let (status, body) = http(
            addr,
            &post("/api/v1/holdings/acme/flows/order/o1", &[], GOOD),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "COMMAND_KEY_REQUIRED", "message": "Idempotency-Key is required."}})
        );
        // Unparseable JSON.
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/flows/order/o1",
                &[("Idempotency-Key", "k1")],
                "{nope",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "INVALID_JSON", "message": "Use valid JSON."}})
        );
        // Unknown kind.
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/acme/flows/bogus/x HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Invalid input."}})
        );
        // Schema violations: recordVersion 0 and untrimmed-short reason.
        for bad in [
            "{\"stepKey\":\"review\",\"userId\":\"u2\",\"expectedVersion\":4,\"recordVersion\":0,\"reason\":\"Approver left\"}",
            "{\"stepKey\":\"review\",\"userId\":\"u2\",\"expectedVersion\":4,\"recordVersion\":3,\"reason\":\"  ab  \"}",
        ] {
            let (status, body) = http(
                addr,
                &post(
                    "/api/v1/holdings/acme/flows/order/o1",
                    &[("Idempotency-Key", "k1")],
                    bad,
                ),
            )
            .await;
            assert_eq!(status, 422);
            assert_eq!(
                body,
                serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Invalid input."}})
            );
        }
        // Cross-origin POST.
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/flows/order/o1",
                &[
                    ("Idempotency-Key", "k1"),
                    ("Origin", "https://evil.example.test"),
                ],
                GOOD,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "ORIGIN_FORBIDDEN", "message": "Use the application origin."}})
        );
        // Unknown Holding target.
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/other/flows/order/o1 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn kind_is_validated_before_target_and_key() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // Retained TS route parses kind before holding resolution (GET)
        // and before the Idempotency-Key check (POST): bad kind wins.
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/other/flows/bogus/x HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Invalid input."}})
        );
        let (status, body) = http(
            addr,
            &post("/api/v1/holdings/acme/flows/bogus/o1", &[], GOOD),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Invalid input."}})
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn assign_rejects_conflicting_body_id() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let conflicting = "{\"id\":\"o2\",\"stepKey\":\"review\",\"userId\":\"u2\",\"expectedVersion\":4,\"recordVersion\":3,\"reason\":\"Approver left\"}";
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/flows/order/o1",
                &[("Idempotency-Key", "k1")],
                conflicting,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Invalid input."}})
        );
        assert!(seen.lock().unwrap().is_empty());
        let matching = "{\"id\":\"o1\",\"stepKey\":\"review\",\"userId\":\"u2\",\"expectedVersion\":4,\"recordVersion\":3,\"reason\":\"Approver left\"}";
        let (status, _) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/flows/order/o1",
                &[("Idempotency-Key", "k1")],
                matching,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["assign:order:o1:review:u2:3:k1"]
        );
    }

    #[test]
    fn duplicate_targets_are_configuration_invalid() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let error = flow_http_router(vec![target(seen.clone()), target(seen)])
            .err()
            .unwrap();
        assert_eq!(error.code, "FLOW_HTTP_CONFIGURATION_INVALID");
    }
}
