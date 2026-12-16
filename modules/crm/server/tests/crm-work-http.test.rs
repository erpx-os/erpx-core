//! Drive the real owner router for `GET .../crm/work`.
//!
//! Pins the combined WorkItem array shape (lead `canAct` present,
//! activity `canAct` absent until a purchase stage rewrites it),
//! the `private, no-store` cache header and fail-closed errors.
//! The backend is a recording probe; session, scope, purchase and
//! PostgreSQL remain composition responsibilities (SQL: `PgCrmWork`,
//! `PgActivityWorkspace`, `PgCrmWorkFilter`).
use erpx_crm_server::public::crm_work::{CrmWorkEntry, source_invalid};
use erpx_crm_server::public::crm_work_http::{
    CrmWorkHttpBackend, CrmWorkHttpFuture, CrmWorkHttpRequest, CrmWorkHttpTarget,
    DenyingCrmWorkHttpBackend, crm_work_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use std::sync::{Arc, Mutex};

fn lead_entry() -> CrmWorkEntry {
    CrmWorkEntry {
        id: "lead-1".into(),
        kind: "crm_lead",
        title: "Lead · Deal".into(),
        detail: "Brief".into(),
        href: "/crm/lead-1".into(),
        status: "open".into(),
        updated_at: 100,
        queue: "todo",
        can_act: Some(true),
        action_kind: None,
        responsible_queue: "Owner Name".into(),
        next_action: "Qualify customer needs or record disqualification".into(),
        due_at: 42,
        blocker: None,
        relationships: vec!["assigned"],
    }
}

fn activity_entry() -> CrmWorkEntry {
    CrmWorkEntry {
        id: "act-1".into(),
        kind: "crm_activity",
        title: "CRM activity · Call".into(),
        detail: "Discuss".into(),
        href: "/crm/lead-1#crm-activities".into(),
        status: "open".into(),
        updated_at: 2,
        queue: "todo",
        can_act: None,
        action_kind: None,
        responsible_queue: "Owner Name".into(),
        next_action: "Call".into(),
        due_at: 7,
        blocker: None,
        relationships: vec!["assigned"],
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    host: String,
    holding_slug: String,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
    fail: bool,
}

impl CrmWorkHttpBackend for Probe {
    fn work<'a>(
        &'a self,
        request: CrmWorkHttpRequest<'a>,
    ) -> CrmWorkHttpFuture<'a, Vec<CrmWorkEntry>> {
        self.seen.lock().unwrap().push(Seen {
            host: request.host.to_owned(),
            holding_slug: request.holding_slug.to_owned(),
        });
        let fail = self.fail;
        Box::pin(async move {
            if fail {
                Err(source_invalid())
            } else {
                Ok(vec![lead_entry(), activity_entry()])
            }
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
const PATH: &str = "/api/v1/holdings/acme/crm/work";

#[tokio::test]
async fn combined_work_get_returns_lead_then_activity_items() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let probe = Arc::new(Probe {
        seen: seen.clone(),
        fail: false,
    });
    let router = crm_work_http_router(vec![CrmWorkHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: probe,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let (status, body, raw) = http(addr, get(PATH, HOST)).await;
    assert_eq!(status, 200);
    assert!(raw.contains("cache-control: private, no-store"));
    let items = body.as_array().expect("bare WorkItem array");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["type"], "crm_lead");
    assert_eq!(items[0]["canAct"], true);
    assert!(items[0].get("actionKind").is_none());
    assert_eq!(items[0]["blocker"], serde_json::Value::Null);
    assert_eq!(items[0]["responsibleQueue"], "Owner Name");
    assert_eq!(items[1]["type"], "crm_activity");
    assert!(items[1].get("canAct").is_none());
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            host: HOST.into(),
            holding_slug: "acme".into()
        })
    );

    let (status, body, _) = http(addr, get(&format!("{PATH}?view=all"), HOST)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CRM_WORK_REQUEST_INVALID");

    let (status, body, _) = http(addr, get(PATH, "unknown.example.test")).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    server.abort();
}

#[tokio::test]
async fn backend_failure_and_denying_backend_fail_closed() {
    let failing = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        fail: true,
    });
    let router = crm_work_http_router(vec![CrmWorkHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: failing,
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (status, body, _) = http(addr, get(PATH, HOST)).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "CRM_WORK_SOURCE_INVALID");
    server.abort();

    let router = crm_work_http_router(vec![CrmWorkHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(DenyingCrmWorkHttpBackend),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (status, body, _) = http(addr, get(PATH, HOST)).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "CRM_WORK_SOURCE_INVALID");
    server.abort();
}

#[test]
fn router_requires_exact_distinct_registered_targets() {
    let target = || CrmWorkHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(DenyingCrmWorkHttpBackend),
    };
    assert!(crm_work_http_router(vec![target()]).is_ok());
    assert!(crm_work_http_router(vec![target(), target()]).is_err());
    assert!(crm_work_http_router(vec![]).is_err());
}
