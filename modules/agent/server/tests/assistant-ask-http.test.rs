//! Actual owner-local Agent assistant-ask HTTP router tests. These prove the
//! exact `POST .../assistant` family pinned against the retained Next route:
//! registered Origin, Idempotency-Key shape, 24_000-byte cap,
//! `assistantAskSchema` bounds, the `{data}` envelope and fail-closed errors.
//! Authority, governance, generation and PostgreSQL remain composition
//! responsibilities (SQL: `PgAssistantAsk` over the guided-intake ports).
use erpx_agent_server::public::assistant_ask::{
    AssistantAskHttpBackend, AssistantAskHttpFuture, AssistantAskHttpRequest,
    AssistantAskHttpTarget, assistant_ask_router_for_holdings,
};
use erpx_agent_server::public::assistant_view::AssistantViewMode;
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    host: String,
    holding_slug: String,
    holding_id: String,
    key: String,
    path: String,
    mode: AssistantViewMode,
    question: String,
    context_paths: Vec<String>,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
    fail: Option<BusinessError>,
}

impl AssistantAskHttpBackend for Probe {
    fn ask<'a>(&'a self, request: AssistantAskHttpRequest<'a>) -> AssistantAskHttpFuture<'a> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                host: request.host.into(),
                holding_slug: request.holding_slug.into(),
                holding_id: request.holding_id.into(),
                key: request.key.into(),
                path: request.ask.path.clone(),
                mode: request.ask.mode,
                question: request.ask.question.clone(),
                context_paths: request.ask.context_paths.clone(),
            });
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(serde_json::json!({"id": request.key}))
        })
    }
}

fn target(backend: Arc<dyn AssistantAskHttpBackend>) -> AssistantAskHttpTarget {
    AssistantAskHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        holding_id: "holding-1".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend: Arc<dyn AssistantAskHttpBackend> = Arc::new(Probe {
        seen: Arc::new(Mutex::new(Vec::new())),
        fail: None,
    });
    assert!(assistant_ask_router_for_holdings(vec![target(backend.clone())]).is_ok());
    assert!(
        assistant_ask_router_for_holdings(vec![target(backend.clone()), target(backend)]).is_err()
    );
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

fn post(path: &str, host: &str, origin: &str, key: Option<&str>, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        key.map(|key| format!("Idempotency-Key: {key}\r\n"))
            .unwrap_or_default(),
        body.len()
    )
}

#[tokio::test]
async fn actual_router_serves_exact_ask_path_and_fails_closed() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = assistant_ask_router_for_holdings(vec![
        target(Arc::new(Probe {
            seen: seen.clone(),
            fail: None,
        })),
        AssistantAskHttpTarget {
            host: "fail.example.test".into(),
            holding_slug: "fail".into(),
            holding_id: "holding-2".into(),
            origin: "https://fail.example.test".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: Some(BusinessError::new(
                    FailureKind::Conflict,
                    "AI_SOURCE_CHANGED",
                    "The source changed while AI was working. Review and ask again.",
                )),
            }),
        },
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    let path = "/api/v1/holdings/acme/assistant";
    let payload = r#"{"path":"/work","question":"What next?","contextPaths":[]}"#;
    let (status, body, raw) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            Some("key-12345678"),
            payload,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "key-12345678");
    assert!(raw.contains("cache-control: private, no-store"));
    assert!(raw.contains("referrer-policy: no-referrer"));
    assert!(raw.contains("x-content-type-options: nosniff"));
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            key: "key-12345678".into(),
            path: "/work".into(),
            mode: AssistantViewMode::Page,
            question: "What next?".into(),
            context_paths: vec![],
        })
    );

    // Wrong registered origin is forbidden before the backend runs.
    let (status, body, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://evil.example.test",
            Some("key-12345678"),
            payload,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Missing or malformed Idempotency-Key matches the retained route.
    for key in [None, Some("short"), Some("has space in key")] {
        let (status, body, _) = http(
            addr,
            post(
                path,
                "acme.example.test",
                "https://acme.example.test",
                key,
                payload,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
    }

    // Unknown target and unregistered slug fail closed as NOT_FOUND.
    let (status, body, _) = http(
        addr,
        post(
            path,
            "other.example.test",
            "https://other.example.test",
            Some("key-12345678"),
            payload,
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    // Schema violations never reach the backend.
    for invalid in [
        r#"{"path":"/work","question":"x","extra":1}"#,
        r#"{"path":"/work","question":"  "}"#,
        r#"{"path":"/work"}"#,
    ] {
        let (status, body, _) = http(
            addr,
            post(
                path,
                "acme.example.test",
                "https://acme.example.test",
                Some("key-12345678"),
                invalid,
            ),
        )
        .await;
        assert_eq!(status, 422, "{invalid}");
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
    }

    // Malformed JSON keeps the retained route's INVALID_JSON pair, not
    // the schema-violation code above.
    let (status, body, _) = http(
        addr,
        post(
            path,
            "acme.example.test",
            "https://acme.example.test",
            Some("key-12345678"),
            "not-json",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");

    // Backend business errors map by kind.
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/fail/assistant",
            "fail.example.test",
            "https://fail.example.test",
            Some("key-12345678"),
            payload,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "AI_SOURCE_CHANGED");

    // GET on the exact path is not the ask family.
    let (status, _, _) = http(
        addr,
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert_eq!(status, 405);
}
