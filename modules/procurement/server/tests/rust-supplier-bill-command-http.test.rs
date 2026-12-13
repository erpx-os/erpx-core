//! Live-HTTP transport tests for the native supplier-bill command router.
//! Capture is served at the exact browser path `/supplier-bills` (the path
//! the retained Next route owned) and at `/supplier-bills/capture` (the
//! retained server-side proxy client path). Mirrors
//! rust-supplier-bill-workspace-http.
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_procurement_server::public::supplier_bill_command_http::{
    supplier_bill_command_http_router, SupplierBillCaptureHttpRequest,
    SupplierBillCommandHttpBackend, SupplierBillCommandHttpFuture, SupplierBillCommandHttpResponse,
    SupplierBillCommandHttpTarget, SupplierBillDecideHttpRequest, SupplierBillPolicyHttpRequest,
};
use std::sync::Arc;

struct Backend;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_BILL_COMMAND_UNAVAILABLE",
        "The Procurement supplier-bill command is unavailable.",
    )
}

impl SupplierBillCommandHttpBackend for Backend {
    fn capture<'a>(
        &'a self,
        request: SupplierBillCaptureHttpRequest<'a>,
    ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
        let key = request.key.as_str().to_owned();
        Box::pin(async move {
            Ok(SupplierBillCommandHttpResponse {
                data: serde_json::json!({
                    "id": format!("bill-match-{key}"),
                    "version": 1,
                    "receiptCount": 1,
                }),
                context: serde_json::json!({}),
            })
        })
    }

    fn decide<'a>(
        &'a self,
        _request: SupplierBillDecideHttpRequest<'a>,
    ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
        Box::pin(async move { Err(unavailable()) })
    }

    fn save_policy<'a>(
        &'a self,
        _request: SupplierBillPolicyHttpRequest<'a>,
    ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
        Box::pin(async move { Err(unavailable()) })
    }
}

fn target(host: &str, slug: &str) -> SupplierBillCommandHttpTarget {
    SupplierBillCommandHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Backend),
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let headers = text.split("\r\n\r\n").next().unwrap_or("").to_owned();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        headers,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

fn capture_request(path: &str, key: Option<&str>) -> String {
    let body = "{\"receipts\":[{\"id\":\"receipt-1\"}]}";
    let key_line = key.map_or(String::new(), |key| format!("Idempotency-Key: {key}\r\n"));
    format!(
        "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\n{key_line}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn capture_serves_exact_browser_path_and_capture_alias() {
    let router = supplier_bill_command_http_router(vec![target("acme.example.test", "acme")]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let want = serde_json::json!({
        "data": {"id": "bill-match-command-key-1", "version": 1, "receiptCount": 1},
        "context": {},
    });
    for path in [
        "/api/v1/holdings/acme/supplier-bills",
        "/api/v1/holdings/acme/supplier-bills/capture",
    ] {
        let (status, headers, body) = http(addr, capture_request(path, Some("command-key-1"))).await;
        assert_eq!(status, 200, "path {path}");
        assert_eq!(body, want, "path {path}");
        assert!(headers.to_lowercase().contains("cache-control: private, no-store"));
    }

    // No Idempotency-Key: the retained route's 422 COMMAND_KEY_REQUIRED gate.
    let (status, _, body) = http(
        addr,
        capture_request("/api/v1/holdings/acme/supplier-bills", None),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    // Unknown Holding slug: not found before the backend runs.
    let (status, _, body) = http(
        addr,
        capture_request("/api/v1/holdings/nope/supplier-bills", Some("command-key-1")),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(
        body,
        serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
    );

    // GET is owned by the workspace read router, not this command router.
    let (status, _, _) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 405);

    server.abort();
}
