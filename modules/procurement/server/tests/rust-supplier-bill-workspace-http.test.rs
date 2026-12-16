//! Live-HTTP transport tests for the native R3 supplier-bill workspace router.
//! GET serves the retained `{data}` envelope only; the query string is
//! rejected and backend refusals map by kind. Mirrors rust-rfq-http.
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_procurement_server::public::native_r3_supplier_bill_workspace::{
    supplier_bill_workspace_router, SupplierBillWorkspaceHttpBackend,
    SupplierBillWorkspaceHttpFuture, SupplierBillWorkspaceHttpRequest,
    SupplierBillWorkspaceHttpResponse, SupplierBillWorkspaceHttpTarget,
};
use std::sync::Arc;

struct Backend;

impl SupplierBillWorkspaceHttpBackend for Backend {
    fn read<'a>(
        &'a self,
        request: SupplierBillWorkspaceHttpRequest<'a>,
    ) -> SupplierBillWorkspaceHttpFuture<'a, SupplierBillWorkspaceHttpResponse> {
        let slug = request.holding_slug.to_owned();
        Box::pin(async move {
            if slug == "denied" {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "A current finance.read assignment is required to list supplier bills.",
                ));
            }
            if slug == "unauth" {
                return Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ));
            }
            if slug == "nocompany" {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "COMPANY_REQUIRED",
                    "Select an active Company to continue.",
                ));
            }
            if slug == "down" {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE",
                    "The Procurement supplier-bill workspace is unavailable.",
                ));
            }
            if slug == "badshape" {
                return Ok(SupplierBillWorkspaceHttpResponse {
                    data: serde_json::json!({"id": "bill-1"}),
                });
            }
            Ok(SupplierBillWorkspaceHttpResponse {
                data: serde_json::json!([{
                    "id": "bill-1",
                    "reference": "SB-1",
                    "supplier_name": "Acme Supplies",
                    "order_number": "PO-1",
                    "receipt_ids_json": "[\"receipt-1\"]",
                    "receipt_count": 1,
                    "status": "review",
                    "due_date": "2026-01-31",
                    "holding": slug,
                }]),
            })
        })
    }
}

fn target(host: &str, slug: &str) -> SupplierBillWorkspaceHttpTarget {
    SupplierBillWorkspaceHttpTarget {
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

#[test]
fn duplicate_registered_target_is_rejected() {
    let router = supplier_bill_workspace_router(vec![
        target("acme.example.test", "acme"),
        target("acme.example.test", "acme"),
    ]);
    assert!(router.is_err());
}

#[test]
fn invalid_slug_and_origin_targets_are_rejected() {
    assert!(supplier_bill_workspace_router(vec![target("acme.example.test", "Acme")]).is_err());
    let mut bad_origin = target("acme.example.test", "acme");
    bad_origin.origin = "http://acme.example.test".into();
    assert!(supplier_bill_workspace_router(vec![bad_origin]).is_err());
}

#[tokio::test]
async fn actual_router_serves_the_retained_workspace_envelope() {
    let router = supplier_bill_workspace_router(vec![
        target("acme.example.test", "acme"),
        target("acme.example.test", "denied"),
        target("acme.example.test", "unauth"),
        target("acme.example.test", "nocompany"),
        target("acme.example.test", "down"),
        target("acme.example.test", "badshape"),
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    // GET list: retained {data} envelope only, rows passed through verbatim.
    let (status, headers, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        serde_json::json!({"data": [{
            "id": "bill-1",
            "reference": "SB-1",
            "supplier_name": "Acme Supplies",
            "order_number": "PO-1",
            "receipt_ids_json": "[\"receipt-1\"]",
            "receipt_count": 1,
            "status": "review",
            "due_date": "2026-01-31",
            "holding": "acme",
        }]})
    );
    assert!(headers
        .to_lowercase()
        .contains("cache-control: private, no-store"));

    // GET is a read: no Idempotency-Key is required (the retained POST
    // capture alone requires one); a stray key is ignored.
    let (status, _, _) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nIdempotency-Key: command-key-1\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 200);

    // A foreign browser Origin is refused before the backend runs.
    let (status, _, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(
        body,
        serde_json::json!({"error": {"code": "ORIGIN_FORBIDDEN", "message": "Use the application origin."}})
    );

    // Duplicate Origin headers are ambiguous: invalid request.
    let (status, _, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body,
        serde_json::json!({"error": {"code": "PROCUREMENT_REQUEST_INVALID", "message": "Use one unambiguous Procurement supplier-bill workspace request."}})
    );

    // A query string is not part of the retained route.
    let (status, _, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills?status=review HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body,
        serde_json::json!({"error": {"code": "PROCUREMENT_REQUEST_INVALID", "message": "Use one unambiguous Procurement supplier-bill workspace request."}})
    );

    // Backend / actor-resolution refusals map by kind, exact bodies.
    for (slug, want_status, want_body) in [
        (
            "denied",
            403,
            serde_json::json!({"error": {"code": "PERMISSION_REQUIRED", "message": "A current finance.read assignment is required to list supplier bills."}}),
        ),
        (
            "unauth",
            401,
            serde_json::json!({"error": {"code": "UNAUTHENTICATED", "message": "Sign in to continue."}}),
        ),
        (
            "nocompany",
            409,
            serde_json::json!({"error": {"code": "COMPANY_REQUIRED", "message": "Select an active Company to continue."}}),
        ),
        (
            "down",
            503,
            serde_json::json!({"error": {"code": "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE", "message": "The Procurement supplier-bill workspace is unavailable."}}),
        ),
        (
            "badshape",
            503,
            serde_json::json!({"error": {"code": "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE", "message": "The Procurement supplier-bill workspace is unavailable."}}),
        ),
    ] {
        let (status, _, body) = http(
            addr,
            format!(
                "GET /api/v1/holdings/{slug}/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, want_status, "slug {slug}");
        assert_eq!(body, want_body, "slug {slug}");
    }

    // Unknown Host target and unknown Holding slug: not found, exact body.
    let not_found =
        serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}});
    let (status, _, body) = http(
        addr,
        "GET /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: unknown.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body, not_found);
    let (status, _, body) = http(
        addr,
        "GET /api/v1/holdings/nope/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body, not_found);

    // The route is a read: POST is not served here (capture owns writes).
    let (status, _, _) = http(
        addr,
        "POST /api/v1/holdings/acme/supplier-bills HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
    )
    .await;
    assert_eq!(status, 405);

    server.abort();
}
