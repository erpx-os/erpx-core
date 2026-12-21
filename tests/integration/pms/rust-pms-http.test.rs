//! Native PMS room-board HTTP transport facts over a real loopback listener.
use erpx_platform_runtime_server::public::http_support::{
    Router, serde_json::Value, serde_json::json, serve,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pms_server::public::pms_http::{
    PmsHttpBackend, PmsHttpFrontDeskRequest, PmsHttpFuture, PmsHttpReadRequest,
    PmsHttpRefundContextRequest, PmsHttpRefundRequest, PmsHttpResponse, PmsHttpTarget,
    parse_refund_command, pms_http_router,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

struct Backend {
    reads: AtomicUsize,
    seen: std::sync::Mutex<Vec<String>>,
    fail: Option<BusinessError>,
}
impl Backend {
    fn new() -> Self {
        Self {
            reads: AtomicUsize::new(0),
            seen: std::sync::Mutex::new(Vec::new()),
            fail: None,
        }
    }
    fn failing(error: BusinessError) -> Self {
        Self {
            fail: Some(error),
            ..Self::new()
        }
    }
}
impl PmsHttpBackend for Backend {
    fn read<'a>(&'a self, request: PmsHttpReadRequest<'a>) -> PmsHttpFuture<'a, PmsHttpResponse> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            request.host,
            request.holding_slug,
            request.selection.section.as_str(),
            request.selection.property_id.as_deref().unwrap_or("-"),
            request.selection.status,
            request.selection.q,
            request.selection.page,
            request.selection.selected_id.as_deref().unwrap_or("-"),
            request.selection.from.as_deref().unwrap_or("-"),
            request.selection.to.as_deref().unwrap_or("-")
        ));
        Box::pin(async move {
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(PmsHttpResponse {
                data: json!({"properties": [], "snapshot": null}),
                context: json!({"userId": "user"}),
            })
        })
    }
    fn front_desk<'a>(
        &'a self,
        request: PmsHttpFrontDeskRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(format!(
            "front:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            request.host,
            request.holding_slug,
            request.selection.status,
            request.selection.property_id.as_deref().unwrap_or("-"),
            request.selection.q,
            request.selection.page,
            request.selection.selected_id.as_deref().unwrap_or("-"),
            request.selection.from.as_deref().unwrap_or("-"),
            request.selection.to.as_deref().unwrap_or("-")
        ));
        Box::pin(async move {
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(PmsHttpResponse {
                data: json!({"properties": [], "snapshot": null}),
                context: json!({"userId": "user"}),
            })
        })
    }
    fn refund_context<'a>(
        &'a self,
        request: PmsHttpRefundContextRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(format!(
            "refund:{}:{}:{}",
            request.host, request.holding_slug, request.selection.request_id
        ));
        Box::pin(async move {
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(PmsHttpResponse {
                data: json!({"id": "req-1", "property_id": "prop-1"}),
                context: json!({"userId": "user"}),
            })
        })
    }
    fn refund<'a>(
        &'a self,
        request: PmsHttpRefundRequest<'a>,
    ) -> PmsHttpFuture<'a, PmsHttpResponse> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(format!(
            "refund-cmd:{}:{}:{}:{}",
            request.host, request.holding_slug, request.action, request.command
        ));
        Box::pin(async move {
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(PmsHttpResponse {
                data: json!({"ok": true, "action": request.action}),
                context: json!({"userId": "user"}),
            })
        })
    }
}

/// A room-board-only backend must not accidentally serve the front desk.
struct BoardOnlyBackend;
impl PmsHttpBackend for BoardOnlyBackend {
    fn read<'a>(&'a self, _request: PmsHttpReadRequest<'a>) -> PmsHttpFuture<'a, PmsHttpResponse> {
        Box::pin(async {
            Ok(PmsHttpResponse {
                data: json!({"properties": [], "snapshot": null}),
                context: json!({"userId": "user"}),
            })
        })
    }
}

fn router(backend: Arc<Backend>) -> Router {
    pms_http_router(vec![PmsHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
}
async fn start(backend: Arc<Backend>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        serve(listener, router(backend)).await.unwrap();
    });
    (address, task)
}
async fn call(address: std::net::SocketAddr, path: &str) -> (u16, Value, String) {
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n");
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let response = String::from_utf8_lossy(&bytes);
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap();
    (
        status,
        serde_json::from_str(body).unwrap_or(Value::Null),
        head.to_owned(),
    )
}
async fn call_post(
    address: std::net::SocketAddr,
    path: &str,
    body: &str,
) -> (u16, Value, String) {
    call_post_headers(address, path, body, true, true).await
}
async fn call_post_headers(
    address: std::net::SocketAddr,
    path: &str,
    body: &str,
    origin: bool,
    content_type: bool,
) -> (u16, Value, String) {
    let mut head = format!("POST {path} HTTP/1.1\r\nHost: acme.example.test\r\n");
    if origin {
        head.push_str("Origin: https://acme.example.test\r\n");
    }
    if content_type {
        head.push_str("Content-Type: application/json\r\n");
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let request = format!("{head}{body}");
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let response = String::from_utf8_lossy(&bytes);
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap();
    (
        status,
        serde_json::from_str(body).unwrap_or(Value::Null),
        head.to_owned(),
    )
}

#[tokio::test]
async fn actual_router_retains_registered_target_selection_and_private_headers() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, head) = call(
        address,
        "/api/v1/holdings/acme/pms/rooms?section=housekeeping&property=property-1&status=dirty&q=Suite&building=Main&floor=1&typeId=type-1&page=2&selectedId=room-1&from=2026-11-01&to=2026-11-10",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(value["context"]["userId"], "user");
    assert!(head.contains("cache-control: private, no-store"));
    assert!(head.contains("referrer-policy: no-referrer"));
    assert!(head.contains("x-content-type-options: nosniff"));
    assert_eq!(
        backend.seen.lock().unwrap().as_slice(),
        [
            "acme.example.test:acme:housekeeping:property-1:dirty:Suite:2:room-1:2026-11-01:2026-11-10"
        ]
    );
    task.abort();
}

#[tokio::test]
async fn unknown_targets_duplicate_or_malformed_queries_are_rejected_before_the_backend() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    for (path, expected) in [
        ("/api/v1/holdings/other/pms/rooms", 404),
        (
            "/api/v1/holdings/acme/pms/rooms?property=one&property=two",
            422,
        ),
        ("/api/v1/holdings/acme/pms/rooms?section=reports", 422),
        ("/api/v1/holdings/acme/pms/rooms?page=not-a-number", 422),
        ("/api/v1/holdings/acme/pms/rooms?page=10001", 422),
        ("/api/v1/holdings/acme/pms/rooms?from=2026-11-01", 422),
        (
            "/api/v1/holdings/acme/pms/rooms?from=2026-11-10&to=2026-11-01",
            422,
        ),
        ("/api/v1/holdings/acme/pms/rooms?property=%ZZ", 422),
        ("/api/v1/holdings/acme/pms/rooms?property=", 422),
        ("/api/v1/holdings/acme/pms/rooms?unknown=value", 422),
    ] {
        let (status, value, _) = call(address, path).await;
        assert_eq!(status, expected, "{path} returned {value}");
    }
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn backend_business_errors_map_to_bounded_statuses() {
    let backend = Arc::new(Backend::failing(BusinessError::new(
        FailureKind::Conflict,
        "PMS_RECORD_CHANGED",
        "Review the current hotel state.",
    )));
    let (address, task) = start(backend).await;
    let (status, value, _) = call(address, "/api/v1/holdings/acme/pms/rooms").await;
    assert_eq!(status, 409);
    assert_eq!(value["error"]["code"], "PMS_RECORD_CHANGED");
    task.abort();
}

#[tokio::test]
async fn front_desk_router_retains_registered_target_queue_and_private_headers() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, head) = call(
        address,
        "/api/v1/holdings/acme/pms/front-desk?status=arrivals&property=property-1&q=Guest&page=1&selectedId=stay-1&from=2026-11-01&to=2026-11-10",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(value["context"]["userId"], "user");
    assert!(head.contains("cache-control: private, no-store"));
    assert!(head.contains("referrer-policy: no-referrer"));
    assert!(head.contains("x-content-type-options: nosniff"));
    assert_eq!(
        backend.seen.lock().unwrap().as_slice(),
        ["front:acme.example.test:acme:arrivals:property-1:Guest:1:stay-1:2026-11-01:2026-11-10"]
    );
    task.abort();
}

#[tokio::test]
async fn front_desk_rejects_unknown_targets_and_malformed_queries_before_the_backend() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    for (path, expected) in [
        ("/api/v1/holdings/other/pms/front-desk", 404),
        (
            "/api/v1/holdings/acme/pms/front-desk?property=one&property=two",
            422,
        ),
        (
            "/api/v1/holdings/acme/pms/front-desk?status=payment_pending",
            422,
        ),
        (
            "/api/v1/holdings/acme/pms/front-desk?page=not-a-number",
            422,
        ),
        ("/api/v1/holdings/acme/pms/front-desk?page=10001", 422),
        ("/api/v1/holdings/acme/pms/front-desk?from=2026-11-01", 422),
        (
            "/api/v1/holdings/acme/pms/front-desk?from=2026-11-10&to=2026-11-01",
            422,
        ),
        ("/api/v1/holdings/acme/pms/front-desk?property=%ZZ", 422),
        ("/api/v1/holdings/acme/pms/front-desk?property=", 422),
        ("/api/v1/holdings/acme/pms/front-desk?unknown=value", 422),
    ] {
        let (status, value, _) = call(address, path).await;
        assert_eq!(status, expected, "{path} returned {value}");
    }
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn front_desk_route_fails_closed_when_a_backend_does_not_implement_it() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        serve(
            listener,
            pms_http_router(vec![PmsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(BoardOnlyBackend),
            }])
            .unwrap(),
        )
        .await
        .unwrap();
    });
    let (status, value, _) = call(address, "/api/v1/holdings/acme/pms/front-desk").await;
    assert_eq!(status, 503);
    assert_eq!(value["error"]["code"], "PMS_FRONT_DESK_UNAVAILABLE");
    task.abort();
}

#[test]
fn configuration_rejects_non_https_and_duplicate_targets() {
    let backend = Arc::new(Backend::new());
    let target = || PmsHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(pms_http_router(vec![target()]).is_ok());
    assert!(
        pms_http_router(vec![PmsHttpTarget {
            origin: "https://acme.example.test:3443".into(),
            ..target()
        }])
        .is_ok()
    );
    assert!(pms_http_router(vec![target(), target()]).is_err());
    assert!(
        pms_http_router(vec![PmsHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
    for origin in [
        "https://acme.example.test:0",
        "https://acme.example.test:65536",
        "https://acme.example.test:abc",
        "https://acme.example.test:3443:1",
    ] {
        assert!(
            pms_http_router(vec![PmsHttpTarget {
                origin: origin.into(),
                ..target()
            }])
            .is_err()
        );
    }
    assert!(
        pms_http_router(vec![PmsHttpTarget {
            origin: "https://acme.example.test/path".into(),
            ..target()
        }])
        .is_err()
    );
}

#[tokio::test]
async fn refund_context_returns_request_context_and_private_headers() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, head) = call(
        address,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-1",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(value["data"]["id"], "req-1");
    assert_eq!(value["data"]["property_id"], "prop-1");
    assert_eq!(value["context"]["userId"], "user");
    assert!(head.contains("cache-control: private, no-store"));
    assert!(head.contains("referrer-policy: no-referrer"));
    assert!(head.contains("x-content-type-options: nosniff"));
    assert_eq!(
        backend.seen.lock().unwrap().as_slice(),
        ["refund:acme.example.test:acme:req-1"]
    );
    task.abort();
}

#[tokio::test]
async fn refund_context_rejects_unknown_targets_and_malformed_queries_before_the_backend() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    for (path, expected) in [
        (
            "/api/v1/holdings/other/pms/booking-refunds/context?request=req-1",
            404,
        ),
        ("/api/v1/holdings/acme/pms/booking-refunds/context", 422),
        (
            "/api/v1/holdings/acme/pms/booking-refunds/context?request=one&request=two",
            422,
        ),
        (
            "/api/v1/holdings/acme/pms/booking-refunds/context?request=",
            422,
        ),
        (
            "/api/v1/holdings/acme/pms/booking-refunds/context?request=%ZZ",
            422,
        ),
        (
            "/api/v1/holdings/acme/pms/booking-refunds/context?unknown=value",
            422,
        ),
        (
            "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-1&company=co-1",
            422,
        ),
    ] {
        let (status, value, _) = call(address, path).await;
        assert_eq!(status, expected, "{path} returned {value}");
    }
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn refund_context_route_fails_closed_when_a_backend_does_not_implement_it() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        serve(
            listener,
            pms_http_router(vec![PmsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(BoardOnlyBackend),
            }])
            .unwrap(),
        )
        .await
        .unwrap();
    });
    let (status, value, _) = call(
        address,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-1",
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(value["error"]["code"], "PMS_REFUND_CONTEXT_UNAVAILABLE");
    task.abort();
}

/// The native refund command ingress must accept every one of the six bounded
/// actions and pass the validated action plus the untouched command to the
/// composition-owned backend, with the standard private transport headers.
#[tokio::test]
async fn refund_command_routes_all_six_actions_to_the_backend() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let bodies: Vec<(&str, &str)> = vec![
        (
            "request",
            r#"{"action":"request","requestId":"req-1","propertyId":"prop-1","paymentId":"pay-1","wanted":[{"stayId":"stay-1","amount":1000}],"reason":"Guest asked","requestedBy":"user-1","now":1}"#,
        ),
        ("approve", r#"{"action":"approve","id":"req-1"}"#),
        ("settle", r#"{"action":"settle","id":"req-1","now":1}"#),
        (
            "retry",
            r#"{"action":"retry","id":"req-1","reason":"provider timeout"}"#,
        ),
        (
            "recover-receipt",
            r#"{"action":"recover-receipt","id":"req-1","reason":"missing receipt"}"#,
        ),
        ("finance", r#"{"action":"finance"}"#),
    ];
    let mut expected = Vec::new();
    for (action, body) in &bodies {
        let (status, value, head) =
            call_post(address, "/api/v1/holdings/acme/pms/booking-refunds", body).await;
        assert_eq!(status, 200, "{action} returned {value}");
        assert_eq!(value["data"]["ok"], true);
        assert_eq!(value["data"]["action"], *action);
        assert_eq!(value["context"]["userId"], "user");
        assert!(head.contains("cache-control: private, no-store"));
        assert!(head.contains("referrer-policy: no-referrer"));
        assert!(head.contains("x-content-type-options: nosniff"));
        let command = serde_json::from_str::<Value>(body).unwrap().to_string();
        expected.push(format!(
            "refund-cmd:acme.example.test:acme:{action}:{command}"
        ));
    }
    assert_eq!(backend.seen.lock().unwrap().as_slice(), expected);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 6);
    task.abort();
}

#[tokio::test]
async fn refund_command_rejects_unknown_targets_and_unbounded_bodies_before_the_backend() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let path = "/api/v1/holdings/acme/pms/booking-refunds";
    let oversized = format!(
        r#"{{"action":"approve","id":"{}"}}"#,
        "x".repeat(257 * 1024)
    );
    for (target, body, expected, code) in [
        ("other", r#"{"action":"approve","id":"req-1"}"#, 404, "NOT_FOUND"),
        ("acme", "", 422, "PMS_REFUND_COMMAND_INVALID"),
        ("acme", "not json", 422, "PMS_REFUND_COMMAND_INVALID"),
        (
            "acme",
            r#"{"reason":"no id"}"#,
            422,
            "PMS_REFUND_COMMAND_INVALID",
        ),
        ("acme", r#"{"action":123}"#, 422, "PMS_REFUND_COMMAND_INVALID"),
        (
            "acme",
            r#"{"action":"destroy"}"#,
            422,
            "PMS_REFUND_COMMAND_INVALID",
        ),
        (
            "acme",
            r#"{"action":"approve"}"#,
            422,
            "PMS_REFUND_COMMAND_INVALID",
        ),
        // Recovery reasons keep their retained TS entry-point codes.
        (
            "acme",
            r#"{"action":"retry","id":"req-1","reason":"ab"}"#,
            422,
            "PMS_REFUND_RETRY_INPUT",
        ),
        ("acme", oversized.as_str(), 422, "PMS_REFUND_COMMAND_INVALID"),
    ] {
        let path = path.replace("/holdings/acme/", &format!("/holdings/{target}/"));
        let (status, value, _) = call_post(address, &path, body).await;
        assert_eq!(status, expected, "{path} [{body}] returned {value}");
        if expected == 422 {
            assert_eq!(value["error"]["code"], code);
        }
    }
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn refund_command_route_fails_closed_when_a_backend_does_not_implement_it() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        serve(
            listener,
            pms_http_router(vec![PmsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(BoardOnlyBackend),
            }])
            .unwrap(),
        )
        .await
        .unwrap();
    });
    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/booking-refunds",
        r#"{"action":"approve","id":"req-1"}"#,
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(value["error"]["code"], "PMS_REFUND_UNAVAILABLE");
    task.abort();
}

/// The retained TS route rejects a foreign Origin before any command runs;
/// the native ingress mirrors that plus the sibling JSON content-type guard.
/// The retained `{id}` approve shape (no action) defaults to approve.
#[tokio::test]
async fn refund_command_rejects_foreign_origin_and_non_json_before_the_backend() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let path = "/api/v1/holdings/acme/pms/booking-refunds";
    let body = r#"{"id":"req-1"}"#;
    let (status, value, _) = call_post_headers(address, path, body, false, true).await;
    assert_eq!(status, 403, "{value}");
    assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, value, _) = call_post_headers(address, path, body, true, false).await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(value["error"]["code"], "PMS_REFUND_COMMAND_INVALID");
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    let (status, value, _) = call_post(address, path, body).await;
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["data"]["action"], "approve");
    assert_eq!(backend.reads.load(Ordering::SeqCst), 1);
    task.abort();
}

#[test]
fn bounded_refund_command_parser_enforces_allow_list_and_body_limit() {
    let (action, value) = parse_refund_command(br#"{"action":"finance"}"#).unwrap();
    assert_eq!(action, "finance");
    assert_eq!(value["action"], "finance");
    // Retained approve shape: the TS route and both approve callers send
    // `{id}` with no action, which defaults to approve.
    let (action, value) = parse_refund_command(br#"{"id":"req-1"}"#).unwrap();
    assert_eq!(action, "approve");
    assert_eq!(value["id"], "req-1");
    for good in [
        &br#"{"action":"approve","id":"req-1"}"#[..],
        &br#"{"action":"settle","id":"req-1","now":1}"#[..],
        &br#"{"action":"retry","id":"req-1","reason":"provider timeout"}"#[..],
        &br#"{"action":"recover-receipt","id":"req-1","reason":"missing receipt"}"#[..],
        &br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":1000}]}"#[..],
    ] {
        assert!(parse_refund_command(good).is_ok(), "{good:?}");
    }
    for bad in [
        &b""[..],
        &br#"not json"#[..],
        &br#"{"reason":"no id"}"#[..],
        &br#"{"id":""}"#[..],
        &br#"{"action":123}"#[..],
        &br#"{"action":"destroy"}"#[..],
        // A present `now` must be a non-negative integer on every action.
        &br#"{"action":"approve","id":"req-1","now":-1}"#[..],
        &br#"{"action":"retry","id":"req-1","reason":"provider timeout","now":-1}"#[..],
        &br#"{"action":"finance","now":-1}"#[..],
        &br#"{"action":"finance","now":"soon"}"#[..],
        // Per-action required fields (retained TS entry points).
        &br#"{"action":"approve"}"#[..],
        &br#"{"action":"approve","id":""}"#[..],
        &br#"{"action":"settle"}"#[..],
        &br#"{"action":"settle","id":"req-1","now":-1}"#[..],
        &br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":7,"reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":1000}]}"#[..],
        &br#"{"action":"request","paymentId":"pay-1"}"#[..],
        &br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[]}"#[..],
        &br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":0}]}"#[..],
        &br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":1.5}]}"#[..],
        &br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","requestedBy":"user-1","reason":"Guest asked","wanted":[{"amount":1000}]}"#[..],
    ] {
        assert_eq!(
            parse_refund_command(bad).unwrap_err().code,
            "PMS_REFUND_COMMAND_INVALID",
            "{bad:?}"
        );
    }
    // Recovery notes keep the retained TS entry-point codes at ingress.
    for (bad, code) in [
        (
            &br#"{"action":"retry","id":"req-1"}"#[..],
            "PMS_REFUND_RETRY_INPUT",
        ),
        (
            &br#"{"action":"retry","id":"req-1","reason":" x "}"#[..],
            "PMS_REFUND_RETRY_INPUT",
        ),
        (
            &br#"{"action":"recover-receipt","id":"req-1","reason":"ab"}"#[..],
            "PMS_RECEIPT_RECOVERY_INPUT",
        ),
        (
            &br#"{"action":"recover-receipt","id":"req-1"}"#[..],
            "PMS_RECEIPT_RECOVERY_INPUT",
        ),
    ] {
        assert_eq!(parse_refund_command(bad).unwrap_err().code, code, "{bad:?}");
    }
    // `requestedBy` is session-derived in composition: absent is accepted,
    // present-but-unbounded is not.
    assert!(
        parse_refund_command(
            br#"{"action":"request","paymentId":"pay-1","propertyId":"prop-1","reason":"Guest asked","wanted":[{"stayId":"stay-1","amount":1000}]}"#
        )
        .is_ok()
    );
    let oversized = format!(
        r#"{{"action":"approve","reason":"{}"}}"#,
        "x".repeat(257 * 1024)
    );
    assert_eq!(
        parse_refund_command(oversized.as_bytes()).unwrap_err().code,
        "PMS_REFUND_COMMAND_INVALID"
    );
}

#[tokio::test]
async fn command_plan_resolves_owner_read_without_accepting_sql_from_the_wire() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_inventory_command","values":["property-1","property-1"],"sql":"DELETE FROM pms_records"}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    let sql = statement["sql"].as_str().unwrap();
    assert!(sql.starts_with("SELECT id,kind,data_json,version,updated_at FROM pms_records"));
    assert!(!sql.to_ascii_uppercase().contains("DELETE"));
    assert_eq!(statement["values"], json!(["property-1", "property-1"]));
    // The read plan never reaches the command backend.
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn command_plan_resolves_posting_journal_reads() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_posting_charge","values":["property-1","property-1","guest-1"],"sql":"DELETE FROM pms_postings"}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    let sql = statement["sql"].as_str().unwrap();
    assert!(sql.starts_with("SELECT journal_id FROM pms_postings"));
    assert!(sql.contains("guestAccountId"));
    assert!(!sql.to_ascii_uppercase().contains("DELETE"));
    assert_eq!(
        statement["values"],
        json!(["property-1", "property-1", "guest-1"])
    );

    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_posting_by_record","values":["property-1","entry-1"]}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    assert_eq!(
        statement["sql"].as_str().unwrap(),
        "SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id=? ORDER BY source_key LIMIT 1"
    );
    assert_eq!(statement["values"], json!(["property-1", "entry-1"]));

    let (status, _, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_posting_charge","values":["property-1"]}"#,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn command_plan_resolves_charge_correction_pending_reads() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_charge_correction_pending","values":["entry-1"],"sql":"DELETE FROM pms_charge_corrections"}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    assert_eq!(
        statement["sql"].as_str().unwrap(),
        "SELECT 1 FROM pms_charge_corrections WHERE entry_id=? AND status='pending'"
    );
    assert!(
        !statement["sql"]
            .as_str()
            .unwrap()
            .to_ascii_uppercase()
            .contains("DELETE")
    );
    assert_eq!(statement["values"], json!(["entry-1"]));

    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_charge_correction_pending_count","values":["company-1","property-1"]}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    assert_eq!(
        statement["sql"].as_str().unwrap(),
        "SELECT count(*) n FROM pms_charge_corrections WHERE company_id=? AND property_id=? AND status='pending'"
    );
    assert_eq!(statement["values"], json!(["company-1", "property-1"]));

    let (status, _, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_charge_correction_pending_count","values":["company-1"]}"#,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn command_plan_resolves_property_config_read() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_property_config","values":["property-1","company-1"],"sql":"DELETE FROM pms_properties"}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    assert_eq!(
        statement["sql"].as_str().unwrap(),
        "SELECT config_json FROM pms_properties WHERE id=? AND company_id=?"
    );
    assert!(
        !statement["sql"]
            .as_str()
            .unwrap()
            .to_ascii_uppercase()
            .contains("DELETE")
    );
    assert_eq!(statement["values"], json!(["property-1", "company-1"]));

    let (status, _, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_property_config","values":["property-1"]}"#,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn command_plan_resolves_day_control_count_reads() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_pending_hotel_transfers","values":["company-1","property-1","2026-11-24"],"sql":"DELETE FROM pms_transfer_requests"}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    assert_eq!(
        statement["sql"].as_str().unwrap(),
        "SELECT count(*) n FROM pms_transfer_requests WHERE company_id=? AND property_id=? AND business_date=? AND state='pending'"
    );
    assert!(
        !statement["sql"]
            .as_str()
            .unwrap()
            .to_ascii_uppercase()
            .contains("DELETE")
    );
    assert_eq!(
        statement["values"],
        json!(["company-1", "property-1", "2026-11-24"])
    );

    let (status, value, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_unposted_booking_receipts","values":["property-1","company-1","Asia/Bangkok","2026-11-24"]}"#,
    )
    .await;
    assert_eq!(status, 200);
    let statement = &value["data"]["statements"][0];
    assert_eq!(
        statement["sql"].as_str().unwrap(),
        "SELECT count(*) n FROM pms_booking_payments\n    WHERE property_id=? AND company_id=? AND paid_at IS NOT NULL AND status IN ('payment_pending','expired')\n    AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?"
    );
    assert_eq!(
        statement["values"],
        json!(["property-1", "company-1", "Asia/Bangkok", "2026-11-24"])
    );

    let (status, _, _) = call_post(
        address,
        "/api/v1/holdings/acme/pms/command-plan",
        r#"{"kind":"pms_rd_pending_hotel_transfers","values":["company-1","property-1"]}"#,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(backend.reads.load(Ordering::SeqCst), 0);
    task.abort();
}

#[tokio::test]
async fn command_plan_rejects_unregistered_kinds_and_wrong_bind_counts() {
    let backend = Arc::new(Backend::new());
    let (address, task) = start(backend.clone()).await;
    for body in [
        r#"{"kind":"not_a_native_read","values":["property-1","property-1"]}"#,
        r#"{"kind":"pms_rd_inventory_command","values":["property-1"]}"#,
        r#"{"kind":"pms_w001","values":["property-1","property-1"]}"#,
    ] {
        let (status, _, _) =
            call_post(address, "/api/v1/holdings/acme/pms/command-plan", body).await;
        assert_eq!(status, 422, "{body}");
    }
    task.abort();
}

async fn call_with_host(
    address: std::net::SocketAddr,
    host: &str,
    path: &str,
) -> (u16, Value, String) {
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let response = String::from_utf8_lossy(&bytes);
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap();
    (
        status,
        serde_json::from_str(body).unwrap_or(Value::Null),
        head.to_owned(),
    )
}

#[tokio::test]
async fn split_targets_select_the_registered_tenant_backend_and_deny_cross_tenant_requests() {
    let acme = Arc::new(Backend::new());
    let north = Arc::new(Backend::new());
    let acme_backend = Arc::clone(&acme);
    let north_backend = Arc::clone(&north);
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        serve(
            listener,
            pms_http_router(vec![
                PmsHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: acme_backend,
                },
                PmsHttpTarget {
                    host: "north.example.test".into(),
                    holding_slug: "north".into(),
                    origin: "https://north.example.test".into(),
                    backend: north_backend,
                },
            ])
            .unwrap(),
        )
        .await
        .unwrap();
    });
    let (status, value, _) = call_with_host(
        address,
        "acme.example.test",
        "/api/v1/holdings/acme/pms/rooms",
    )
    .await;
    assert_eq!(status, 200, "{value}");
    let (status, value, _) = call_with_host(
        address,
        "north.example.test",
        "/api/v1/holdings/north/pms/rooms",
    )
    .await;
    assert_eq!(status, 200, "{value}");
    for (host, path) in [
        ("acme.example.test", "/api/v1/holdings/north/pms/rooms"),
        ("north.example.test", "/api/v1/holdings/acme/pms/rooms"),
        (
            "north.example.test",
            "/api/v1/holdings/acme/pms/front-desk",
        ),
        ("acme.example.test", "/api/v1/holdings/other/pms/rooms"),
        ("other.example.test", "/api/v1/holdings/acme/pms/rooms"),
    ] {
        let (status, value, _) = call_with_host(address, host, path).await;
        assert_eq!(status, 404, "{host} {path} returned {value}");
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }
    assert_eq!(acme.reads.load(Ordering::SeqCst), 1);
    assert_eq!(north.reads.load(Ordering::SeqCst), 1);
    {
        let seen = acme.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].starts_with("acme.example.test:acme:"), "{}", seen[0]);
    }
    {
        let seen = north.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0].starts_with("north.example.test:north:"),
            "{}",
            seen[0]
        );
    }
    task.abort();
}

fn config_error(targets: Vec<PmsHttpTarget>) -> String {
    match pms_http_router(targets) {
        Ok(_) => panic!("expected a configuration error"),
        Err(error) => error.code.to_owned(),
    }
}

#[test]
fn configuration_denies_targets_without_an_owner_identity() {
    let backend = Arc::new(Backend::new());
    let target = || PmsHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert_eq!(
        config_error(vec![PmsHttpTarget {
            host: String::new(),
            ..target()
        }]),
        "PMS_BOARD_CONFIGURATION_INVALID"
    );
    assert_eq!(
        config_error(vec![PmsHttpTarget {
            holding_slug: String::new(),
            ..target()
        }]),
        "PMS_BOARD_CONFIGURATION_INVALID"
    );
    assert!(pms_http_router(Vec::new()).is_ok());
}

#[tokio::test]
async fn router_without_a_registered_pms_owner_denies_every_request() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        serve(listener, pms_http_router(Vec::new()).unwrap())
            .await
            .unwrap();
    });
    for path in [
        "/api/v1/holdings/acme/pms/rooms",
        "/api/v1/holdings/acme/pms/front-desk",
    ] {
        let (status, value, _) = call(address, path).await;
        assert_eq!(status, 404, "{path} returned {value}");
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }
    task.abort();
}
