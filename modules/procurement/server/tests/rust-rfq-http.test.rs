//! Live-HTTP transport tests for the native R3 RFQ router.
//! GET serves the retained `{data}` envelope; POST create/act sits behind
//! the origin + Idempotency-Key guards. Mirrors rust-supplier-bill-id-http.
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_procurement_server::public::native_r3_rfq::{
    rfq_router, RfqHttpBackend, RfqHttpFuture, RfqHttpRequest, RfqHttpTarget,
};
use std::sync::Arc;

struct Backend;

impl RfqHttpBackend for Backend {
    fn workspace<'a>(&'a self, request: RfqHttpRequest<'a>) -> RfqHttpFuture<'a, serde_json::Value> {
        let slug = request.holding_slug.to_owned();
        Box::pin(async move {
            Ok(serde_json::json!({
                "rfqs": [{"id": "rfq-1"}], "products": [], "warehouses": [],
                "suppliers": [], "currency": "THB", "holding": slug,
            }))
        })
    }

    fn create<'a>(
        &'a self,
        _: RfqHttpRequest<'a>,
        input: serde_json::Value,
        key: &'a str,
    ) -> RfqHttpFuture<'a, serde_json::Value> {
        let key = key.to_owned();
        Box::pin(async move {
            Ok(serde_json::json!({"id": "rfq-new", "key": key, "title": input.get("title").cloned().unwrap_or(serde_json::Value::Null)}))
        })
    }

    fn detail<'a>(&'a self, _: RfqHttpRequest<'a>, id: &'a str) -> RfqHttpFuture<'a, serde_json::Value> {
        let id = id.to_owned();
        Box::pin(async move {
            if id == "missing-rfq" {
                return Err(BusinessError::new(FailureKind::NotFound, "RFQ_NOT_FOUND", "missing"));
            }
            Ok(serde_json::json!({"rfq": {"id": id}, "lines": [], "offers": [], "offerLines": [], "events": [], "current": [], "sourceBlocked": false}))
        })
    }

    fn act<'a>(
        &'a self,
        _: RfqHttpRequest<'a>,
        id: &'a str,
        input: serde_json::Value,
        key: &'a str,
    ) -> RfqHttpFuture<'a, serde_json::Value> {
        let id = id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            Ok(serde_json::json!({"id": id, "key": key, "action": input.get("action").cloned().unwrap_or(serde_json::Value::Null)}))
        })
    }
}

fn target(host: &str, slug: &str) -> RfqHttpTarget {
    RfqHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Backend),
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
    (status, serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
}

#[tokio::test]
async fn actual_router_serves_workspace_detail_create_and_act() {
    let router = rfq_router(vec![target("acme.example.test", "acme")]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    // GET workspace: retained {data} envelope only.
    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/acme/procurement-rfqs HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["rfqs"][0]["id"], "rfq-1");
    assert_eq!(body["data"]["currency"], "THB");
    assert!(body.get("context").is_none());

    // GET detail.
    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/acme/procurement-rfqs/rfq-1 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["rfq"]["id"], "rfq-1");
    assert_eq!(body["data"]["sourceBlocked"], false);

    // GET missing detail: backend NotFound maps to 404.
    let (status, body) = http(
        addr,
        "GET /api/v1/holdings/acme/procurement-rfqs/missing-rfq HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "RFQ_NOT_FOUND");

    // POST create without Idempotency-Key: retained 422 contract.
    let payload = "{\"title\":\"Chairs\"}";
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/procurement-rfqs HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    // POST create with key.
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/procurement-rfqs HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: create-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "rfq-new");
    assert_eq!(body["data"]["key"], "create-key-1");
    assert_eq!(body["data"]["title"], "Chairs");

    // POST act with key.
    let payload = "{\"action\":\"invite\"}";
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/procurement-rfqs/rfq-1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: act-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "rfq-1");
    assert_eq!(body["data"]["action"], "invite");

    // POST with a foreign origin is forbidden before the backend runs.
    let (status, body) = http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/procurement-rfqs HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: create-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Unknown Host target: not found.
    let (status, _) = http(
        addr,
        "GET /api/v1/holdings/acme/procurement-rfqs HTTP/1.1\r\nHost: unknown.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 404);

    server.abort();
}
