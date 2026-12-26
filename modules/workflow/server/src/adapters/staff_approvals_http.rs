//! Owner-local HTTP ingress for the browser Staff approvals paths.
//!
//! Mirrors the TS `approvals/[[...path]]` route plus `staffHandler`:
//! `GET` on any subpath returns the queue with no Origin gate. `POST`
//! dispatch: exact `{id}/reroute` first tries the native task command
//! (JSON parsed before the origin/key gates, key defaulting to `""`;
//! only `APPROVAL_INSTANCE_NOT_FOUND` falls back to the retained reroute,
//! native-unavailable codes map to `503 NATIVE_APPROVAL_REROUTE_UNAVAILABLE`);
//! `{id}/reroute/...` goes straight to the retained reroute; every other
//! POST runs origin-if-present, required-key and JSON gates, then the
//! `404 "Staff action not found."` envelope. Unparseable bodies fail as
//! uniform `422 INVALID_JSON` (superseding the TS throw), invalid input
//! as zod-shaped `422 VALIDATION_FAILED`, successes use the `{data}`
//! envelope (no oversight `evaluatedAt`/`approvals`/`context`). Session,
//! Company authority, the beta expense gate and the command ledger stay
//! behind [`StaffApprovalHttpBackend`] (composition).
use crate::domain::staff_approvals::StaffRerouteInput;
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
const COMPANY_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-company");
const HOLDING_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-holding");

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
    /// Native task reroute attempt (`task.approval.reroute` only), mirroring
    /// the TS route intercept: the HTTP layer already parsed the JSON body
    /// and defaulted a missing key to `""`, before any origin/key gate. The
    /// backend must try ONLY the native task command and fail with
    /// `APPROVAL_INSTANCE_NOT_FOUND` when the instance is not a task
    /// approval; this layer then falls back to the retained reroute above.
    TaskReroute {
        id: String,
        body: Value,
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
fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
}
fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff action not found.",
    )
}
fn task_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_APPROVAL_REROUTE_UNAVAILABLE",
        "The native Approval owner is unavailable.",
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
    let found = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    for name in [COMPANY_HEADER, HOLDING_HEADER] {
        unique_header(headers, name)?;
    }
    Ok(found)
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
        .route(
            "/api/v1/holdings/{holding_slug}/approvals",
            get(read_queue).post(command_post),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/approvals/{*path}",
            get(read_queue_wild).post(command_post_wild),
        )
        .with_state(Arc::new(StaffApprovalHttpState {
            targets: configured,
        })))
}

async fn run_queue(
    state: &StaffApprovalHttpState,
    slug: &str,
    headers: HeaderMap,
) -> Result<StaffApprovalHttpResponse, BusinessError> {
    let target = target(state, &headers, slug)?;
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

/// TS GET has no Origin gate and ignores the subpath (bare queue).
async fn read_queue(
    State(state): State<Arc<StaffApprovalHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    reply(run_queue(&state, &slug, request.headers().clone()).await)
}

async fn read_queue_wild(
    State(state): State<Arc<StaffApprovalHttpState>>,
    Path((slug, _path)): Path<(String, String)>,
    request: Request,
) -> Response {
    reply(run_queue(&state, &slug, request.headers().clone()).await)
}

fn reply(result: Result<StaffApprovalHttpResponse, BusinessError>) -> Response {
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn run_reroute(
    state: &StaffApprovalHttpState,
    slug: &str,
    headers: &HeaderMap,
    id: String,
    input: StaffRerouteInput,
    key: String,
) -> Result<StaffApprovalHttpResponse, BusinessError> {
    let target = target(state, headers, slug)?;
    target
        .backend
        .execute(StaffApprovalHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            command: StaffApprovalHttpCommand::Reroute { id, input, key },
        })
        .await
}

async fn run_task_reroute(
    state: &StaffApprovalHttpState,
    slug: &str,
    headers: &HeaderMap,
    id: String,
    body: Value,
    key: String,
) -> Result<StaffApprovalHttpResponse, BusinessError> {
    let target = target(state, headers, slug)?;
    target
        .backend
        .execute(StaffApprovalHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            command: StaffApprovalHttpCommand::TaskReroute { id, body, key },
        })
        .await
}

async fn json_body(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid_json())?;
    serde_json::from_slice(&bytes).map_err(|_| invalid_json())
}

async fn dispatch_post(
    state: &StaffApprovalHttpState,
    slug: &str,
    rest: &str,
    request: Request,
) -> Result<StaffApprovalHttpResponse, BusinessError> {
    let headers = request.headers().clone();
    let found = target(state, &headers, slug)?;
    let segs: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else {
        rest.split('/').collect()
    };
    let id = (segs.len() >= 2 && segs[1] == "reroute" && !segs[0].is_empty())
        .then(|| segs[0].to_owned());
    if segs.len() == 2
        && let Some(id) = id
    {
        let key = unique_header(&headers, KEY_HEADER)?
            .unwrap_or_default()
            .to_owned();
        let body = json_body(request).await?;
        return match run_task_reroute(state, slug, &headers, id.clone(), body.clone(), key).await {
            Ok(reply) => Ok(reply),
            Err(error) if error.code == "APPROVAL_INSTANCE_NOT_FOUND" => {
                ensure_origin(found, &headers)?;
                let key = command_key(&headers)?;
                let input = StaffRerouteInput::parse(&body)?;
                run_reroute(state, slug, &headers, id, input, key).await
            }
            Err(error)
                if error.code == "NATIVE_OPERATIONS_UNAVAILABLE"
                    || error.code == "NATIVE_OPERATIONS_CONFIGURATION_INVALID" =>
            {
                Err(task_unavailable())
            }
            Err(error) => Err(error),
        };
    }
    ensure_origin(found, &headers)?;
    let key = command_key(&headers)?;
    let body = json_body(request).await?;
    match id {
        Some(id) => {
            let input = StaffRerouteInput::parse(&body)?;
            run_reroute(state, slug, &headers, id, input, key).await
        }
        None => Err(action_not_found()),
    }
}

async fn command_post(
    State(state): State<Arc<StaffApprovalHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    reply(dispatch_post(&state, &slug, "", request).await)
}

async fn command_post_wild(
    State(state): State<Arc<StaffApprovalHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    reply(dispatch_post(&state, &slug, &rest, request).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone, Copy)]
    enum TaskMode {
        Fallback,
        Ok,
        Unavailable,
        ConfigInvalid,
        Conflict,
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        task: TaskMode,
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
                    StaffApprovalHttpCommand::TaskReroute { id, body, key } => {
                        let reason = body
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        self.seen
                            .lock()
                            .unwrap()
                            .push(format!("task-reroute:{id}:{key}:{reason}"));
                        match self.task {
                            TaskMode::Ok => Ok(StaffApprovalHttpResponse {
                                data: serde_json::json!({
                                    "id": "rec-9", "instanceId": id, "version": 9
                                }),
                            }),
                            TaskMode::Fallback => Err(BusinessError::new(
                                FailureKind::NotFound,
                                "APPROVAL_INSTANCE_NOT_FOUND",
                                "The approval instance is not available.",
                            )),
                            TaskMode::Unavailable => Err(BusinessError::new(
                                FailureKind::Unavailable,
                                "NATIVE_OPERATIONS_UNAVAILABLE",
                                "The native Operations service is unavailable.",
                            )),
                            TaskMode::ConfigInvalid => Err(BusinessError::new(
                                FailureKind::Unavailable,
                                "NATIVE_OPERATIONS_CONFIGURATION_INVALID",
                                "Operations transport is misconfigured.",
                            )),
                            TaskMode::Conflict => Err(BusinessError::new(
                                FailureKind::Conflict,
                                "TASK_REROUTE_CONFLICT",
                                "Conflicting task reroute.",
                            )),
                        }
                    }
                }
            })
        }
    }

    fn target_mode(seen: Arc<Mutex<Vec<String>>>, task: TaskMode) -> StaffApprovalHttpTarget {
        StaffApprovalHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen, task }),
        }
    }
    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        start_mode(seen, TaskMode::Fallback).await
    }
    async fn start_mode(seen: Arc<Mutex<Vec<String>>>, task: TaskMode) -> std::net::SocketAddr {
        let router = staff_approval_http_router(vec![target_mode(seen, task)]).unwrap();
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
        // Exact reroute tries the native task command first; the probe's
        // APPROVAL_INSTANCE_NOT_FOUND falls back to the retained reroute.
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "queue".to_owned(),
                "task-reroute:inst-1:key-1:  Approver left  ".to_owned(),
                "reroute:inst-1:4:key-1:Approver left".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn staff_paths_are_not_registered() {
        // Standalone split (r15w35 f.3): this router owns approvals
        // only; staff paths belong to the work-projection staff router.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        for path in [
            "/api/v1/holdings/acme/staff",
            "/api/v1/holdings/acme/staff/settings",
        ] {
            let (status, _) = http(addr, &get(path, &[])).await;
            assert_eq!(status, 404, "staff must not be registered here: {path}");
        }
        assert!(seen.lock().unwrap().is_empty());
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
        // Every parseable exact-reroute POST above attempted the native task
        // command first (key defaulting to ""); the retained reroute was
        // never reached because a gate or zod failed during the fallback.
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "task-reroute:inst-1::  Approver left  ".to_owned(),
                "task-reroute:inst-1:k:abc".to_owned(),
                "task-reroute:inst-1:k:  Approver left  ".to_owned(),
                "task-reroute:inst-1::  Approver left  ".to_owned()
            ]
        );
    }

    fn get(path: &str, headers: &[(&str, &str)]) -> String {
        let mut raw =
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n");
        for (name, value) in headers {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw
    }

    #[tokio::test]
    async fn wild_get_queue_ignores_subpath_and_origin() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        for (path, headers) in [
            (
                "/api/v1/holdings/acme/approvals/anything/deep",
                vec![("Origin", "https://evil.example.test")],
            ),
            (
                "/api/v1/holdings/acme/approvals",
                vec![("Origin", "https://evil.example.test")],
            ),
        ] {
            let (status, body) = http(addr, &get(path, &headers)).await;
            assert_eq!(status, 200);
            assert_eq!(body["data"][0]["id"], "inst-1");
        }
        assert_eq!(*seen.lock().unwrap(), vec!["queue".to_owned(); 2]);
    }

    #[tokio::test]
    async fn post_fallthrough_runs_gates_then_action_not_found() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        for path in [
            "/api/v1/holdings/acme/approvals",
            "/api/v1/holdings/acme/approvals/inst-1",
            "/api/v1/holdings/acme/approvals/inst-1/bogus",
        ] {
            let (status, body) = http(addr, &post(path, &[("Idempotency-Key", "k")], GOOD)).await;
            assert_eq!(status, 404);
            assert_eq!(
                body,
                serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Staff action not found."}})
            );
        }
        // The retained gates still run before the action 404.
        let (status, body) = http(
            addr,
            &post("/api/v1/holdings/acme/approvals/inst-1/bogus", &[], GOOD),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/approvals/inst-1/bogus",
                &[
                    ("Idempotency-Key", "k"),
                    ("Origin", "https://evil.example.test"),
                ],
                GOOD,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, body) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/approvals/inst-1/bogus",
                &[("Idempotency-Key", "k")],
                "{nope",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn task_reroute_precedes_retained_gates() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start_mode(seen.clone(), TaskMode::Ok).await;
        let path = "/api/v1/holdings/acme/approvals/inst-1/reroute";
        // No Origin and no key: the task attempt still runs (key defaults "").
        let (status, body) = http(addr, &post(path, &[], GOOD)).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"id": "rec-9", "instanceId": "inst-1", "version": 9}})
        );
        // JSON is parsed before the retained key gate on this path.
        let (status, body) = http(addr, &post(path, &[], "{nope")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        // Longer reroute subpaths skip the task attempt (retained-only).
        let deep = format!("{path}/extra");
        let (status, body) = http(addr, &post(&deep, &[], GOOD)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, body) = http(addr, &post(&deep, &[("Idempotency-Key", "k")], GOOD)).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"id": "rec-1", "instanceId": "inst-1", "version": 5}})
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "task-reroute:inst-1::  Approver left  ".to_owned(),
                "reroute:inst-1:4:k:Approver left".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn task_unavailable_maps_to_503_and_other_errors_pass_through() {
        let path = "/api/v1/holdings/acme/approvals/inst-1/reroute";
        for mode in [TaskMode::Unavailable, TaskMode::ConfigInvalid] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let addr = start_mode(seen, mode).await;
            let (status, body) = http(addr, &post(path, &[("Idempotency-Key", "k")], GOOD)).await;
            assert_eq!(status, 503);
            assert_eq!(
                body,
                serde_json::json!({"error": {"code": "NATIVE_APPROVAL_REROUTE_UNAVAILABLE", "message": "The native Approval owner is unavailable."}})
            );
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start_mode(seen, TaskMode::Conflict).await;
        let (status, body) = http(addr, &post(path, &[("Idempotency-Key", "k")], GOOD)).await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "TASK_REROUTE_CONFLICT", "message": "Conflicting task reroute."}})
        );
    }

    #[tokio::test]
    async fn duplicate_company_headers_rejected_before_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let clash = [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-company", "company-2"),
        ];
        let (status, body) = http(addr, &get("/api/v1/holdings/acme/approvals", &clash)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "VALIDATION_FAILED", "message": "Invalid input."}})
        );
        let path = "/api/v1/holdings/acme/approvals/inst-1/reroute";
        let (status, body) = http(
            addr,
            &post(
                path,
                &[
                    ("Idempotency-Key", "k"),
                    ("x-erpx-context-company", "company-1"),
                    ("x-erpx-context-company", "company-2"),
                ],
                GOOD,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        let (status, _) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/approvals",
                &[
                    ("x-erpx-context-holding", "acme"),
                    ("x-erpx-context-holding", "other"),
                ],
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
        let (status, body) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/approvals",
                &[("x-erpx-context-company", "company-1")],
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["id"], "inst-1");
        assert_eq!(*seen.lock().unwrap(), vec!["queue".to_owned()]);
    }
}
