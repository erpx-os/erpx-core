//! Actual owner-local HTTP router tests for the Platform IAM
//! assignment-revoke and user-administration twins
//! (`POST assignments/{id}/revoke`, `POST users/{id}/suspend|restore|sessions`).
//!
//! These prove Host-only target resolution, exact Origin, strict
//! command headers/bodies and Platform error mapping through the
//! public owner surface. They do not prove the Account session or
//! Platform actor resolution owned by composition.
use erpx_identity_access_server::public::assignment_http::{
    IamAssignmentHttpBackend, IamAssignmentHttpCommand, IamAssignmentHttpFuture,
    IamAssignmentHttpRequest, IamAssignmentHttpResponse, IamPlatformAssignmentHttpRequest,
    IamPlatformAssignmentHttpTarget, iam_platform_assignment_http_router,
};
use erpx_identity_access_server::public::user_access_http::{
    IamPlatformUserAccessHttpRequest, IamPlatformUserAccessHttpTarget, IamUserAccessHttpBackend,
    IamUserAccessHttpCommand, IamUserAccessHttpFuture, IamUserAccessHttpRequest,
    IamUserAccessHttpResponse, iam_platform_user_access_http_router,
};
use erpx_platform_runtime_server::public::http_support::{Router, serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct AssignmentProbe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl IamAssignmentHttpBackend for AssignmentProbe {
    fn execute<'a>(
        &'a self,
        _: IamAssignmentHttpRequest<'a>,
    ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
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
        request: IamPlatformAssignmentHttpRequest<'a>,
    ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
        Box::pin(async move {
            let cookie = request.headers.get("cookie").and_then(|v| v.to_str().ok());
            let label = match &request.command {
                IamAssignmentHttpCommand::Revoke {
                    assignment_id,
                    input,
                    idempotency_key,
                } => format!(
                    "revoke|{assignment_id}|{}|{}|{idempotency_key}",
                    input.expected_version, input.reason
                ),
                IamAssignmentHttpCommand::Workspace => "workspace".into(),
            };
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{label}|{cookie:?}", request.host));
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IAM_ASSIGNMENT_CHANGED",
                    "Synthetic changed Platform assignment state.",
                ));
            }
            Ok(IamAssignmentHttpResponse {
                data: serde_json::json!({"revoked": true}),
                context: serde_json::json!({"userId": "platform-actor"}),
            })
        })
    }
}

struct UserProbe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl IamUserAccessHttpBackend for UserProbe {
    fn execute<'a>(
        &'a self,
        _: IamUserAccessHttpRequest<'a>,
    ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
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
        request: IamPlatformUserAccessHttpRequest<'a>,
    ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
        Box::pin(async move {
            let cookie = request.headers.get("cookie").and_then(|v| v.to_str().ok());
            let label = match &request.command {
                IamUserAccessHttpCommand::Suspend {
                    user_id,
                    input,
                    idempotency_key,
                } => format!(
                    "suspend|{user_id}|{}|{idempotency_key}",
                    input.expected_version
                ),
                IamUserAccessHttpCommand::Restore {
                    user_id,
                    input,
                    idempotency_key,
                } => format!(
                    "restore|{user_id}|{}|{idempotency_key}",
                    input.expected_version
                ),
                IamUserAccessHttpCommand::Sessions {
                    user_id,
                    idempotency_key,
                } => format!("sessions|{user_id}|{idempotency_key}"),
            };
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{label}|{cookie:?}", request.host));
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IAM_USER_ACCESS_CHANGED",
                    "Synthetic changed Platform user state.",
                ));
            }
            Ok(IamUserAccessHttpResponse {
                data: serde_json::json!({"suspended": true}),
                context: serde_json::json!({"userId": "platform-actor"}),
            })
        })
    }
}

struct AssignmentNoop;

impl IamAssignmentHttpBackend for AssignmentNoop {
    fn execute<'a>(
        &'a self,
        _: IamAssignmentHttpRequest<'a>,
    ) -> IamAssignmentHttpFuture<'a, IamAssignmentHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

struct UserNoop;

impl IamUserAccessHttpBackend for UserNoop {
    fn execute<'a>(
        &'a self,
        _: IamUserAccessHttpRequest<'a>,
    ) -> IamUserAccessHttpFuture<'a, IamUserAccessHttpResponse> {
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

fn assignment_target(
    host: &str,
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
) -> IamPlatformAssignmentHttpTarget {
    IamPlatformAssignmentHttpTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(AssignmentProbe { seen, fail }),
    }
}

fn user_target(
    host: &str,
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
) -> IamPlatformUserAccessHttpTarget {
    IamPlatformUserAccessHttpTarget {
        host: host.into(),
        origin: format!("https://{host}"),
        backend: Arc::new(UserProbe { seen, fail }),
    }
}

#[test]
fn platform_assignment_user_configuration_requires_exact_distinct_hosts() {
    let assignment = |host: &str, origin: &str| IamPlatformAssignmentHttpTarget {
        host: host.into(),
        origin: origin.into(),
        backend: Arc::new(AssignmentNoop),
    };
    assert!(iam_platform_assignment_http_router(vec![]).is_ok());
    assert!(iam_platform_assignment_http_router(vec![assignment(HOST, ORIGIN)]).is_ok());
    for targets in [
        vec![assignment(HOST, ORIGIN), assignment(HOST, ORIGIN)],
        vec![assignment(HOST, "https://other.example.test")],
        vec![assignment(HOST, "http://erpx-internal.example.test")],
        vec![assignment("", ORIGIN)],
    ] {
        let error = iam_platform_assignment_http_router(targets).unwrap_err();
        assert_eq!(
            error.code,
            "IAM_PLATFORM_ASSIGNMENT_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            error.message,
            "Use exact distinct registered Platform Host targets."
        );
    }

    let user = |host: &str, origin: &str| IamPlatformUserAccessHttpTarget {
        host: host.into(),
        origin: origin.into(),
        backend: Arc::new(UserNoop),
    };
    assert!(iam_platform_user_access_http_router(vec![]).is_ok());
    assert!(iam_platform_user_access_http_router(vec![user(HOST, ORIGIN)]).is_ok());
    for targets in [
        vec![user(HOST, ORIGIN), user(HOST, ORIGIN)],
        vec![user(HOST, "https://other.example.test")],
        vec![user(HOST, "http://erpx-internal.example.test")],
        vec![user("", ORIGIN)],
    ] {
        let error = iam_platform_user_access_http_router(targets).unwrap_err();
        assert_eq!(
            error.code,
            "IAM_PLATFORM_USER_ACCESS_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            error.message,
            "Use exact distinct registered Platform Host targets."
        );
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

async fn serve_router(router: Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let _server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    addr
}

#[tokio::test]
async fn platform_assignment_router_forwards_revoke_with_exact_origin() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = iam_platform_assignment_http_router(vec![
        assignment_target(HOST, seen.clone(), false),
        assignment_target("fail.example.test", seen.clone(), true),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let revoke = "/api/v1/platform/iam/assignments/assignment-1/revoke";
    let body = r#"{"expectedVersion":2,"reason":"Withdraw"}"#;
    let ok =
        serde_json::json!({"data": {"revoked": true}, "context": {"userId": "platform-actor"}});

    let (status, value, headers) = http(
        addr,
        post(
            revoke,
            HOST,
            Some(ORIGIN),
            Some("platform-revoke-key-1"),
            body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(value, ok);
    assert!(
        headers.contains("cache-control: private, no-store"),
        "{headers}"
    );
    assert!(
        headers.contains("referrer-policy: no-referrer"),
        "{headers}"
    );
    assert!(
        headers.contains("x-content-type-options: nosniff"),
        "{headers}"
    );
    assert_eq!(
        *seen.lock().unwrap(),
        vec![format!(
            "{HOST}|revoke|assignment-1|2|Withdraw|platform-revoke-key-1|Some(\"erpx=session\")"
        )]
    );

    let (status, body, _) = http(
        addr,
        post(
            revoke,
            "fail.example.test",
            Some("https://fail.example.test"),
            Some("platform-revoke-key-2"),
            body,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "IAM_ASSIGNMENT_CHANGED");
}

#[tokio::test]
async fn platform_assignment_router_rejects_without_backend_call() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let addr = serve_router(
        iam_platform_assignment_http_router(vec![assignment_target(HOST, seen.clone(), false)])
            .unwrap(),
    )
    .await;
    let revoke = "/api/v1/platform/iam/assignments/assignment-1/revoke";
    let body = r#"{"expectedVersion":2,"reason":"Withdraw"}"#;

    let (status, _, _) = http(
        addr,
        post(
            revoke,
            "unknown.example.test",
            Some("https://unknown.example.test"),
            Some("platform-revoke-key-1"),
            body,
        ),
    )
    .await;
    assert_eq!(status, 404);

    for raw in [
        post(revoke, HOST, None, Some("platform-revoke-key-1"), body),
        post(
            revoke,
            HOST,
            Some("https://other.example.test"),
            Some("platform-revoke-key-1"),
            body,
        ),
    ] {
        let (status, value, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    for (path, expected_code) in [
        (
            "/api/v1/platform/iam/assignments/assignment-1/revoke?unexpected=1",
            "IAM_ASSIGNMENT_REQUEST_INVALID",
        ),
        (
            "/api/v1/platform/iam/assignments/bad%20id/revoke",
            "NOT_FOUND",
        ),
    ] {
        let (status, value, _) = http(
            addr,
            post(
                path,
                HOST,
                Some(ORIGIN),
                Some("platform-revoke-key-1"),
                body,
            ),
        )
        .await;
        assert_eq!(
            status,
            if expected_code == "NOT_FOUND" {
                404
            } else {
                422
            },
            "{path}"
        );
        assert_eq!(value["error"]["code"], expected_code, "{path}");
    }

    let (status, value, _) = http(addr, post(revoke, HOST, Some(ORIGIN), None, body)).await;
    assert_eq!(status, 422);
    assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, value, _) = http(
        addr,
        post(
            revoke,
            HOST,
            Some(ORIGIN),
            Some("platform-revoke-key-1"),
            r#"{"expectedVersion":2,"reason":"Withdraw","extra":true}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(value["error"]["code"], "IAM_ASSIGNMENT_REQUEST_INVALID");

    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn platform_user_router_forwards_commands_with_exact_origin() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let router = iam_platform_user_access_http_router(vec![
        user_target(HOST, seen.clone(), false),
        user_target("fail.example.test", seen.clone(), true),
    ])
    .unwrap();
    let addr = serve_router(router).await;
    let body = r#"{"expectedVersion":3,"reason":"Administrator action"}"#;
    let ok =
        serde_json::json!({"data": {"suspended": true}, "context": {"userId": "platform-actor"}});

    for (path, key, payload) in [
        (
            "/api/v1/platform/iam/users/target/suspend",
            "platform-suspend-key-1",
            body,
        ),
        (
            "/api/v1/platform/iam/users/target/restore",
            "platform-restore-key-1",
            body,
        ),
        (
            "/api/v1/platform/iam/users/target/sessions",
            "platform-sessions-key-1",
            "{}",
        ),
        (
            "/api/v1/platform/iam/users/target/sessions",
            "platform-sessions-key-2",
            "",
        ),
    ] {
        let (status, value, headers) =
            http(addr, post(path, HOST, Some(ORIGIN), Some(key), payload)).await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(value, ok, "{path}");
        assert!(
            headers.contains("cache-control: private, no-store"),
            "{path}"
        );
    }
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            format!("{HOST}|suspend|target|3|platform-suspend-key-1|Some(\"erpx=session\")"),
            format!("{HOST}|restore|target|3|platform-restore-key-1|Some(\"erpx=session\")"),
            format!("{HOST}|sessions|target|platform-sessions-key-1|Some(\"erpx=session\")"),
            format!("{HOST}|sessions|target|platform-sessions-key-2|Some(\"erpx=session\")"),
        ]
    );

    let (status, body, _) = http(
        addr,
        post(
            "/api/v1/platform/iam/users/target/suspend",
            "fail.example.test",
            Some("https://fail.example.test"),
            Some("platform-suspend-key-2"),
            body,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "IAM_USER_ACCESS_CHANGED");
}

#[tokio::test]
async fn platform_user_router_rejects_without_backend_call() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let addr = serve_router(
        iam_platform_user_access_http_router(vec![user_target(HOST, seen.clone(), false)]).unwrap(),
    )
    .await;
    let suspend = "/api/v1/platform/iam/users/target/suspend";
    let body = r#"{"expectedVersion":3,"reason":"Administrator action"}"#;

    let (status, _, _) = http(
        addr,
        post(
            suspend,
            "unknown.example.test",
            Some("https://unknown.example.test"),
            Some("platform-suspend-key-1"),
            body,
        ),
    )
    .await;
    assert_eq!(status, 404);

    // Platform requires the exact Origin on every route: absent is
    // forbidden here, unlike the retained holding sameOrigin rule.
    for raw in [
        post(suspend, HOST, None, Some("platform-suspend-key-1"), body),
        post(
            suspend,
            HOST,
            Some("https://other.example.test"),
            Some("platform-suspend-key-1"),
            body,
        ),
        post(
            "/api/v1/platform/iam/users/target/sessions",
            HOST,
            None,
            Some("platform-sessions-key-1"),
            "{}",
        ),
    ] {
        let (status, value, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    let (status, value, _) = http(addr, post(suspend, HOST, Some(ORIGIN), None, body)).await;
    assert_eq!(status, 422);
    assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

    let (status, value, _) = http(
        addr,
        post(
            suspend,
            HOST,
            Some(ORIGIN),
            Some("platform-suspend-key-1"),
            r#"{"expectedVersion":3,"reason":"Administrator action","extra":1}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(value["error"]["code"], "IAM_USER_ACCESS_REQUEST_INVALID");

    let (status, value, _) = http(
        addr,
        post(
            "/api/v1/platform/iam/users/target/sessions",
            HOST,
            Some(ORIGIN),
            Some("platform-sessions-key-1"),
            "[1,2]",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(value["error"]["code"], "IAM_USER_ACCESS_REQUEST_INVALID");

    assert!(seen.lock().unwrap().is_empty());

    // A holding-only backend keeps the fail-closed Platform default.
    let addr = serve_router(
        iam_platform_user_access_http_router(vec![IamPlatformUserAccessHttpTarget {
            host: HOST.into(),
            origin: ORIGIN.into(),
            backend: Arc::new(UserNoop),
        }])
        .unwrap(),
    )
    .await;
    let (status, value, _) = http(
        addr,
        post(
            suspend,
            HOST,
            Some(ORIGIN),
            Some("platform-suspend-key-9"),
            body,
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(value["error"]["code"], "NOT_FOUND");
}
