//! Owner-local HTTP ingress for the browser Staff approvals paths.
//!
//! Routes are the exact browser paths retained by `approvals/[[...path]]`
//! (`GET ""` queue, `POST {id}/reroute`): transport mirrors the TS
//! `staffHandler("approvals")` contract — origin-if-present equality, a
//! required Idempotency-Key on POST, `422 INVALID_JSON` on unparseable
//! bodies, zod-shaped `422 VALIDATION_FAILED` on invalid input, and the
//! `{data}` envelope (no oversight `evaluatedAt`/`approvals`/`context`).
//! Session, Company authority, the beta expense gate and the command
//! ledger stay behind [`StaffApprovalHttpBackend`] (composition).
use crate::domain::staff_approvals::StaffRerouteInput;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type StaffApprovalHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum StaffApprovalHttpCommand {
    Queue,
    Reroute {
        id: String,
        input: StaffRerouteInput,
        key: String,
    },
}

pub struct StaffApprovalHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: StaffApprovalHttpCommand,
}

#[derive(Clone, Debug)]
pub struct StaffApprovalHttpResponse {
    pub data: Value,
}

impl StaffApprovalHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait StaffApprovalHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: StaffApprovalHttpRequest<'a>,
    ) -> StaffApprovalHttpFuture<'a, StaffApprovalHttpResponse>;
}

pub struct StaffApprovalHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn StaffApprovalHttpBackend>,
}

struct StaffApprovalHttpState {
    targets: BTreeMap<(String, String), StaffApprovalHttpTarget>,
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
        "STAFF_APPROVAL_CONFIGURATION_INVALID",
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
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
    state: &'a StaffApprovalHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a StaffApprovalHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_origin(
    target: &StaffApprovalHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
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

pub fn staff_approval_http_router(
    targets: Vec<StaffApprovalHttpTarget>,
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
        .route("/api/v1/holdings/{holding_slug}/approvals", get(read_queue))
        .route(
            "/api/v1/holdings/{holding_slug}/approvals/{id}/reroute",
            post(command_reroute),
        )
        .with_state(Arc::new(StaffApprovalHttpState {
            targets: configured,
        })))
}

async fn read_queue(
    State(state): State<Arc<StaffApprovalHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let headers = request.headers().clone();
        target
            .backend
            .execute(StaffApprovalHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: StaffApprovalHttpCommand::Queue,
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
    impl StaffApprovalHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: StaffApprovalHttpRequest<'a>,
        ) -> StaffApprovalHttpFuture<'a, StaffApprovalHttpResponse> {
            Box::pin(async move {
                match &request.command {
                    StaffApprovalHttpCommand::Queue => {
                        self.seen.lock().unwrap().push("queue".into());
                        Ok(StaffApprovalHttpResponse {
                            data: serde_json::json!([{
                                "id": "inst-1", "record_type": "legal", "insertion_order": 7,
                                "approver_user_id": null, "phase": "request"
                            }]),
                        })
                    }
                    StaffApprovalHttpCommand::Reroute { id, input, key } => {
                        self.seen.lock().unwrap().push(format!(
                            "reroute:{id}:{}:{}:{}",
                            input.expected_version, key, input.reason
                        ));
                        Ok(StaffApprovalHttpResponse {
                            data: serde_json::json!({
                                "id": "rec-1", "instanceId": id, "version": input.expected_version + 1
                            }),
                        })
                    }
                }
            })
        }
    }

    fn target(seen: Arc<Mutex<Vec<String>>>) -> StaffApprovalHttpTarget {
        StaffApprovalHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen }),
        }
    }
    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        let router = staff_approval_http_router(vec![target(seen)]).unwrap();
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
    const GOOD: &str = "{\"expectedVersion\":4,\"instanceVersion\":3,\"approverUserId\":\"u2\",\"reason\":\"  Approver left  \"}";

    #[tokio::test]
    async fn queue_and_reroute_envelope_is_data_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/acme/approvals HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": [{
                "id": "inst-1", "record_type": "legal", "insertion_order": 7,
                "approver_user_id": null, "phase": "request"
            }]})
        );
        assert!(body.get("context").is_none());
        assert!(body.get("evaluatedAt").is_none());
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/approvals/inst-1/reroute",
                &[
                    ("Idempotency-Key", "key-1"),
                    ("Origin", "https://acme.example.test"),
                ],
                GOOD,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"id": "rec-1", "instanceId": "inst-1", "version": 5}})
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "queue".to_owned(),
                "reroute:inst-1:4:key-1:Approver left".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn reroute_validation_matches_ts_status_and_codes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let path = "/api/v1/holdings/acme/approvals/inst-1/reroute";
        // Missing key (TS checks before parsing the body).
        let (status, body) = http(addr, &post(path, &[], GOOD)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "COMMAND_KEY_REQUIRED", "message": "Idempotency-Key is required."}})
        );
        // Unparseable JSON.
        let (status, body) = http(addr, &post(path, &[("Idempotency-Key", "k")], "{nope")).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "INVALID_JSON", "message": "Use valid JSON."}})
        );
        // Zod-shaped failures, first issue only.
        let (status, body) = http(
            addr,
            &post(path, &[("Idempotency-Key", "k")], "{\"expectedVersion\":0,\"instanceVersion\":3,\"approverUserId\":\"u\",\"reason\":\"abc\"}"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Number must be greater than 0"}})
        );
        // Foreign origin and unknown target fail before the backend.
        let (status, body) = http(
            addr,
            &post(
                path,
                &[
                    ("Idempotency-Key", "k"),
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
        // Foreign origin is rejected before the key check (TS order).
        let (status, body) = http(
            addr,
            &post(path, &[("Origin", "https://evil.example.test")], GOOD),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "ORIGIN_FORBIDDEN", "message": "Use the application origin."}})
        );
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/other/approvals HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );
        // Unknown target resolves before the command-key check.
        let (status, body) = http(
            addr,
            &post("/api/v1/holdings/other/approvals/inst-1/reroute", &[], GOOD),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );
        assert!(seen.lock().unwrap().is_empty());
    }
}

async fn command_reroute(
    State(state): State<Arc<StaffApprovalHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let key = command_key(request.headers())?;
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let input = StaffRerouteInput::parse(&body)?;
        target
            .backend
            .execute(StaffApprovalHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: StaffApprovalHttpCommand::Reroute { id, input, key },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}
