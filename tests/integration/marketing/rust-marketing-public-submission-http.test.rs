//! Actual owner-local native anonymous public-submission HTTP router tests.
//! Ingress facts only: exact route, registered target, origin, bounded body,
//! idempotency/public-IP headers and error mapping. The purchase-wrapped
//! backend and PostgreSQL remain composition responsibilities.
use erpx_marketing_server::public::public_submission::{
    Backend, Receipt, SubmissionFuture, SubmissionRequest, Target, router, router_unmounted,
};
use erpx_platform_runtime_server::public::http_support::serve;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    form_id: String,
    key: String,
    ip: String,
    versioned: bool,
    contact_name: String,
    form_version: Option<i64>,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
    fail: Option<erpx_platform_shared_server::public::BusinessError>,
}

impl Backend for Probe {
    fn submit<'a>(&'a self, request: SubmissionRequest<'a>) -> SubmissionFuture<'a> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                form_id: request.form_id.into(),
                key: request.key.into(),
                ip: request.ip.into(),
                versioned: request.versioned,
                contact_name: request.body.contact_name.clone(),
                form_version: request.body.form_version,
            });
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(Receipt {
                id: "marketing-candidate-1".into(),
                status: "pending",
            })
        })
    }
}

fn target(seen: Arc<Mutex<Vec<Seen>>>) -> Target {
    Target {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe { seen, fail: None }),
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

const PATH: &str = "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions";
const GOOD_BODY: &str = "{\"versioned\":true,\"contactName\":\"Test guest\",\"contactDetail\":\"guest@example.invalid\",\"brief\":\"Room inquiry\",\"consentAccepted\":true,\"source\":\"hotel site\",\"formVersion\":2}";

fn post(
    path: &str,
    host: &str,
    origin: &str,
    key: Option<&str>,
    ip: Option<&str>,
    content_type: &str,
    body: &str,
) -> String {
    let mut raw = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(key) = key {
        raw += &format!("Idempotency-Key: {key}\r\n");
    }
    if let Some(ip) = ip {
        raw += &format!("x-erpx-public-ip: {ip}\r\n");
    }
    raw += &format!("Cookie: __Host-erpx-product=session\r\nConnection: close\r\n\r\n{body}");
    raw
}

async fn serve_router(
    router: erpx_platform_runtime_server::public::http_support::Router,
) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    addr
}

#[tokio::test]
async fn actual_router_accepts_anonymous_submission_and_maps_guards() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let addr = serve_router(router(vec![target(seen.clone())]).unwrap()).await;

    let (status, body, raw) = http(
        addr,
        post(
            PATH,
            "acme.example.test",
            "https://acme.example.test",
            Some("public-key-123456"),
            Some("203.0.113.7"),
            "application/json",
            GOOD_BODY,
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["id"], "marketing-candidate-1");
    assert_eq!(body["data"]["status"], "pending");
    assert!(
        raw.to_lowercase().contains("cache-control: no-store"),
        "{raw}"
    );
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            form_id: "form-1".into(),
            key: "public-key-123456".into(),
            ip: "203.0.113.7".into(),
            versioned: true,
            contact_name: "Test guest".into(),
            form_version: Some(2),
        })
    );

    // Origin mismatch: rejected before the backend ever sees the submission.
    let before = seen.lock().unwrap().len();
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            "acme.example.test",
            "https://evil.example.test",
            Some("public-key-123456"),
            Some("203.0.113.7"),
            "application/json",
            GOOD_BODY,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(seen.lock().unwrap().len(), before);

    // Unregistered host: generic 404, no backend call.
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            "other.example.test",
            "https://acme.example.test",
            Some("public-key-123456"),
            Some("203.0.113.7"),
            "application/json",
            GOOD_BODY,
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    // Missing key / IP / wrong content type / bad JSON / no consent.
    for (raw_req, want_status, want_code) in [
        (
            post(
                PATH,
                "acme.example.test",
                "https://acme.example.test",
                None,
                Some("203.0.113.7"),
                "application/json",
                GOOD_BODY,
            ),
            422,
            "COMMAND_KEY_REQUIRED",
        ),
        (
            post(
                PATH,
                "acme.example.test",
                "https://acme.example.test",
                Some("public-key-123456"),
                None,
                "application/json",
                GOOD_BODY,
            ),
            422,
            "MARKETING_PUBLIC_SUBMISSION_INVALID",
        ),
        (
            post(
                PATH,
                "acme.example.test",
                "https://acme.example.test",
                Some("public-key-123456"),
                Some("203.0.113.7"),
                "text/plain",
                GOOD_BODY,
            ),
            415,
            "CONTENT_TYPE_UNSUPPORTED",
        ),
        (
            post(
                PATH,
                "acme.example.test",
                "https://acme.example.test",
                Some("public-key-123456"),
                Some("203.0.113.7"),
                "application/json",
                "{nope",
            ),
            422,
            "INVALID_JSON",
        ),
        (
            post(
                PATH,
                "acme.example.test",
                "https://acme.example.test",
                Some("public-key-123456"),
                Some("203.0.113.7"),
                "application/json",
                "{\"versioned\":false,\"contactName\":\"Test guest\",\"contactDetail\":\"guest@example.invalid\",\"brief\":\"Room inquiry\",\"consentAccepted\":false,\"source\":\"hotel site\"}",
            ),
            422,
            "MARKETING_PUBLIC_SUBMISSION_INVALID",
        ),
    ] {
        let (status, body, _) = http(addr, raw_req).await;
        assert_eq!(status, want_status);
        assert_eq!(body["error"]["code"], want_code);
    }
    assert_eq!(seen.lock().unwrap().len(), before);

    // Oversized bounded body is rejected before consent capture.
    let big = format!(
        "{{\"versioned\":true,\"brief\":\"{}\"}}",
        "x".repeat(33 * 1024)
    );
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            "acme.example.test",
            "https://acme.example.test",
            Some("public-key-123456"),
            Some("203.0.113.7"),
            "application/json",
            &big,
        ),
    )
    .await;
    assert_eq!(status, 413);
    assert_eq!(body["error"]["code"], "BODY_TOO_LARGE");
}

#[tokio::test]
async fn actual_router_preserves_owner_rate_limit_and_unmounted_fails_closed() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let rate_limited = Target {
        backend: Arc::new(Probe {
            seen: seen.clone(),
            fail: Some(erpx_platform_shared_server::public::BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Conflict,
                "FORM_RATE_LIMIT",
                "Too many submissions. Try again later.",
            )),
        }),
        ..target(seen)
    };
    let addr = serve_router(router(vec![rate_limited]).unwrap()).await;
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            "acme.example.test",
            "https://acme.example.test",
            Some("public-key-123456"),
            Some("203.0.113.7"),
            "application/json",
            GOOD_BODY,
        ),
    )
    .await;
    assert_eq!(status, 429);
    assert_eq!(body["error"]["code"], "FORM_RATE_LIMIT");

    let addr = serve_router(
        router_unmounted(vec![(
            "acme.example.test".into(),
            "acme".into(),
            "https://acme.example.test".into(),
        )])
        .unwrap(),
    )
    .await;
    let (status, body, _) = http(
        addr,
        post(
            PATH,
            "acme.example.test",
            "https://acme.example.test",
            Some("public-key-123456"),
            Some("203.0.113.7"),
            "application/json",
            GOOD_BODY,
        ),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(
        body["error"]["code"],
        "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE"
    );
}
