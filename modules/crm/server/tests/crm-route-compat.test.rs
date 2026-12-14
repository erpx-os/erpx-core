//! Pin/parity tests for the exact-path native `GET .../crm` dispatch.
//!
//! The retained Next route dispatches `GET /crm` by query only:
//! `view=guest-history&id=<contact>` guest history, `id=<lead>` one lead
//! detail, bare workspace. These tests drive the real owner router over
//! HTTP and pin that dispatch, the `{data,context}` envelope, the
//! `private, no-store` cache header and fail-closed errors. Backends are
//! recording probes; session, scope, purchase and PostgreSQL remain
//! composition responsibilities (SQL: `PgGuestHistory`,
//! `PgCrmWorkspaceDetail`).
use erpx_crm_server::public::crm_route_http::{CrmRouteHttpTarget, crm_route_http_router};
use erpx_crm_server::public::guest_history::{
    GuestHistoryHttpBackend, GuestHistoryHttpFuture, GuestHistoryHttpResponse,
    GuestHistoryReadRequest,
};
use erpx_crm_server::public::workspace_detail::{
    CrmWorkspaceDetailHttpBackend, CrmWorkspaceDetailHttpFuture, CrmWorkspaceDetailHttpReadRequest,
    CrmWorkspaceDetailHttpResponse,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    kind: &'static str,
    id: Option<String>,
    include_support: bool,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl GuestHistoryHttpBackend for Probe {
    fn read<'a>(
        &'a self,
        request: GuestHistoryReadRequest<'a>,
    ) -> GuestHistoryHttpFuture<'a, GuestHistoryHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                kind: "guest",
                id: Some(request.contact_id.to_owned()),
                include_support: true,
            });
            Ok(GuestHistoryHttpResponse {
                data: serde_json::json!({"contact": {"id": request.contact_id}, "stays": [], "hasMore": false}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

impl CrmWorkspaceDetailHttpBackend for Probe {
    fn read<'a>(
        &'a self,
        request: CrmWorkspaceDetailHttpReadRequest<'a>,
    ) -> CrmWorkspaceDetailHttpFuture<'a, CrmWorkspaceDetailHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                kind: "workspace",
                id: request.lead_id.map(str::to_owned),
                include_support: request.include_support,
            });
            Ok(CrmWorkspaceDetailHttpResponse {
                data: serde_json::json!({"leadId": request.lead_id}),
                context: serde_json::json!({"companyId": "company"}),
            })
        })
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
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
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        text,
    )
}

fn get(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
}

const HOST: &str = "acme.example.test";
const PATH: &str = "/api/v1/holdings/acme/crm";

#[tokio::test]
async fn exact_crm_get_dispatches_guest_detail_and_workspace() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let probe = Arc::new(Probe { seen: seen.clone() });
    let router = crm_route_http_router(vec![CrmRouteHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        guest_backend: probe.clone(),
        workspace_backend: probe,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, raw) = http(addr, get(PATH, HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"], serde_json::json!({"leadId": null}));
    assert_eq!(body["context"], serde_json::json!({"companyId": "company"}));
    assert!(raw.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            kind: "workspace",
            id: None,
            include_support: true
        })
    );

    let (status, body, _) = http(addr, get(&format!("{PATH}?id=lead-1"), HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["leadId"], "lead-1");
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            kind: "workspace",
            id: Some("lead-1".into()),
            include_support: true
        })
    );

    let (status, _, _) = http(addr, get(&format!("{PATH}?id=lead-1&support=0"), HOST)).await;
    assert_eq!(status, 200);
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            kind: "workspace",
            id: Some("lead-1".into()),
            include_support: false
        })
    );

    let (status, body, _) = http(
        addr,
        get(&format!("{PATH}?view=guest-history&id=contact-1"), HOST),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["contact"]["id"], "contact-1");
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            kind: "guest",
            id: Some("contact-1".into()),
            include_support: true
        })
    );

    let (status, body, _) = http(addr, get(&format!("{PATH}?view=detail&id=x"), HOST)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CRM_GUEST_HISTORY_REQUEST_INVALID");

    let (status, body, _) = http(addr, get(&format!("{PATH}?support=0"), HOST)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CRM_WORKSPACE_REQUEST_INVALID");

    let (status, body, _) = http(addr, get(PATH, "unknown.example.test")).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    server.abort();
}

#[test]
fn router_requires_exact_distinct_registered_targets() {
    struct Never;
    impl GuestHistoryHttpBackend for Never {
        fn read<'a>(
            &'a self,
            _: GuestHistoryReadRequest<'a>,
        ) -> GuestHistoryHttpFuture<'a, GuestHistoryHttpResponse> {
            Box::pin(async {
                Err(erpx_platform_shared_server::public::BusinessError::invalid(
                    "X", "x",
                ))
            })
        }
    }
    impl CrmWorkspaceDetailHttpBackend for Never {
        fn read<'a>(
            &'a self,
            _: CrmWorkspaceDetailHttpReadRequest<'a>,
        ) -> CrmWorkspaceDetailHttpFuture<'a, CrmWorkspaceDetailHttpResponse> {
            Box::pin(async {
                Err(erpx_platform_shared_server::public::BusinessError::invalid(
                    "X", "x",
                ))
            })
        }
    }
    let backend = Arc::new(Never);
    let target = || CrmRouteHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        guest_backend: backend.clone(),
        workspace_backend: backend.clone(),
    };
    assert!(crm_route_http_router(vec![target()]).is_ok());
    assert!(crm_route_http_router(vec![target(), target()]).is_err());
    assert!(crm_route_http_router(vec![]).is_err());
}
