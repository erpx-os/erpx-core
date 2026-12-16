//! Actual owner-local HTTP router tests for the native Executive
//! report-scoped evidence search/read GETs (r16w05). Exercises the public
//! `executive_evidence_read_http_router` over loopback HTTP: canvas shape
//! only (`/{reportId}/evidence[/{metric}/{recordId}]`), retained filter
//! and limit validation, `{data}` envelope, and the f34 L1 decision that
//! the literal TS `/executive/evidence...` shape is not served here.
//! Composition mounting, the report-access gate and per-metric dispatch
//! stay lead integration steps (see the lane REPORT).
use erpx_platform_runtime_server::public::executive_evidence::{
    ExecutiveEvidenceReadBackend, ExecutiveEvidenceReadFuture, ExecutiveEvidenceReadHttpTarget,
    ExecutiveEvidenceReadRequest, ExecutiveEvidenceSearchRequest,
    executive_evidence_read_http_router,
};
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    deny: bool,
}

impl ExecutiveEvidenceReadBackend for Probe {
    fn search<'a>(
        &'a self,
        request: ExecutiveEvidenceSearchRequest<'a>,
    ) -> ExecutiveEvidenceReadFuture<'a> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "search:{}:{}:{}:{}:{}",
                request.report_id,
                request.metric,
                request.filters.currency,
                request.query,
                request.limit,
            ));
            if self.deny {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "EVIDENCE_FORBIDDEN",
                    "This source record is not available.",
                ));
            }
            Ok(serde_json::json!({
                "provider": "brand-profile-records",
                "metric": request.metric,
                "fields": ["id"],
                "items": [{"id": "rec-1"}],
                "hasMore": false,
                "nextCursor": null,
                "queryHash": "abc123",
            }))
        })
    }

    fn read<'a>(
        &'a self,
        request: ExecutiveEvidenceReadRequest<'a>,
    ) -> ExecutiveEvidenceReadFuture<'a> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "read:{}:{}:{}",
                request.report_id, request.metric, request.record_id,
            ));
            if self.deny {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "EVIDENCE_FORBIDDEN",
                    "This source record is not available.",
                ));
            }
            Ok(serde_json::json!({
                "provider": "brand-profile-records",
                "metric": request.metric,
                "fields": ["id"],
                "record": {"id": request.record_id},
                "queryHash": "abc123",
            }))
        })
    }
}

fn target(backend: Arc<dyn ExecutiveEvidenceReadBackend>) -> ExecutiveEvidenceReadHttpTarget {
    ExecutiveEvidenceReadHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        backend,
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
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    let parsed = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
    (status, text, parsed)
}

fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend: Arc<dyn ExecutiveEvidenceReadBackend> = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        deny: false,
    });
    assert!(executive_evidence_read_http_router(vec![target(backend.clone())]).is_ok());
    assert!(
        executive_evidence_read_http_router(vec![target(backend.clone()), target(backend)])
            .is_err()
    );
}

#[tokio::test]
async fn actual_router_serves_canvas_shape_and_rejects_literal_shape() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = executive_evidence_read_http_router(vec![target(Arc::new(Probe {
        seen: seen.clone(),
        deny: false,
    }))])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (code, raw, body) = http(
        addr,
        get("/api/v1/holdings/acme/executive/report-1/evidence?metric=brand-profiles&query=acme"),
    )
    .await;
    assert_eq!(code, 200);
    assert!(raw.to_ascii_lowercase().contains("private, no-store"));
    assert_eq!(body["data"]["metric"], "brand-profiles");
    assert_eq!(body["data"]["items"][0]["id"], "rec-1");

    let (code, _raw, body) = http(
        addr,
        get("/api/v1/holdings/acme/executive/report-1/evidence/brand-profiles/rec%3A1"),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["data"]["record"]["id"], "rec:1");

    for path in [
        "/api/v1/holdings/acme/executive/report-1/evidence",
        "/api/v1/holdings/acme/executive/report-1/evidence?metric=nope",
        "/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables&currency=thb",
        "/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables&limit=51",
        "/api/v1/holdings/acme/executive/report-1/evidence/nope/rec-1",
    ] {
        let (code, _raw, body) = http(addr, get(path)).await;
        assert_eq!(code, 422, "path: {path}");
        assert_eq!(body["error"]["code"], "EXECUTIVE_EVIDENCE_REQUEST_INVALID");
    }

    // f34 L1: the literal TS shape is intentionally not registered here.
    for path in [
        "/api/v1/holdings/acme/executive/evidence?metric=receivables",
        "/api/v1/holdings/acme/executive/evidence/receivables/rec-1",
    ] {
        let (code, _raw, _body) = http(addr, get(path)).await;
        assert_eq!(code, 404, "path: {path}");
    }

    let (code, _raw, _body) = http(
        addr,
        get("/api/v1/holdings/other/executive/report-1/evidence?metric=receivables"),
    )
    .await;
    assert_eq!(code, 404);

    assert_eq!(
        seen.lock().unwrap().as_slice(),
        &[
            "search:report-1:brand-profiles:THB:acme:25".to_owned(),
            "read:report-1:brand-profiles:rec:1".to_owned(),
        ]
    );
    let _ = server.abort();

    let router = executive_evidence_read_http_router(vec![target(Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        deny: true,
    }))])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (code, _raw, body) = http(
        addr,
        get("/api/v1/holdings/acme/executive/report-1/evidence?metric=receivables"),
    )
    .await;
    assert_eq!(code, 403);
    assert_eq!(body["error"]["code"], "EVIDENCE_FORBIDDEN");
    let _ = server.abort();
}
