//! Live-HTTP transport tests for the public supplier-bill `[id]` router.
//! GET serves the detail envelope (with the shell `SUPPLIER_BILL_NOT_FOUND`
//! remap); POST serves the decide receipt behind origin + Idempotency-Key.
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_procurement_server::public::supplier_bill_command_http::{
    SupplierBillCaptureHttpRequest, SupplierBillCommandHttpBackend, SupplierBillCommandHttpFuture,
    SupplierBillCommandHttpResponse, SupplierBillDecideHttpRequest, SupplierBillPolicyHttpRequest,
};
use erpx_procurement_server::public::supplier_bill_detail_http::{
    SupplierBillDetailHttpBackend, SupplierBillDetailHttpFuture, SupplierBillDetailHttpRequest,
    SupplierBillDetailHttpResponse,
};
use erpx_procurement_server::public::supplier_bill_id_http::{
    SupplierBillIdHttpTarget, supplier_bill_id_http_router,
};
use std::sync::Arc;

struct DetailBackend;

impl SupplierBillDetailHttpBackend for DetailBackend {
    fn read<'a>(
        &'a self,
        request: SupplierBillDetailHttpRequest<'a>,
    ) -> SupplierBillDetailHttpFuture<'a, SupplierBillDetailHttpResponse> {
        let missing = request.bill_id == "missing-bill";
        Box::pin(async move {
            if missing {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "missing",
                ));
            }
            Ok(SupplierBillDetailHttpResponse {
                data: serde_json::json!({
                    "bill": {"id": "bill-1", "company_id": "company"},
                    "lines": [], "receipts": [], "events": [], "accounts": [],
                    "canReview": true, "canPrepare": false,
                }),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

struct CommandBackend;

impl SupplierBillCommandHttpBackend for CommandBackend {
    fn capture<'a>(
        &'a self,
        _: SupplierBillCaptureHttpRequest<'a>,
    ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
        Box::pin(async { Err(BusinessError::invalid("TEST", "test")) })
    }

    fn decide<'a>(
        &'a self,
        request: SupplierBillDecideHttpRequest<'a>,
    ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
        let match_id = request.match_id.to_owned();
        let expected = request
            .input
            .get("expectedVersion")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        Box::pin(async move {
            Ok(SupplierBillCommandHttpResponse {
                data: serde_json::json!({
                    "id": match_id, "version": expected + 1, "status": "approved",
                }),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }

    fn save_policy<'a>(
        &'a self,
        _: SupplierBillPolicyHttpRequest<'a>,
    ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
        Box::pin(async { Err(BusinessError::invalid("TEST", "test")) })
    }
}

fn target(host: &str, slug: &str) -> SupplierBillIdHttpTarget {
    SupplierBillIdHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        detail_backend: Arc::new(DetailBackend),
        command_backend: Arc::new(CommandBackend),
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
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
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn actual_router_serves_detail_and_decision_at_public_id_path() {
    let router = supplier_bill_id_http_router(vec![target("acme.example.test", "acme")]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    // GET detail: retained {data, context} envelope.
    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills/bill-1 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            .into(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["bill"]["id"], "bill-1");
    assert_eq!(body["data"]["canReview"], true);
    assert_eq!(body["context"]["companyId"], "company");

    // GET detail NotFound remaps to the retained shell code.
    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills/missing-bill HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            .into(),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "SUPPLIER_BILL_NOT_FOUND");

    // POST decision without Idempotency-Key: retained 422 contract.
    let payload = "{\"expectedVersion\":2,\"action\":\"approve\"}";
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/supplier-bills/match-1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    // POST decision with key: receipt {id, version+1, status}.
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/supplier-bills/match-1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "match-1");
    assert_eq!(body["data"]["version"], 3);
    assert_eq!(body["data"]["status"], "approved");

    // POST with a foreign origin is forbidden before the backend runs.
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/supplier-bills/match-1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    server.abort();
}
