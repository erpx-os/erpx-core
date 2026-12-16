//! Actual owner-local customer-portal HTTP router tests. Verified portal
//! sessions, purchases, Files and the owned transaction remain composition
//! responsibilities.
use erpx_customer_360_server::public::customer_portal::{
    CustomerPortalProjection, PortalAction, PortalCommandError, PortalCommandInput,
    PortalCommandOutcome,
};
use erpx_customer_360_server::public::customer_portal_http::{
    CustomerPortalHttpBackend, CustomerPortalHttpCommandFuture, CustomerPortalHttpCommandRequest,
    CustomerPortalHttpFuture, CustomerPortalHttpReadRequest, CustomerPortalHttpTarget,
    customer_portal_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Noop;

impl CustomerPortalHttpBackend for Noop {
    fn projection<'a>(
        &'a self,
        _: CustomerPortalHttpReadRequest<'a>,
    ) -> CustomerPortalHttpFuture<'a, CustomerPortalProjection> {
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
        _: CustomerPortalHttpCommandRequest<'a>,
    ) -> CustomerPortalHttpCommandFuture<'a, PortalCommandOutcome> {
        Box::pin(async {
            Err(BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into())
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Seen {
    host: String,
    holding: String,
    key: Option<String>,
    action: Option<String>,
    note: Option<String>,
    attachments: Vec<String>,
}

struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
    fail: Option<BusinessError>,
}

impl CustomerPortalHttpBackend for Probe {
    fn projection<'a>(
        &'a self,
        request: CustomerPortalHttpReadRequest<'a>,
    ) -> CustomerPortalHttpFuture<'a, CustomerPortalProjection> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                host: request.host.into(),
                holding: request.holding_slug.into(),
                key: None,
                action: None,
                note: None,
                attachments: Vec::new(),
            });
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(CustomerPortalProjection {
                items: Vec::new(),
                projection_version: "customer-order-v1",
            })
        })
    }

    fn command<'a>(
        &'a self,
        request: CustomerPortalHttpCommandRequest<'a>,
    ) -> CustomerPortalHttpCommandFuture<'a, PortalCommandOutcome> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(Seen {
                host: request.host.into(),
                holding: request.holding_slug.into(),
                key: Some(request.key.into()),
                action: Some(request.input.action.as_str().into()),
                note: Some(request.input.note.clone()),
                attachments: request.input.attachment_set_ids.clone(),
            });
            if let Some(error) = self.fail.clone() {
                return Err(error.into());
            }
            Ok(PortalCommandOutcome::new(
                "action".into(),
                "binding".into(),
                "order".into(),
                "request_support",
                "recorded".into(),
                100,
            ))
        })
    }
}

fn target(backend: Arc<dyn CustomerPortalHttpBackend>) -> CustomerPortalHttpTarget {
    CustomerPortalHttpTarget {
        host: "portal.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://portal.example.test".into(),
        backend,
    }
}

#[test]
fn target_configuration_requires_distinct_exact_holdings() {
    let backend: Arc<dyn CustomerPortalHttpBackend> = Arc::new(Noop);
    assert!(customer_portal_http_router(vec![target(backend.clone())]).is_ok());
    assert!(
        customer_portal_http_router(vec![target(backend.clone()), target(backend.clone())])
            .is_err()
    );
    for invalid in [
        CustomerPortalHttpTarget {
            origin: "http://portal.example.test".into(),
            ..target(backend.clone())
        },
        CustomerPortalHttpTarget {
            origin: "https://portal.example.test/path".into(),
            ..target(backend.clone())
        },
        CustomerPortalHttpTarget {
            holding_slug: "Acme".into(),
            ..target(backend.clone())
        },
        CustomerPortalHttpTarget {
            host: String::new(),
            ..target(backend.clone())
        },
    ] {
        assert!(customer_portal_http_router(vec![invalid]).is_err());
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

fn get(path: &str, host: &str, origin: Option<&str>) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\n{}Connection: close\r\n\r\n",
        origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default()
    )
}

fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}{}Connection: close\r\n\r\n{body}",
        body.len(),
        origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default(),
        key.map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default(),
    )
}

const COMMAND: &str = r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"request_support","note":"help","attachmentSetIds":["set-1"]}"#;

#[tokio::test]
async fn actual_router_reads_projection_and_accepts_idempotent_command() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_portal_http_router(vec![
        target(Arc::new(Probe {
            seen: seen.clone(),
            fail: None,
        })),
        CustomerPortalHttpTarget {
            host: "fail.example.test".into(),
            holding_slug: "fail".into(),
            origin: "https://fail.example.test".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: Some(BusinessError::new(
                    FailureKind::Forbidden,
                    "CUSTOMER_PORTAL_BINDING_EXPIRED",
                    "Expired.",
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

    let (status, body, raw) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-portal",
            "portal.example.test",
            None,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["projectionVersion"], "customer-order-v1");
    assert!(raw.contains("cache-control: private, no-store"));
    assert!(raw.contains("referrer-policy: no-referrer"));
    assert!(raw.contains("x-content-type-options: nosniff"));

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/acme/customer-portal",
            "portal.example.test",
            Some("https://portal.example.test"),
            Some("command-key-0001"),
            COMMAND,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["action"], "request_support");
    assert_eq!(body["data"]["bindingId"], "binding");
    assert_eq!(body["data"]["createdAt"], 100);
    assert_eq!(
        seen.lock().unwrap().last().cloned(),
        Some(Seen {
            host: "portal.example.test".into(),
            holding: "acme".into(),
            key: Some("command-key-0001".into()),
            action: Some("request_support".into()),
            note: Some("help".into()),
            attachments: vec!["set-1".into()],
        })
    );

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-portal?x=1",
            "portal.example.test",
            None,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CUSTOMER_PORTAL_REQUEST_INVALID");

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-portal",
            "portal.example.test",
            Some("https://other.example.test"),
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    let (status, body, _) = http(
        addr,
        get(
            "/api/v1/holdings/acme/customer-portal",
            "other.example.test",
            None,
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn command_requires_origin_key_content_type_and_bounded_body() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_portal_http_router(vec![
        target(Arc::new(Probe {
            seen: seen.clone(),
            fail: None,
        })),
        CustomerPortalHttpTarget {
            host: "fail.example.test".into(),
            holding_slug: "fail".into(),
            origin: "https://fail.example.test".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: Some(BusinessError::new(
                    FailureKind::Forbidden,
                    "CUSTOMER_PORTAL_BINDING_EXPIRED",
                    "Expired.",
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
    let path = "/api/v1/holdings/acme/customer-portal";

    for (origin, key, body, code) in [
        (None, Some("command-key-0001"), COMMAND, "ORIGIN_FORBIDDEN"),
        (
            Some("https://other.example.test"),
            Some("command-key-0001"),
            COMMAND,
            "ORIGIN_FORBIDDEN",
        ),
        (
            Some("https://portal.example.test"),
            None,
            COMMAND,
            "COMMAND_KEY_REQUIRED",
        ),
        (
            Some("https://portal.example.test"),
            Some("short"),
            COMMAND,
            "COMMAND_KEY_REQUIRED",
        ),
        (
            Some("https://portal.example.test"),
            Some("command-key-0001"),
            r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"request_support","unknown":1}"#,
            "CUSTOMER_PORTAL_REQUEST_INVALID",
        ),
    ] {
        let (status, response, _) =
            http(addr, post(path, "portal.example.test", origin, key, body)).await;
        let expected_status = if code == "ORIGIN_FORBIDDEN" { 403 } else { 422 };
        assert_eq!(status, expected_status, "code: {code}");
        assert_eq!(response["error"]["code"], code, "code: {code}");
    }

    let (status, body, _) = http(
        addr,
        post(
            path,
            "portal.example.test",
            Some("https://portal.example.test"),
            Some("command-key-0001"),
            r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"acknowledge_delivery","note":"ok"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["status"], "recorded");

    // Content-Type is the exact media type before ';', JS-trimmed: a mere
    // `application/json` prefix (`jsonx`) rejects, a charset passes.
    let ack = r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"acknowledge_delivery","note":"ok"}"#;
    for (content_type, expected_status) in [
        ("application/jsonx", 422),
        ("application/json; charset=utf-8", 200),
        ("application/json ; charset=utf-8", 200),
    ] {
        let raw = post(
            path,
            "portal.example.test",
            Some("https://portal.example.test"),
            Some("command-key-0001"),
            ack,
        )
        .replace(
            "Content-Type: application/json",
            &format!("Content-Type: {content_type}"),
        );
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, expected_status, "{content_type}");
        if expected_status == 422 {
            assert_eq!(
                body["error"]["code"], "CUSTOMER_PORTAL_REQUEST_INVALID",
                "{content_type}"
            );
        }
    }

    // The fake command backend fails for the other registered target.
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/holdings/fail/customer-portal",
            "fail.example.test",
            Some("https://fail.example.test"),
            Some("command-key-0001"),
            COMMAND,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "CUSTOMER_PORTAL_BINDING_EXPIRED");
}

#[test]
fn command_input_denies_unknown_and_unbounded_fields() {
    for invalid in [
        r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"acknowledge_delivery","extra":true}"#,
        r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"unknown"}"#,
    ] {
        assert!(serde_json::from_str::<PortalCommandInput>(invalid).is_err());
    }
    for invalid in [
        r#"{"bindingId":"binding","expectedBindingVersion":0,"action":"acknowledge_delivery"}"#,
        r#"{"bindingId":"","expectedBindingVersion":3,"action":"acknowledge_delivery"}"#,
        r#"{"bindingId":"binding","expectedBindingVersion":3,"action":"request_support","attachmentSetIds":[""]}"#,
    ] {
        let input: PortalCommandInput = serde_json::from_str(invalid).unwrap();
        assert!(input.validate().is_err(), "{invalid}");
    }
    let input: PortalCommandInput = serde_json::from_str(COMMAND).unwrap();
    assert_eq!(input.attachment_set_ids, vec!["set-1".to_owned()]);
    input.validate().unwrap();
}

#[test]
fn command_input_coerces_expected_binding_version_like_ts() {
    // z.coerce.number(): numeric strings, integral floats, and booleans land
    // on an integer; validate() then enforces positive (empty string -> 0).
    for (raw, version) in [
        ("3", 3),
        ("\"3\"", 3),
        ("\" 3 \"", 3),
        ("3.0", 3),
        ("3e0", 3),
        ("\"0x3\"", 3),
        ("\"0X3\"", 3),
        ("\"0b11\"", 3),
        ("\"0B11\"", 3),
        ("\"0o3\"", 3),
        ("\"0O3\"", 3),
        ("\"\\uFEFF0x3\\uFEFF\"", 3),
        ("\"\\uFEFF3\"", 3),
        ("true", 1),
    ] {
        let body = format!(
            r#"{{"bindingId":"binding","expectedBindingVersion":{raw},"action":"acknowledge_delivery"}}"#
        );
        let input: PortalCommandInput = serde_json::from_str(&body).unwrap();
        assert_eq!(input.expected_binding_version, version, "{body}");
        input.validate().unwrap();
    }
    // Every ECMAScript White_Space/Line_Terminator code point (25) trims.
    const JS_WS: [char; 25] = [
        '\u{0009}', '\u{000a}', '\u{000b}', '\u{000c}', '\u{000d}', '\u{0020}', '\u{00a0}',
        '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}',
        '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200a}', '\u{2028}', '\u{2029}',
        '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
    ];
    for c in JS_WS {
        let body = format!(
            "{{\"bindingId\":\"binding\",\"expectedBindingVersion\":\"\\u{:04x}3\\u{:04x}\",\"action\":\"acknowledge_delivery\"}}",
            c as u32, c as u32
        );
        let input: PortalCommandInput = serde_json::from_str(&body).unwrap();
        assert_eq!(
            input.expected_binding_version, 3,
            "U+{:04X} {body}",
            c as u32
        );
    }
    // JS Number() does not treat U+0085 (NEL), U+001C..U+001F, U+200B, or
    // U+180E as whitespace, unlike Rust trim.
    // Signed non-decimal literals and malformed radix digits are NaN in JS.
    for raw in [
        "\"abc\"",
        "3.5",
        "\"3.5\"",
        "null",
        "[]",
        "{}",
        "\"\\u00853\"",
        "\"\\u001c3\"",
        "\"\\u001d3\"",
        "\"\\u001e3\"",
        "\"\\u001f3\"",
        "\"\\u200b3\"",
        "\"\\u180e3\"",
        "\"+0x3\"",
        "\"-0x3\"",
        "\"0x\"",
        "\"0b2\"",
        "\"0o8\"",
        "\"0x3g\"",
        "\"1_0\"",
    ] {
        let body = format!(
            r#"{{"bindingId":"binding","expectedBindingVersion":{raw},"action":"acknowledge_delivery"}}"#
        );
        assert!(
            serde_json::from_str::<PortalCommandInput>(&body).is_err(),
            "{body}"
        );
    }
    for raw in ["\"0\"", "\"\""] {
        let body = format!(
            r#"{{"bindingId":"binding","expectedBindingVersion":{raw},"action":"acknowledge_delivery"}}"#
        );
        let input: PortalCommandInput = serde_json::from_str(&body).unwrap();
        assert_eq!(input.expected_binding_version, 0, "{body}");
        assert!(input.validate().is_err(), "{body}");
    }
}

#[test]
fn command_input_normalized_trims_js_whitespace() {
    // JS String.prototype.trim strips U+FEFF, which Rust trim() leaves behind.
    let body = "{\"bindingId\":\"\\uFEFFbinding\\uFEFF\",\"expectedBindingVersion\":3,\"action\":\"acknowledge_delivery\",\"note\":\"\\uFEFFhelp\\uFEFF\"}";
    let input: PortalCommandInput = serde_json::from_str(body).unwrap();
    let input = input.normalized().unwrap();
    assert_eq!(input.binding_id, "binding");
    assert_eq!(input.note, "help");
    // NBSP and U+2028 are JS whitespace too.
    let body = "{\"bindingId\":\"\\u00A0binding\\u2028\",\"expectedBindingVersion\":3,\"action\":\"acknowledge_delivery\"}";
    let input: PortalCommandInput = serde_json::from_str(body).unwrap();
    assert_eq!(input.normalized().unwrap().binding_id, "binding");
    // U+001C and U+0085 are Rust whitespace but not JS whitespace: they stay
    // and fail the bounded/control validation, as in the TS schema path.
    for body in [
        "{\"bindingId\":\"\\u001cbinding\\u001c\",\"expectedBindingVersion\":3,\"action\":\"acknowledge_delivery\"}",
        "{\"bindingId\":\"\\u001dbinding\",\"expectedBindingVersion\":3,\"action\":\"acknowledge_delivery\"}",
        "{\"bindingId\":\"\\u001ebinding\",\"expectedBindingVersion\":3,\"action\":\"acknowledge_delivery\"}",
        "{\"bindingId\":\"\\u0085binding\",\"expectedBindingVersion\":3,\"action\":\"acknowledge_delivery\"}",
    ] {
        let input: PortalCommandInput = serde_json::from_str(body).unwrap();
        assert!(input.normalized().is_err(), "{body}");
    }
    // All 25 JS whitespace code points trim from bindingId and note.
    const JS_WS: [char; 25] = [
        '\u{0009}', '\u{000a}', '\u{000b}', '\u{000c}', '\u{000d}', '\u{0020}', '\u{00a0}',
        '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}',
        '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200a}', '\u{2028}', '\u{2029}',
        '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
    ];
    for c in JS_WS {
        let input = PortalCommandInput {
            binding_id: format!("{c}binding{c}"),
            expected_binding_version: 3,
            action: PortalAction::AcknowledgeDelivery,
            note: format!("{c}help{c}"),
            attachment_set_ids: vec![],
        };
        let input = input.normalized().unwrap();
        assert_eq!(input.binding_id, "binding", "U+{:04X}", c as u32);
        assert_eq!(input.note, "help", "U+{:04X}", c as u32);
    }
    // Zero-width space / Mongolian vowel separator are never JS-trimmed.
    for c in ['\u{200b}', '\u{180e}'] {
        let input = PortalCommandInput {
            binding_id: format!("{c}binding{c}"),
            expected_binding_version: 3,
            action: PortalAction::AcknowledgeDelivery,
            note: String::new(),
            attachment_set_ids: vec![],
        };
        let input = input.normalized().unwrap();
        assert_eq!(
            input.binding_id,
            format!("{c}binding{c}"),
            "U+{:04X}",
            c as u32
        );
    }
}

struct RequiredBackend(u8);
impl CustomerPortalHttpBackend for RequiredBackend {
    fn projection<'a>(
        &'a self,
        _: CustomerPortalHttpReadRequest<'a>,
    ) -> CustomerPortalHttpFuture<'a, CustomerPortalProjection> {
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
        _: CustomerPortalHttpCommandRequest<'a>,
    ) -> CustomerPortalHttpCommandFuture<'a, PortalCommandOutcome> {
        Box::pin(async move { Err(PortalCommandError::AttachmentRequired { required: self.0 }) })
    }
}
#[tokio::test]
async fn command_trims_padded_binding_and_note_before_backend() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_portal_http_router(vec![target(Arc::new(Probe {
        seen: seen.clone(),
        fail: None,
    }))])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (status,body,_)=http(addr,post("/api/v1/holdings/acme/customer-portal","portal.example.test",Some("https://portal.example.test"),Some("command-key-0001"),r#"{"bindingId":"  binding  ","expectedBindingVersion":3,"action":"request_support","note":"  help  ","attachmentSetIds":["set-1"]}"#)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["bindingId"], "binding");
    let seen = seen.lock().unwrap();
    let last = seen.last().unwrap();
    assert_eq!(last.note.as_deref(), Some("help"));
    assert_eq!(last.attachments, vec!["set-1".to_owned()]);
    server.abort();
}
#[tokio::test]
async fn command_coerces_string_expected_binding_version_before_backend() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = customer_portal_http_router(vec![target(Arc::new(Probe {
        seen: seen.clone(),
        fail: None,
    }))])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (status,body,_)=http(addr,post("/api/v1/holdings/acme/customer-portal","portal.example.test",Some("https://portal.example.test"),Some("command-key-0001"),r#"{"bindingId":"binding","expectedBindingVersion":"3","action":"acknowledge_delivery"}"#)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["bindingId"], "binding");
    let (status,body,_)=http(addr,post("/api/v1/holdings/acme/customer-portal","portal.example.test",Some("https://portal.example.test"),Some("command-key-0001"),r#"{"bindingId":"binding","expectedBindingVersion":3.5,"action":"acknowledge_delivery"}"#)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "CUSTOMER_PORTAL_REQUEST_INVALID");
    server.abort();
}
#[tokio::test]
async fn required_count_is_preserved_in_http_error() {
    for required in [1, 2, 100] {
        let router =
            customer_portal_http_router(vec![target(Arc::new(RequiredBackend(required)))]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let (status, body, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/customer-portal",
                "portal.example.test",
                Some("https://portal.example.test"),
                Some("command-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error":{"code":"ATTACHMENT_REQUIRED","message":format!("At least {required} customer_support_evidence file(s) are required.")}})
        );
        server.abort();
    }
}
