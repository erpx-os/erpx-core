//! Actual owner-local HTTP router tests for the Platform IAM console
//! namespace (overview, my-access, audit, inspector, matrix export,
//! grant, mapping, migration, emergency, evidence).
//!
//! These prove Host-only target resolution, exact Origin, strict
//! command headers/bodies/queries and Platform error mapping. They
//! do not prove the Account session or Platform actor resolution
//! owned by composition.
use erpx_identity_access_server::public::iam_console_http::{
    IamConsoleHttpBackend, IamConsoleHttpCommand, IamConsoleHttpFuture, IamConsoleHttpResponse,
    IamPlatformConsoleHttpRequest, IamPlatformConsoleHttpTarget, iam_platform_console_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

fn label(command: &IamConsoleHttpCommand) -> String {
    match command {
        IamConsoleHttpCommand::Overview => "overview".into(),
        IamConsoleHttpCommand::MyAccess => "my-access".into(),
        IamConsoleHttpCommand::Audit { search, cursor } => {
            format!("audit|{search}|{cursor:?}")
        }
        IamConsoleHttpCommand::Inspector { input } => {
            let mut keys: Vec<&String> = input.as_object().unwrap().keys().collect();
            keys.sort();
            format!(
                "inspector|{}",
                keys.iter()
                    .map(|k| k.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        IamConsoleHttpCommand::MatrixExport { assignment_ids } => {
            format!("matrix|{}", assignment_ids.join(","))
        }
        IamConsoleHttpCommand::Grant {
            idempotency_key, ..
        } => format!("grant|{idempotency_key}"),
        IamConsoleHttpCommand::Mapping {
            idempotency_key, ..
        } => {
            format!("mapping|{idempotency_key}")
        }
        IamConsoleHttpCommand::Migration {
            idempotency_key, ..
        } => {
            format!("migration|{idempotency_key}")
        }
        IamConsoleHttpCommand::Emergency {
            idempotency_key, ..
        } => {
            format!("emergency|{idempotency_key}")
        }
        IamConsoleHttpCommand::ReviewEvidence {
            review_id,
            idempotency_key,
            ..
        } => format!("review-evidence|{review_id}|{idempotency_key}"),
        IamConsoleHttpCommand::MigrationEvidence {
            migration_id,
            idempotency_key,
            ..
        } => format!("migration-evidence|{migration_id}|{idempotency_key}"),
    }
}

impl IamConsoleHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        _: erpx_identity_access_server::public::iam_console_http::IamConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }

    fn execute_platform<'a>(
        &'a self,
        request: IamPlatformConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async move {
            let cookie = request.headers.get("cookie").and_then(|v| v.to_str().ok());
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{cookie:?}",
                request.host,
                label(&request.command)
            ));
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IAM_CONSOLE_CHANGED",
                    "Synthetic changed Platform console state.",
                ));
            }
            if matches!(request.command, IamConsoleHttpCommand::MatrixExport { .. }) {
                return Ok(IamConsoleHttpResponse::csv("\"User\"\r\n\"u1\"".into()));
            }
            Ok(IamConsoleHttpResponse {
                data: serde_json::json!({"ok": true}),
                context: serde_json::json!({"userId": "platform-actor"}),
                csv: None,
            })
        })
    }
}

struct Noop;

impl IamConsoleHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: erpx_identity_access_server::public::iam_console_http::IamConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

const HOST: &str = "erpx-internal.example.test";
const ORIGIN: &str = "https://erpx-internal.example.test";

fn target(host: &str, seen: Arc<Mutex<Vec<String>>>, fail: bool) -> IamPlatformConsoleHttpTarget {
    IamPlatformConsoleHttpTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(Probe { seen, fail }),
    }
}

#[test]
fn platform_console_configuration_requires_distinct_exact_hosts_and_origins() {
    let backend = Arc::new(Noop);
    let target = |host: &str, origin: &str| IamPlatformConsoleHttpTarget {
        host: host.into(),
        origin: origin.into(),
        backend: backend.clone(),
    };
    assert!(iam_platform_console_http_router(vec![target(HOST, ORIGIN)]).is_ok());
    assert!(iam_platform_console_http_router(vec![]).is_ok());
    let duplicate =
        iam_platform_console_http_router(vec![target(HOST, ORIGIN), target(HOST, ORIGIN)])
            .unwrap_err();
    assert_eq!(
        duplicate.code,
        "IAM_PLATFORM_CONSOLE_HTTP_CONFIGURATION_INVALID"
    );
    assert_eq!(
        duplicate.message,
        "Use exact distinct registered Platform Host targets."
    );
    let mismatch =
        iam_platform_console_http_router(vec![target(HOST, "https://other.example.test")])
            .unwrap_err();
    assert_eq!(
        mismatch.code,
        "IAM_PLATFORM_CONSOLE_HTTP_CONFIGURATION_INVALID"
    );
    let http =
        iam_platform_console_http_router(vec![target(HOST, "http://erpx-internal.example.test")])
            .unwrap_err();
    assert_eq!(http.code, "IAM_PLATFORM_CONSOLE_HTTP_CONFIGURATION_INVALID");
    let empty_host = iam_platform_console_http_router(vec![target("", ORIGIN)]).unwrap_err();
    assert_eq!(
        empty_host.code,
        "IAM_PLATFORM_CONSOLE_HTTP_CONFIGURATION_INVALID"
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

#[tokio::test]
async fn platform_console_router_forwards_all_commands_with_exact_origin() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = iam_platform_console_http_router(vec![
        target(HOST, seen.clone(), false),
        target("fail.example.test", seen.clone(), true),
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let base = "/api/v1/platform/iam";
    let ok = serde_json::json!({"data": {"ok": true}, "context": {"userId": "platform-actor"}});

    for path in [
        format!("{base}/overview"),
        format!("{base}/my-access"),
        format!("{base}/audit?search=assignment.revoke&cursor=c1"),
        format!("{base}/inspector?userId=&permission=finance.read"),
    ] {
        let (status, value, headers) = http(addr, get(&path, HOST, Some(ORIGIN))).await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(value, ok, "{path}");
        assert!(
            headers.contains("cache-control: private, no-store"),
            "{path}"
        );
        assert!(headers.contains("referrer-policy: no-referrer"), "{path}");
        assert!(
            headers.contains("x-content-type-options: nosniff"),
            "{path}"
        );
    }

    let (status, _, headers) = http(
        addr,
        get(
            &format!("{base}/matrix/export?assignment=a1&assignment=a2"),
            HOST,
            Some(ORIGIN),
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert!(headers.contains("text/csv; charset=utf-8"));

    for (path, key) in [
        (format!("{base}/assignments"), "platform-grant-key-1"),
        (format!("{base}/mappings"), "platform-mapping-key-1"),
        (format!("{base}/migrations"), "platform-migration-key-1"),
        (format!("{base}/emergency"), "platform-emergency-key-1"),
        (
            format!("{base}/reviews/rev-1/evidence"),
            "platform-evidence-key-1",
        ),
        (
            format!("{base}/migrations/mig-1/evidence"),
            "platform-evidence-key-2",
        ),
    ] {
        let (status, value, _) = http(addr, post(&path, HOST, Some(ORIGIN), Some(key), "{}")).await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(value, ok, "{path}");
    }

    {
        let seen = seen.lock().unwrap();
        assert_eq!(
            *seen,
            vec![
                format!("{HOST}|overview|Some(\"erpx=session\")"),
                format!("{HOST}|my-access|Some(\"erpx=session\")"),
                format!("{HOST}|audit|assignment.revoke|Some(\"c1\")|Some(\"erpx=session\")"),
                format!("{HOST}|inspector|permission|Some(\"erpx=session\")"),
                format!("{HOST}|matrix|a1,a2|Some(\"erpx=session\")"),
                format!("{HOST}|grant|platform-grant-key-1|Some(\"erpx=session\")"),
                format!("{HOST}|mapping|platform-mapping-key-1|Some(\"erpx=session\")"),
                format!("{HOST}|migration|platform-migration-key-1|Some(\"erpx=session\")"),
                format!("{HOST}|emergency|platform-emergency-key-1|Some(\"erpx=session\")"),
                format!(
                    "{HOST}|review-evidence|rev-1|platform-evidence-key-1|Some(\"erpx=session\")"
                ),
                format!(
                    "{HOST}|migration-evidence|mig-1|platform-evidence-key-2|Some(\"erpx=session\")"
                ),
            ]
        );
    }

    let (status, body, _) = http(
        addr,
        get(
            &format!("{base}/overview"),
            "fail.example.test",
            Some("https://fail.example.test"),
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "IAM_CONSOLE_CHANGED");
}

#[tokio::test]
async fn platform_console_router_rejects_unknown_hosts_origins_keys_bodies_and_queries() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = iam_platform_console_http_router(vec![target(HOST, seen.clone(), false)]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let base = "/api/v1/platform/iam";

    let (status, _, _) = http(
        addr,
        get(
            &format!("{base}/overview"),
            "unknown.example.test",
            Some("https://unknown.example.test"),
        ),
    )
    .await;
    assert_eq!(status, 404);

    for raw in [
        get(&format!("{base}/overview"), HOST, None),
        get(
            &format!("{base}/overview"),
            HOST,
            Some("https://other.example.test"),
        ),
        post(
            &format!("{base}/assignments"),
            HOST,
            None,
            Some("platform-grant-key-1"),
            "{}",
        ),
    ] {
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    for (path, expected_code) in [
        (
            format!("{base}/overview?foo=bar"),
            "IAM_CONSOLE_INPUT_INVALID",
        ),
        (
            format!("{base}/audit?search=a&search=b"),
            "IAM_CONSOLE_INPUT_INVALID",
        ),
        (format!("{base}/matrix/export"), "EXPORT_SELECTION_REQUIRED"),
    ] {
        let (status, body, _) = http(addr, get(&path, HOST, Some(ORIGIN))).await;
        assert_eq!(status, 422, "{path}");
        assert_eq!(body["error"]["code"], expected_code, "{path}");
    }

    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/assignments"),
            HOST,
            Some(ORIGIN),
            None,
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, _, _) = http(
        addr,
        post(
            &format!("{base}/assignments"),
            HOST,
            Some(ORIGIN),
            Some("short"),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 422);

    let (status, body, _) = http(
        addr,
        format!(
            "POST {base}/assignments HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nContent-Type: text/plain\r\nIdempotency-Key: platform-grant-key-2\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "IAM_CONSOLE_INPUT_INVALID");

    let (status, body, _) = http(
        addr,
        post(
            &format!("{base}/assignments"),
            HOST,
            Some(ORIGIN),
            Some("platform-grant-key-3"),
            "[1,2]",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "IAM_CONSOLE_INPUT_INVALID");

    assert!(seen.lock().unwrap().is_empty());
}
