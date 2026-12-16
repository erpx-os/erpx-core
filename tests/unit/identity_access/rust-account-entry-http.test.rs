//! Actual owner-local HTTP router tests for the wave-1 Account entry
//! surface (`account_entry_http`): `POST /api/v1/join`,
//! `GET|POST /api/v1/account/quick-access/{area}`,
//! `GET|POST /api/v1/account/iam/{...path}`,
//! `GET /api/v1/account/work-context` and
//! `GET|POST /api/v1/front-access/quick-access`.
//!
//! These prove registered-Host target resolution, the exact Origin
//! guards, command-body strictness, query scope guards and error
//! mapping of the retained TypeScript routes. They do not prove the
//! session, verified-email, Holding-binding, workspace-scope or
//! owner-unit resolution owned by the composition backends.
use erpx_identity_access_server::public::account_entry_http::{
    AccountEntryFuture, AccountIamBackend, AccountIamCommand, AccountIamRequest, AccountIamTarget,
    AccountJoinBackend, AccountJoinRequest, AccountJoinTarget, AccountQuickAccessBackend,
    AccountQuickAccessCommand, AccountQuickAccessRequest, AccountQuickAccessTarget,
    AccountWorkContextBackend, AccountWorkContextRequest, AccountWorkContextResponse,
    FrontQuickAccessApp, FrontQuickAccessBackend, FrontQuickAccessCommand, FrontQuickAccessRequest,
    FrontQuickAccessTarget, WorkContextCookie, account_iam_router, account_join_router,
    account_quick_access_router, account_work_context_router, front_quick_access_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

type Seen = Arc<Mutex<Vec<String>>>;

fn seen_new() -> Seen {
    Arc::new(Mutex::new(Vec::new()))
}

fn conflict(code: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, "Synthetic changed state.")
}

struct JoinProbe {
    seen: Seen,
    fail: bool,
}

impl AccountJoinBackend for JoinProbe {
    fn execute<'a>(
        &'a self,
        request: AccountJoinRequest<'a>,
    ) -> AccountEntryFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}",
                request.host, request.holding, request.token
            ));
            if self.fail {
                return Err(conflict("JOIN_CHANGED"));
            }
            Ok(serde_json::json!({"joined": true}))
        })
    }
}

struct QuickAccessProbe {
    seen: Seen,
    fail: bool,
}

impl AccountQuickAccessBackend for QuickAccessProbe {
    fn execute<'a>(
        &'a self,
        request: AccountQuickAccessRequest<'a>,
    ) -> AccountEntryFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let label = match &request.command {
                AccountQuickAccessCommand::Read { area, from } => {
                    format!("read|{}|{from:?}", area.as_str())
                }
                AccountQuickAccessCommand::Save {
                    area,
                    pinned_ids,
                    expected_version,
                    idempotency_key,
                    from,
                } => format!(
                    "save|{}|{idempotency_key}|{pinned_ids:?}|{expected_version}|{from:?}",
                    area.as_str()
                ),
            };
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{label}", request.host));
            if self.fail {
                return Err(conflict("QUICK_ACCESS_CHANGED"));
            }
            Ok(serde_json::json!({"ok": true}))
        })
    }
}

struct IamProbe {
    seen: Seen,
    fail: bool,
}

impl AccountIamBackend for IamProbe {
    fn execute<'a>(
        &'a self,
        request: AccountIamRequest<'a>,
    ) -> AccountEntryFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let label = match &request.command {
                AccountIamCommand::MfaForward { path, body } => {
                    format!(
                        "mfa|{path}|{}|{}",
                        body.len(),
                        String::from_utf8_lossy(body)
                    )
                }
                AccountIamCommand::EmergencyActive => "emergency/active".into(),
                AccountIamCommand::SecuritySeed => "security-seed".into(),
                AccountIamCommand::EmergencyActivate {
                    input,
                    idempotency_key,
                } => format!("activate|{idempotency_key}|{input}"),
                AccountIamCommand::EmergencyRevoke {
                    input,
                    idempotency_key,
                } => format!("revoke|{idempotency_key}|{input}"),
                AccountIamCommand::SessionsRevoke { id } => format!("sessions|{id}"),
            };
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{label}", request.host));
            if self.fail {
                return Err(conflict("IAM_CHANGED"));
            }
            if let AccountIamCommand::MfaForward { path, body } = &request.command {
                return Ok(serde_json::json!({
                    "data": {"path": path, "bytes": body.len()},
                    "context": {"userId": "u1"},
                }));
            }
            Ok(serde_json::json!({"ok": true}))
        })
    }
}

struct WorkContextProbe {
    seen: Seen,
    cookie: bool,
}

impl AccountWorkContextBackend for WorkContextProbe {
    fn execute<'a>(
        &'a self,
        request: AccountWorkContextRequest<'a>,
    ) -> AccountEntryFuture<'a, AccountWorkContextResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{:?}",
                request.host, request.from, request.company_id
            ));
            Ok(AccountWorkContextResponse {
                data: serde_json::json!({"ok": true}),
                cookie: self.cookie.then(|| WorkContextCookie {
                    holding_id: "h1".into(),
                    company_id: "c1".into(),
                }),
            })
        })
    }
}

struct FrontProbe {
    seen: Seen,
    fail: bool,
}

impl FrontQuickAccessBackend for FrontProbe {
    fn execute<'a>(
        &'a self,
        request: FrontQuickAccessRequest<'a>,
    ) -> AccountEntryFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let label = match &request.command {
                FrontQuickAccessCommand::Read { app } => format!("read|{}", app.as_str()),
                FrontQuickAccessCommand::Save {
                    app,
                    pinned_ids,
                    expected_version,
                    idempotency_key,
                } => format!(
                    "save|{}|{idempotency_key}|{pinned_ids:?}|{expected_version}",
                    app.as_str()
                ),
            };
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{label}", request.host));
            if self.fail {
                return Err(conflict("FRONT_CHANGED"));
            }
            Ok(serde_json::json!({"ok": true}))
        })
    }
}

const HOST: &str = "account.example.test";
const ORIGIN: &str = "https://account.example.test";
const FAIL_HOST: &str = "fail.example.test";

fn join_target(host: &str, seen: Seen, fail: bool) -> AccountJoinTarget {
    AccountJoinTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(JoinProbe { seen, fail }),
    }
}

fn quick_access_target(host: &str, seen: Seen, fail: bool) -> AccountQuickAccessTarget {
    AccountQuickAccessTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(QuickAccessProbe { seen, fail }),
    }
}

fn iam_target(host: &str, account_audience: bool, seen: Seen, fail: bool) -> AccountIamTarget {
    AccountIamTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        account_audience,
        backend: Arc::new(IamProbe { seen, fail }),
    }
}

use erpx_identity_access_server::public::account_entry_http::AccountWorkContextTarget;

fn work_context_target(host: &str, seen: Seen, cookie: bool) -> AccountWorkContextTarget {
    AccountWorkContextTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(WorkContextProbe { seen, cookie }),
    }
}

fn front_target(
    host: &str,
    app: FrontQuickAccessApp,
    seen: Seen,
    fail: bool,
) -> FrontQuickAccessTarget {
    FrontQuickAccessTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        app,
        backend: Arc::new(FrontProbe { seen, fail }),
    }
}

#[test]
fn entry_router_configuration_requires_distinct_exact_hosts_and_origins() {
    let seen = seen_new();
    let join = |host: &str, origin: &str| AccountJoinTarget {
        host: host.into(),
        origin: origin.into(),
        backend: Arc::new(JoinProbe {
            seen: seen.clone(),
            fail: false,
        }),
    };
    assert!(account_join_router(vec![join(HOST, ORIGIN)]).is_ok());
    assert!(account_join_router(vec![]).is_ok());
    let duplicate = account_join_router(vec![join(HOST, ORIGIN), join(HOST, ORIGIN)]).unwrap_err();
    assert_eq!(duplicate.code, "ACCOUNT_JOIN_HTTP_CONFIGURATION_INVALID");
    assert_eq!(
        duplicate.message,
        "Use exact distinct registered Account Host targets."
    );
    let mismatch = account_join_router(vec![join(HOST, "https://other.example.test")]).unwrap_err();
    assert_eq!(mismatch.code, "ACCOUNT_JOIN_HTTP_CONFIGURATION_INVALID");
    let empty_host = account_join_router(vec![join("", ORIGIN)]).unwrap_err();
    assert_eq!(empty_host.code, "ACCOUNT_JOIN_HTTP_CONFIGURATION_INVALID");

    let qa = |host: &str, origin: &str| AccountQuickAccessTarget {
        host: host.into(),
        origin: origin.into(),
        backend: Arc::new(QuickAccessProbe {
            seen: seen.clone(),
            fail: false,
        }),
    };
    assert_eq!(
        account_quick_access_router(vec![qa(HOST, ORIGIN), qa(HOST, ORIGIN)])
            .unwrap_err()
            .code,
        "ACCOUNT_QUICK_ACCESS_HTTP_CONFIGURATION_INVALID"
    );
    assert_eq!(
        account_quick_access_router(vec![qa(HOST, "https://other.example.test")])
            .unwrap_err()
            .code,
        "ACCOUNT_QUICK_ACCESS_HTTP_CONFIGURATION_INVALID"
    );

    let iam = |host: &str, origin: &str| AccountIamTarget {
        host: host.into(),
        origin: origin.into(),
        account_audience: true,
        backend: Arc::new(IamProbe {
            seen: seen.clone(),
            fail: false,
        }),
    };
    assert_eq!(
        account_iam_router(vec![iam(HOST, ORIGIN), iam(HOST, ORIGIN)])
            .unwrap_err()
            .code,
        "ACCOUNT_IAM_HTTP_CONFIGURATION_INVALID"
    );
    assert_eq!(
        account_iam_router(vec![iam("", ORIGIN)]).unwrap_err().code,
        "ACCOUNT_IAM_HTTP_CONFIGURATION_INVALID"
    );

    let wc = |host: &str, origin: &str| AccountWorkContextTarget {
        host: host.into(),
        origin: origin.into(),
        backend: Arc::new(WorkContextProbe {
            seen: seen.clone(),
            cookie: false,
        }),
    };
    assert_eq!(
        account_work_context_router(vec![wc(HOST, ORIGIN), wc(HOST, ORIGIN)])
            .unwrap_err()
            .code,
        "ACCOUNT_WORK_CONTEXT_HTTP_CONFIGURATION_INVALID"
    );
    assert_eq!(
        account_work_context_router(vec![wc(HOST, "https://other.example.test")])
            .unwrap_err()
            .code,
        "ACCOUNT_WORK_CONTEXT_HTTP_CONFIGURATION_INVALID"
    );

    let front = |host: &str, origin: &str| FrontQuickAccessTarget {
        host: host.into(),
        origin: origin.into(),
        app: FrontQuickAccessApp::Pms,
        backend: Arc::new(FrontProbe {
            seen: seen.clone(),
            fail: false,
        }),
    };
    assert_eq!(
        front_quick_access_router(vec![front(HOST, ORIGIN), front(HOST, ORIGIN)])
            .unwrap_err()
            .code,
        "FRONT_QUICK_ACCESS_HTTP_CONFIGURATION_INVALID"
    );
    assert_eq!(
        front_quick_access_router(vec![front(HOST, "https://other.example.test")])
            .unwrap_err()
            .code,
        "FRONT_QUICK_ACCESS_HTTP_CONFIGURATION_INVALID"
    );
    assert!(seen.lock().unwrap().is_empty());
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
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Cookie: erpx=session\r\nConnection: close\r\n\r\n"
    )
}

fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Cookie: erpx=session\r\nContent-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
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

fn join_body(holding: &str, token_len: usize) -> String {
    format!(
        r#"{{"holding":"{holding}","token":"{}"}}"#,
        "t".repeat(token_len)
    )
}

#[tokio::test]
async fn join_router_dispatches_exact_command_on_exact_origin() {
    let seen = seen_new();
    let router = account_join_router(vec![
        join_target(HOST, seen.clone(), false),
        join_target(FAIL_HOST, seen.clone(), true),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let token = "t".repeat(64);

    let (status, value, headers) = http(
        addr,
        post(
            "/api/v1/join",
            HOST,
            Some(ORIGIN),
            None,
            &join_body("acme", 64),
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(value, serde_json::json!({"data": {"joined": true}}));
    assert!(!headers.contains("cache-control: private, no-store"));
    assert_eq!(*seen.lock().unwrap(), vec![format!("{HOST}|acme|{token}")]);

    // Missing Origin is allowed (`betaBody` supplied-only guard).
    seen.lock().unwrap().clear();
    let (status, _, _) = http(
        addr,
        post("/api/v1/join", HOST, None, None, &join_body("acme", 64)),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(seen.lock().unwrap().len(), 1);

    // Backend failure maps by kind/code.
    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/join",
            FAIL_HOST,
            Some(&format!("https://{FAIL_HOST}")),
            None,
            &join_body("acme", 64),
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "JOIN_CHANGED");
}

#[tokio::test]
async fn join_router_rejects_unknown_host_wrong_origin_and_bad_bodies() {
    let seen = seen_new();
    let router = account_join_router(vec![join_target(HOST, seen.clone(), false)]).unwrap();
    let addr = serve_router(router).await;

    let (status, _, _) = http(
        addr,
        post(
            "/api/v1/join",
            "unknown.example.test",
            Some("https://unknown.example.test"),
            None,
            &join_body("acme", 64),
        ),
    )
    .await;
    assert_eq!(status, 404);

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/join",
            HOST,
            Some("https://other.example.test"),
            None,
            &join_body("acme", 64),
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(body["error"]["message"], "Use the application origin.");

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/join",
            HOST,
            Some(ORIGIN),
            None,
            &join_body("acme", 63),
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
    assert_eq!(
        body["error"]["message"],
        "String must contain exactly 64 character(s)"
    );

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/join",
            HOST,
            Some(ORIGIN),
            None,
            &join_body(&"h".repeat(51), 64),
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["message"],
        "String must contain at most 50 character(s)"
    );

    let (status, body, _) = http(
        addr,
        post("/api/v1/join", HOST, Some(ORIGIN), None, "not-json"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");

    let (status, body, _) = http(addr, post("/api/v1/join", HOST, Some(ORIGIN), None, "[]")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["message"], "Expected object, received array.");

    let big = format!(r#"{{"holding":"acme","token":"{}"}}"#, "t".repeat(24_100));
    let (status, body, _) = http(addr, post("/api/v1/join", HOST, Some(ORIGIN), None, &big)).await;
    assert_eq!(status, 413);
    assert_eq!(body["error"]["code"], "INPUT_TOO_LARGE");

    assert!(seen.lock().unwrap().is_empty());
}

const QA_KEY: &str = "save-account-0001";
const QA_BODY: &str = r#"{"pinnedIds":["a","b"],"expectedVersion":2}"#;

#[tokio::test]
async fn account_quick_access_dispatches_reads_and_saves_with_exact_scope() {
    let seen = seen_new();
    let router = account_quick_access_router(vec![
        quick_access_target(HOST, seen.clone(), false),
        quick_access_target(FAIL_HOST, seen.clone(), true),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let base = "/api/v1/account/quick-access";

    for (path, label) in [
        (
            format!("{base}/my-access"),
            format!("{HOST}|read|my-access|None"),
        ),
        (
            format!("{base}/security"),
            format!("{HOST}|read|security|None"),
        ),
        (
            format!("{base}/work-role?from=/holdings/acme/people"),
            format!("{HOST}|read|work-role|Some(\"/holdings/acme/people\")"),
        ),
    ] {
        let (status, value, headers) = http(addr, get(&path, HOST, None)).await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(value, serde_json::json!({"data": {"ok": true}}), "{path}");
        assert!(
            headers.contains("cache-control: private, no-store"),
            "{path}"
        );
        assert_eq!(seen.lock().unwrap().last().unwrap(), &label, "{path}");
    }

    let (status, _, headers) = http(
        addr,
        post(
            &format!("{base}/work-role?from=/holdings/acme/people"),
            HOST,
            Some(ORIGIN),
            Some(QA_KEY),
            QA_BODY,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!(
            "{HOST}|save|work-role|{QA_KEY}|Some([\"a\", \"b\"])|2|Some(\"/holdings/acme/people\")"
        )
    );

    // Null pin list is the schema's clear-pins form.
    let (status, _, _) = http(
        addr,
        post(
            &format!("{base}/my-access"),
            HOST,
            Some(ORIGIN),
            Some(QA_KEY),
            r#"{"pinnedIds":null,"expectedVersion":0}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("{HOST}|save|my-access|{QA_KEY}|None|0|None")
    );

    let (status, body, _) = http(
        addr,
        get(
            &format!("{base}/security"),
            FAIL_HOST,
            Some(&format!("https://{FAIL_HOST}")),
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "QUICK_ACCESS_CHANGED");
}

#[tokio::test]
async fn account_quick_access_rejects_bad_area_from_key_origin_and_bodies() {
    let seen = seen_new();
    let router =
        account_quick_access_router(vec![quick_access_target(HOST, seen.clone(), false)]).unwrap();
    let addr = serve_router(router).await;
    let base = "/api/v1/account/quick-access";

    let (status, body, _) = http(addr, get(&format!("{base}/bogus"), HOST, None)).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    assert_eq!(body["error"]["message"], "Unknown account area.");

    for path in [
        format!("{base}/work-role"),
        format!("{base}/work-role?from=/people"),
        format!("{base}/work-role?from=https://evil.example.test/holdings/acme"),
    ] {
        let (status, body, _) = http(addr, get(&path, HOST, None)).await;
        assert_eq!(status, 422, "{path}");
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED", "{path}");
        assert_eq!(
            body["error"]["message"], "Select a current workspace to save your shortcuts.",
            "{path}"
        );
    }

    for (key, body_text) in [
        (None, QA_BODY),
        (Some("short"), QA_BODY),
        (Some("bad key with spaces"), QA_BODY),
    ] {
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/security"),
                HOST,
                Some(ORIGIN),
                key,
                body_text,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "A valid Idempotency-Key is required."
        );
    }

    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/security"),
            HOST,
            Some("https://other.example.test"),
            Some(QA_KEY),
            QA_BODY,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

    // Missing Origin is allowed for account quick-access saves.
    let (status, _, _) = http(
        addr,
        post(
            &format!("{base}/security"),
            HOST,
            None,
            Some(QA_KEY),
            QA_BODY,
        ),
    )
    .await;
    assert_eq!(status, 200);
    seen.lock().unwrap().clear();

    for (body_text, message) in [
        (
            r#"{"pinnedIds":["a","a"],"expectedVersion":0}"#,
            "Choose each shortcut once.",
        ),
        (
            r#"{"pinnedIds":[],"expectedVersion":0,"extra":1}"#,
            "Unrecognized key(s) in object.",
        ),
        (r#"{"expectedVersion":0}"#, "Required"),
        (
            r#"{"pinnedIds":[],"expectedVersion":-1}"#,
            "Number must be greater than or equal to 0",
        ),
        (
            r#"{"pinnedIds":["1","2","3","4","5","6","7"],"expectedVersion":0}"#,
            "Array must contain at most 6 element(s)",
        ),
    ] {
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/my-access"),
                HOST,
                Some(ORIGIN),
                Some(QA_KEY),
                body_text,
            ),
        )
        .await;
        assert_eq!(status, 422, "{body_text}");
        assert_eq!(body["error"]["message"], message, "{body_text}");
    }

    assert!(seen.lock().unwrap().is_empty());
}

const HOLDING_HOST: &str = "acme.example.test";
const IAM_KEY: &str = "iam-command-key-1";

#[tokio::test]
async fn account_iam_dispatches_emergency_seed_revoke_and_mfa_forward() {
    let seen = seen_new();
    let router = account_iam_router(vec![
        iam_target(HOST, true, seen.clone(), false),
        iam_target(HOLDING_HOST, false, seen.clone(), false),
        iam_target(FAIL_HOST, true, seen.clone(), true),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let base = "/api/v1/account/iam";

    let (status, value, headers) =
        http(addr, get(&format!("{base}/emergency/active"), HOST, None)).await;
    assert_eq!(status, 200);
    assert_eq!(value, serde_json::json!({"data": {"ok": true}}));
    assert!(headers.contains("cache-control: no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("{HOST}|emergency/active")
    );

    // GET default on the Account audience is the security seed.
    let (status, _, _) = http(addr, get(base, HOST, None)).await;
    assert_eq!(status, 200);
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("{HOST}|security-seed")
    );
    let (status, _, _) = http(addr, get(&format!("{base}/anything"), HOST, None)).await;
    assert_eq!(status, 200);
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("{HOST}|security-seed")
    );

    // Emergency commands carry the raw input and the route key.
    for (path, verb) in [
        ("emergency/activate", "activate"),
        ("emergency/revoke", "revoke"),
    ] {
        let (status, _, _) = http(
            addr,
            post(
                &format!("{base}/{path}"),
                HOST,
                Some(ORIGIN),
                Some(IAM_KEY),
                r#"{"reason":"drill"}"#,
            ),
        )
        .await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            &format!(r#"{HOST}|{verb}|{IAM_KEY}|{{"reason":"drill"}}"#),
            "{path}"
        );
    }

    let (status, _, _) = http(
        addr,
        post(
            &format!("{base}/sessions/revoke"),
            HOST,
            Some(ORIGIN),
            Some(IAM_KEY),
            r#"{"id":"fam-1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("{HOST}|sessions|fam-1")
    );

    // MFA forward: raw body reaches the backend and the envelope returns verbatim.
    let (status, value, _) = http(
        addr,
        post(
            &format!("{base}/mfa/enroll"),
            HOST,
            None,
            None,
            r#"{"totp":"123456"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        value,
        serde_json::json!({"data": {"path": "mfa/enroll", "bytes": 17}, "context": {"userId": "u1"}})
    );
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!(r#"{HOST}|mfa|mfa/enroll|17|{{"totp":"123456"}}"#)
    );

    // GET on an MFA passthrough path is the native empty 405.
    let (status, _, _) = http(addr, get(&format!("{base}/mfa/verify"), HOST, None)).await;
    assert_eq!(status, 405);

    let (status, body, _) = http(
        addr,
        get(
            &format!("{base}/emergency/active"),
            FAIL_HOST,
            Some(&format!("https://{FAIL_HOST}")),
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "IAM_CHANGED");
}

#[tokio::test]
async fn account_iam_rejects_non_account_unknown_origin_bad_json_and_missing_id() {
    let seen = seen_new();
    let router = account_iam_router(vec![
        iam_target(HOST, true, seen.clone(), false),
        iam_target(HOLDING_HOST, false, seen.clone(), false),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let base = "/api/v1/account/iam";
    let holding_origin = format!("https://{HOLDING_HOST}");

    // Holding-audience GET default and sessions revoke fail closed 404.
    let (status, _, _) = http(addr, get(base, HOLDING_HOST, Some(&holding_origin))).await;
    assert_eq!(status, 404);
    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/sessions/revoke"),
            HOLDING_HOST,
            Some(&holding_origin),
            Some(IAM_KEY),
            r#"{"id":"fam-1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["message"], "Not found.");

    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/bogus"),
            HOST,
            Some(ORIGIN),
            Some(IAM_KEY),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["message"], "Account action not found.");

    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/emergency/activate"),
            HOST,
            Some("https://other.example.test"),
            Some(IAM_KEY),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(
        body["error"]["message"],
        "Use the ERPX application to submit this request."
    );

    // The retained handler parses JSON before dispatch; failure is the generic 500.
    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/emergency/activate"),
            HOST,
            Some(ORIGIN),
            Some(IAM_KEY),
            "not-json",
        ),
    )
    .await;
    assert_eq!(status, 500);
    assert_eq!(body["error"]["code"], "INTERNAL_ERROR");

    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/sessions/revoke"),
            HOST,
            Some(ORIGIN),
            Some(IAM_KEY),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["message"], "Required");

    let (status, _, _) = http(
        addr,
        get(
            &format!("{base}/emergency/active"),
            "unknown.example.test",
            None,
        ),
    )
    .await;
    assert_eq!(status, 404);

    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn work_context_dispatches_query_and_sets_company_cookie() {
    let seen = seen_new();
    let router = account_work_context_router(vec![
        work_context_target(HOST, seen.clone(), true),
        work_context_target("plain.example.test", seen.clone(), false),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let base = "/api/v1/account/work-context";

    let (status, value, headers) = http(
        addr,
        get(
            &format!("{base}?from=/holdings/acme&companyId=c1"),
            HOST,
            None,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(value, serde_json::json!({"data": {"ok": true}}));
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("erpx_company_h1=c1"), "{headers}");
    assert!(headers.contains("HttpOnly"), "{headers}");
    assert!(headers.contains("Secure"), "{headers}");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![format!("{HOST}|/holdings/acme|Some(\"c1\")")]
    );

    // No cookie outcome: no Set-Cookie header.
    let (status, _, headers) = http(
        addr,
        get(
            &format!("{base}?from=/holdings/acme"),
            "plain.example.test",
            None,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert!(!headers.contains("erpx_company_"), "{headers}");
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("plain.example.test|/holdings/acme|None")
    );
}

#[tokio::test]
async fn work_context_rejects_missing_from_and_oversized_company() {
    let seen = seen_new();
    let router =
        account_work_context_router(vec![work_context_target(HOST, seen.clone(), true)]).unwrap();
    let addr = serve_router(router).await;
    let base = "/api/v1/account/work-context";

    let (status, body, _) = http(addr, get(base, HOST, None)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["message"], "Required");

    let (status, body, _) = http(
        addr,
        get(
            &format!("{base}?from=/x&companyId={}", "c".repeat(129)),
            HOST,
            None,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["message"],
        "String must contain at most 128 character(s)"
    );

    let (status, _, _) = http(
        addr,
        get(&format!("{base}?from=/x"), "unknown.example.test", None),
    )
    .await;
    assert_eq!(status, 404);

    assert!(seen.lock().unwrap().is_empty());
}

const FRONT_KEY: &str = "front-save-key";

#[tokio::test]
async fn front_quick_access_dispatches_read_and_save_per_app() {
    let seen = seen_new();
    let router = front_quick_access_router(vec![
        front_target(HOST, FrontQuickAccessApp::Pms, seen.clone(), false),
        front_target(
            "pos.example.test",
            FrontQuickAccessApp::Pos,
            seen.clone(),
            false,
        ),
        front_target(FAIL_HOST, FrontQuickAccessApp::Pms, seen.clone(), true),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let path = "/api/v1/front-access/quick-access";

    let (status, value, headers) = http(addr, get(path, HOST, None)).await;
    assert_eq!(status, 200);
    assert_eq!(value, serde_json::json!({"data": {"ok": true}}));
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("{HOST}|read|pms")
    );

    let (status, _, _) = http(
        addr,
        post(
            path,
            "pos.example.test",
            Some("https://pos.example.test"),
            Some(FRONT_KEY),
            r#"{"pinnedIds":["a","a"],"expectedVersion":1}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    // Front schema has no uniqueness refine: duplicate pins pass through.
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("pos.example.test|save|pos|{FRONT_KEY}|Some([\"a\", \"a\"])|1")
    );

    let (status, body, _) = http(
        addr,
        get(path, FAIL_HOST, Some(&format!("https://{FAIL_HOST}"))),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "FRONT_CHANGED");
}

#[tokio::test]
async fn front_quick_access_requires_exact_origin_key_and_registered_host() {
    let seen = seen_new();
    let router = front_quick_access_router(vec![front_target(
        HOST,
        FrontQuickAccessApp::Pos,
        seen.clone(),
        false,
    )])
    .unwrap();
    let addr = serve_router(router).await;
    let path = "/api/v1/front-access/quick-access";

    // Missing Origin fails here (exact-origin rule, unlike supplied-only guards).
    for origin in [None, Some("https://other.example.test")] {
        let (status, body, _) =
            http(addr, post(path, HOST, origin, Some(FRONT_KEY), QA_BODY)).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(body["error"]["message"], "Use the application origin.");
    }

    // Any non-empty key is accepted at this route; a missing one is not.
    let (status, body, _) = http(addr, post(path, HOST, Some(ORIGIN), None, QA_BODY)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    assert_eq!(body["error"]["message"], "An Idempotency-Key is required.");

    let (status, body, _) = http(addr, get(path, "unknown.example.test", None)).await;
    assert_eq!(status, 404);
    assert_eq!(
        body["error"]["message"],
        "This Front picker is unavailable."
    );

    assert!(seen.lock().unwrap().is_empty());
}
