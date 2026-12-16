//! Owner-local Branding HTTP router tests (in-crate pin).
//! Ingress facts only; Account authority and command dispatch stay in the
//! composition backend behind the trait, as with `brand_identity_http`.
use erpx_brand_server::public::branding_http::{
    BrandingBrowserRequest, branding_http_router, BrandingHttpBackend,
    BrandingHttpCommandRequest, BrandingHttpFuture, BrandingHttpReadRequest, BrandingHttpTarget,
    BrandingPresentationHttpRequest, BrandingPresentationReadKind,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Noop;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

impl BrandingHttpBackend for Noop {
    fn read<'a>(
        &'a self,
        _request: BrandingHttpReadRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async { Err(not_found()) })
    }
    fn presentation<'a>(
        &'a self,
        _request: BrandingPresentationHttpRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async { Err(not_found()) })
    }
    fn command<'a>(
        &'a self,
        _request: BrandingHttpCommandRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async { Err(not_found()) })
    }
}

fn target(backend: Arc<dyn BrandingHttpBackend>) -> BrandingHttpTarget {
    BrandingHttpTarget {
        host: "erpx-internal.example.test".into(),
        holding_slug: "erpx".into(),
        origin: "https://erpx-internal.example.test".into(),
        backend,
    }
}

#[test]
fn router_rejects_empty_targets_fail_closed() {
    assert!(branding_http_router(vec![]).is_err());
}

#[test]
fn router_requires_distinct_exact_holdings() {
    let backend: Arc<dyn BrandingHttpBackend> = Arc::new(Noop);
    assert!(branding_http_router(vec![target(backend.clone())]).is_ok());
    assert!(
        branding_http_router(vec![target(backend.clone()), target(backend.clone())]).is_err()
    );
    assert!(branding_http_router(vec![BrandingHttpTarget {
        holding_slug: "ERPX".into(),
        ..target(backend.clone())
    }])
    .is_err());
    assert!(branding_http_router(vec![BrandingHttpTarget {
        host: String::new(),
        ..target(backend)
    }])
    .is_err());
}

#[test]
fn presentation_kinds_round_trip_and_reject_unknown() {
    for (kind, literal) in [
        (BrandingPresentationReadKind::Workspace, "workspace"),
        (BrandingPresentationReadKind::Document, "document"),
        (BrandingPresentationReadKind::Profiles, "profiles"),
        (BrandingPresentationReadKind::Storefront, "storefront"),
        (BrandingPresentationReadKind::Evidence, "evidence"),
        (BrandingPresentationReadKind::RecordBranch, "record-branch"),
    ] {
        assert_eq!(kind.as_str(), literal);
        assert_eq!(BrandingPresentationReadKind::parse(literal), Some(kind));
    }
    assert_eq!(BrandingPresentationReadKind::parse("private"), None);
    assert_eq!(BrandingPresentationReadKind::parse(""), None);
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Seen {
    op: String,
    kind: Option<String>,
    branch: Option<String>,
    mode: Option<String>,
    record_kind: Option<String>,
    record_id: Option<String>,
    key: Option<String>,
    browser_patch: bool,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl BrandingHttpBackend for Probe {
    fn browser<'a>(
        &'a self,
        request: BrandingBrowserRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                op: "browser".into(),
                browser_patch: request.patch.is_some(),
                ..Seen::default()
            });
            Ok(serde_json::json!({"browser":true}))
        })
    }
    fn read<'a>(
        &'a self,
        request: BrandingHttpReadRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                op: "read".into(),
                ..Seen::default()
            });
            let _ = request.holding_slug;
            Ok(serde_json::json!({"holdingId":"h001"}))
        })
    }
    fn presentation<'a>(
        &'a self,
        request: BrandingPresentationHttpRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                op: "presentation".into(),
                kind: Some(request.kind.as_str().into()),
                branch: request.branch_id.map(str::to_owned),
                mode: request.requested_mode.map(str::to_owned),
                record_kind: request.record_kind.map(str::to_owned),
                record_id: request.record_id.map(str::to_owned),
                ..Seen::default()
            });
            Ok(serde_json::json!({"kind": request.kind.as_str()}))
        })
    }
    fn command<'a>(
        &'a self,
        request: BrandingHttpCommandRequest<'a>,
    ) -> BrandingHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                op: "command".into(),
                key: Some(request.key.into()),
                ..Seen::default()
            });
            Ok(serde_json::json!({"ok":true}))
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
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        text,
    )
}

fn raw(method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut out = format!("{method} {path} HTTP/1.1\r\nHost: erpx-internal.example.test\r\n");
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    if method == "POST" || method == "PATCH" {
        out.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ));
    } else {
        out.push_str("Connection: close\r\n\r\n");
    }
    out
}

const ORIGIN: (&str, &str) = ("Origin", "https://erpx-internal.example.test");
const NAME: (&str, &str) = ("x-erpx-holding-name", "Acme Holding");
const JSON_CT: (&str, &str) = ("Content-Type", "application/json");
const KEY: (&str, &str) = ("Idempotency-Key", "cmd-key-123456");

#[tokio::test]
async fn live_read_and_presentation_forwarding_and_validation() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = branding_http_router(vec![target(Arc::new(Probe { seen: seen.clone() }))]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let read_path = "/api/v1/holdings/erpx/branding";
    let pres = "/api/v1/holdings/erpx/branding/presentation";

    let (status, body, raw_text) = http(addr, raw("GET", read_path, &[], "")).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["holdingId"], "h001");
    assert!(raw_text.contains("cache-control: private, no-store"));

    let (status, body, _) = http(
        addr,
        raw("GET", "/api/v1/holdings/other/branding", &[], ""),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, body, _) = http(
        addr,
        raw("GET", read_path, &[("Origin", "https://evil.example.test")], ""),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    for (query, want_kind, want_branch, want_mode, want_rk, want_rid) in [
        ("?kind=workspace", "workspace", None, None, None, None),
        ("?kind=document&branch=br-1&mode=both", "document", Some("br-1"), Some("both"), None, None),
        ("?kind=profiles", "profiles", None, None, None, None),
        ("?kind=storefront", "storefront", None, None, None, None),
        ("?kind=evidence&branch=br-1", "evidence", Some("br-1"), None, None, None),
        ("?kind=record-branch&record=invoice&id=inv-1", "record-branch", None, None, Some("invoice"), Some("inv-1")),
    ] {
        let (status, body, _) = http(addr, raw("GET", &format!("{pres}{query}"), &[NAME], "")).await;
        assert_eq!(status, 200, "{query}: {body}");
        assert_eq!(body["data"]["kind"], want_kind);
        let last = seen.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last.op, "presentation");
        assert_eq!(last.kind.as_deref(), Some(want_kind));
        assert_eq!(last.branch.as_deref(), want_branch);
        assert_eq!(last.mode.as_deref(), want_mode);
        assert_eq!(last.record_kind.as_deref(), want_rk);
        assert_eq!(last.record_id.as_deref(), want_rid);
    }

    for (label, query, headers) in [
        ("unknown kind", "?kind=private", vec![NAME]),
        ("missing kind", "", vec![NAME]),
        ("missing holding name", "?kind=workspace", vec![]),
        ("evidence without branch", "?kind=evidence", vec![NAME]),
        ("workspace with branch", "?kind=workspace&branch=br-1", vec![NAME]),
        ("profiles with mode", "?kind=profiles&mode=both", vec![NAME]),
        ("record-branch bad kind", "?kind=record-branch&record=bogus&id=inv-1", vec![NAME]),
        ("record-branch missing id", "?kind=record-branch&record=order", vec![NAME]),
        ("document with record", "?kind=document&record=order&id=x", vec![NAME]),
    ] {
        let (status, body, _) = http(addr, raw("GET", &format!("{pres}{query}"), &headers, "")).await;
        assert_eq!(status, 422, "{label}");
        assert_eq!(body["error"]["code"], "BRANDING_REQUEST_INVALID", "{label}");
    }
}

#[tokio::test]
async fn live_command_and_browser_ingress_guards() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = branding_http_router(vec![target(Arc::new(Probe { seen: seen.clone() }))]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let path = "/api/v1/holdings/erpx/branding";
    let body = r#"{"scopeKind":"holding","scopeId":"h001","documentMode":"holding"}"#;

    let (status, body_out, _) = http(addr, raw("POST", path, &[ORIGIN, JSON_CT], body)).await;
    assert_eq!(status, 422);
    assert_eq!(body_out["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body_out, _) = http(
        addr,
        raw("POST", path, &[ORIGIN, JSON_CT, ("Idempotency-Key", "short")], body),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body_out["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body_out, _) = http(
        addr,
        raw("POST", path, &[ORIGIN, KEY], body),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body_out["error"]["code"], "BRANDING_REQUEST_INVALID");

    let (status, body_out, _) = http(addr, raw("POST", path, &[ORIGIN, JSON_CT, KEY], "[1,2]")).await;
    assert_eq!(status, 422);
    assert_eq!(body_out["error"]["code"], "BRANDING_REQUEST_INVALID");

    let (status, body_out, _) = http(
        addr,
        raw("POST", path, &[("Origin", "https://evil.example.test"), JSON_CT, KEY], body),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body_out["error"]["code"], "ORIGIN_FORBIDDEN");

    let (status, body_out, _) = http(addr, raw("POST", path, &[ORIGIN, JSON_CT, KEY], body)).await;
    assert_eq!(status, 200);
    assert_eq!(body_out["data"]["ok"], true);
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            op: "command".into(),
            key: Some("cmd-key-123456".into()),
            ..Seen::default()
        })
    );

    let browser_path = "/api/v1/holdings/erpx/branding-browser/storefront";
    let (status, body_out, _) = http(addr, raw("GET", browser_path, &[], "")).await;
    assert_eq!(status, 404);
    assert_eq!(body_out["error"]["code"], "NOT_FOUND");

    let (status, body_out, _) = http(
        addr,
        raw("GET", browser_path, &[("x-erpx-api-transport", "public")], ""),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body_out["data"]["browser"], true);

    let (status, body_out, _) = http(
        addr,
        raw("PATCH", browser_path, &[("x-erpx-api-transport", "public"), ORIGIN], "{}"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body_out["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body_out, _) = http(
        addr,
        raw(
            "PATCH",
            browser_path,
            &[("x-erpx-api-transport", "public"), ORIGIN, JSON_CT, KEY],
            r#"{"shortName":"Acme"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body_out["data"]["browser"], true);
    assert!(seen.lock().unwrap().last().unwrap().browser_patch);
}
