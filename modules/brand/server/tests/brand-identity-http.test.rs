//! Owner-local Brand identity HTTP router tests (in-crate pin).
//! Ingress facts only; Account authority and command dispatch stay in the
//! composition backend behind the trait, as with `branding_http`.
use erpx_brand_server::public::brand_identity_http::{
    brand_identity_http_router, BrandIdentityHttpBackend, BrandIdentityHttpCommandRequest,
    BrandIdentityHttpFuture, BrandIdentityHttpReadRequest, BrandIdentityHttpTarget,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    host: String,
    holding: String,
    key: Option<String>,
    action: Option<String>,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl BrandIdentityHttpBackend for Probe {
    fn read<'a>(
        &'a self,
        request: BrandIdentityHttpReadRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                host: request.host.into(),
                holding: request.holding_slug.into(),
                key: None,
                action: None,
            });
            Ok(serde_json::json!({"holdingId":"h003","drafts":[]}))
        })
    }
    fn command<'a>(
        &'a self,
        request: BrandIdentityHttpCommandRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                host: request.host.into(),
                holding: request.holding_slug.into(),
                key: Some(request.key.into()),
                action: request
                    .body
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
            });
            Ok(serde_json::json!({"ok":true}))
        })
    }
}

struct Noop;
impl BrandIdentityHttpBackend for Noop {
    fn read<'a>(
        &'a self,
        _: BrandIdentityHttpReadRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, serde_json::Value> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
    fn command<'a>(
        &'a self,
        _: BrandIdentityHttpCommandRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, serde_json::Value> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

fn target(backend: Arc<dyn BrandIdentityHttpBackend>) -> BrandIdentityHttpTarget {
    BrandIdentityHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend: Arc<dyn BrandIdentityHttpBackend> = Arc::new(Noop);
    assert!(brand_identity_http_router(vec![target(backend.clone())]).is_ok());
    assert!(
        brand_identity_http_router(vec![target(backend.clone()), target(backend.clone())]).is_err()
    );
    assert!(brand_identity_http_router(vec![]).is_err());
    for invalid in [
        BrandIdentityHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target(backend.clone())
        },
        BrandIdentityHttpTarget {
            holding_slug: "ACME".into(),
            ..target(backend.clone())
        },
        BrandIdentityHttpTarget {
            host: String::new(),
            ..target(backend.clone())
        },
    ] {
        assert!(brand_identity_http_router(vec![invalid]).is_err());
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

fn get(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
}
fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\n{}{}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        origin.map(|o| format!("Origin: {o}\r\n")).unwrap_or_default(),
        key.map(|k| format!("Idempotency-Key: {k}\r\n")).unwrap_or_default(),
        body.len()
    )
}

#[tokio::test]
async fn router_forwards_read_and_command_and_rejects_bad_ingress() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router =
        brand_identity_http_router(vec![target(Arc::new(Probe { seen: seen.clone() }))]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let path = "/api/v1/holdings/acme/brand";

    let (status, body, raw) = http(addr, get(path, "acme.example.test")).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["holdingId"], "h003");
    assert!(raw.contains("cache-control: private, no-store"));

    let (status, body, _) = http(addr, get(path, "other.example.test")).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, body, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            Some("https://evil.example.test"),
            Some("cmd-key-1234"),
            r#"{"action":"save"}"#,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    let (status, body, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            Some("https://acme.example.test"),
            None,
            r#"{"action":"save"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, body, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            Some("https://acme.example.test"),
            Some("cmd-key-1234"),
            r#"{"action":"publish","id":"draft-1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["ok"], true);
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            host: "acme.example.test".into(),
            holding: "acme".into(),
            key: Some("cmd-key-1234".into()),
            action: Some("publish".into()),
        })
    );
}
