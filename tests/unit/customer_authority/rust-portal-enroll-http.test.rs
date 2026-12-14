//! Actual router tests for the public native Customer Portal enroll ingress.
//!
//! Proves the exact dispatch `{action}` -> signup/accept backends, guard
//! order (Host, Origin, Content-Type, size, JSON, shape, cookie) with zero
//! backend calls on failure, the `{data}` accept envelope with relative or
//! absolute `portalUrl`, and the bare better-auth signup shape. Replaces
//! the retired TS transport suite (idx170).
use erpx_customer_authority_server::public::portal_enroll::portal_enroll_router;
use erpx_customer_authority_server::public::portal_enrollment::{
    PortalEnrollmentHttpBackend, PortalEnrollmentHttpCommand, PortalEnrollmentHttpFuture,
    PortalEnrollmentHttpRequest,
};
use erpx_customer_authority_server::public::portal_signup::{
    PortalSignupHttpBackend, PortalSignupHttpFuture, PortalSignupHttpRequest, PortalSignupOutcome,
    SignupUser,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

const HOST: &str = "account.example.test";
const ORIGIN: &str = "https://account.example.test";

#[derive(Default)]
struct EnrollProbe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: Arc<Mutex<Option<BusinessError>>>,
}

impl PortalEnrollmentHttpBackend for EnrollProbe {
    fn execute<'a>(
        &'a self,
        request: PortalEnrollmentHttpRequest<'a>,
    ) -> PortalEnrollmentHttpFuture<'a, serde_json::Value> {
        let fail = self.fail.clone();
        let seen = self.seen.clone();
        Box::pin(async move {
            match request.command {
                PortalEnrollmentHttpCommand::Accept { token, session } => {
                    seen.lock().unwrap().push(format!("accept|{token}|{session}"));
                }
                other => seen.lock().unwrap().push(format!("other|{other:?}")),
            }
            if let Some(error) = fail.lock().unwrap().clone() {
                return Err(error);
            }
            Ok(
                serde_json::json!({"bindingId": "binding-1", "holdingSlug": "acme", "accepted": true}),
            )
        })
    }
}

struct SignupProbe {
    calls: Arc<Mutex<usize>>,
}

impl PortalSignupHttpBackend for SignupProbe {
    fn execute<'a>(
        &'a self,
        _request: PortalSignupHttpRequest<'a>,
    ) -> PortalSignupHttpFuture<'a, PortalSignupOutcome> {
        let calls = self.calls.clone();
        Box::pin(async move {
            *calls.lock().unwrap() += 1;
            Ok(PortalSignupOutcome::Created {
                user: SignupUser::created(
                    "usr_portal_1".into(),
                    "Invited Customer".into(),
                    "invited@example.test".into(),
                    1_800_000_000_000,
                ),
            })
        })
    }
}

async fn serve_enroll(
    enroll: Arc<EnrollProbe>,
    signup_calls: Arc<Mutex<usize>>,
    portal_origin: Option<&str>,
) -> std::net::SocketAddr {
    let signup: Arc<dyn PortalSignupHttpBackend> = Arc::new(SignupProbe { calls: signup_calls });
    let router = portal_enroll_router(
        HOST.into(),
        signup,
        enroll,
        portal_origin.map(str::to_owned),
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    addr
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

fn post(host: &str, origin: Option<&str>, content_type: &str, cookie: Option<&str>, body: &str) -> String {
    let origin = origin.map(|v| format!("Origin: {v}\r\n")).unwrap_or_default();
    let cookie = cookie
        .map(|v| format!("Cookie: {v}\r\n"))
        .unwrap_or_default();
    format!(
        "POST /api/customer-portal/enroll HTTP/1.1\r\nHost: {host}\r\n{origin}Content-Type: {content_type}\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn good(host: &str, cookie: Option<&str>, body: &str) -> String {
    post(host, Some(ORIGIN), "application/json", cookie, body)
}

#[tokio::test]
async fn accept_happy_relative_portal_url_and_headers() {
    let probe = Arc::new(EnrollProbe::default());
    let addr = serve_enroll(probe.clone(), Arc::new(Mutex::new(0)), None).await;
    let (status, body, headers) = http(
        addr,
        good(
            HOST,
            Some("erpx-account.session_token=session-1"),
            r#"{"action":"accept","token":"signed.token"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["portalUrl"], "/customer-portal/acme");
    assert_eq!(body["data"]["holdingSlug"], "acme");
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("referrer-policy: no-referrer"));
    assert!(headers.contains("x-content-type-options: nosniff"));
    assert_eq!(
        probe.seen.lock().unwrap().as_slice(),
        ["accept|signed.token|session-1"]
    );
}

#[tokio::test]
async fn accept_absolute_portal_url_when_origin_configured() {
    let probe = Arc::new(EnrollProbe::default());
    let addr = serve_enroll(
        probe,
        Arc::new(Mutex::new(0)),
        Some("https://portal.example.test"),
    )
    .await;
    let (status, body, _) = http(
        addr,
        good(
            HOST,
            Some("erpx-account.session_token=session-1"),
            r#"{"action":"accept","token":"signed.token"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["data"]["portalUrl"],
        "https://portal.example.test/customer-portal/acme"
    );
}

#[tokio::test]
async fn accept_without_cookie_is_401_with_zero_backend_calls() {
    let probe = Arc::new(EnrollProbe::default());
    let addr = serve_enroll(probe.clone(), Arc::new(Mutex::new(0)), None).await;
    let (status, body, _) = http(
        addr,
        good(HOST, None, r#"{"action":"accept","token":"signed.token"}"#),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], "CUSTOMER_PORTAL_SESSION_REQUIRED");
    assert!(probe.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn accept_backend_error_passes_through() {
    let probe = Arc::new(EnrollProbe::default());
    *probe.fail.lock().unwrap() = Some(BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_PORTAL_INVITATION_INVALID",
        "This invitation is no longer valid.",
    ));
    let addr = serve_enroll(probe, Arc::new(Mutex::new(0)), None).await;
    let (status, body, _) = http(
        addr,
        good(
            HOST,
            Some("erpx-account.session_token=session-1"),
            r#"{"action":"accept","token":"signed.token"}"#,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "CUSTOMER_PORTAL_INVITATION_INVALID");
    assert!(body.get("data").is_none());
}

#[tokio::test]
async fn signup_happy_bare_shape() {
    let calls = Arc::new(Mutex::new(0));
    let addr = serve_enroll(Arc::new(EnrollProbe::default()), calls.clone(), None).await;
    let (status, body, headers) = http(
        addr,
        good(
            HOST,
            None,
            r#"{"action":"signup","token":"signed.token","name":"Invited Customer","password":"fictional-password-2026!"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["token"], serde_json::Value::Null);
    assert_eq!(body["user"]["id"], "usr_portal_1");
    assert!(headers.contains("cache-control: private, no-store"));
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn guards_reject_before_any_backend_call() {
    let probe = Arc::new(EnrollProbe::default());
    let calls = Arc::new(Mutex::new(0));
    let addr = serve_enroll(probe.clone(), calls.clone(), None).await;
    // Wrong Host -> 404.
    let (status, _, _) = http(
        addr,
        good(
            "other.example.test",
            Some("erpx-account.session_token=s"),
            r#"{"action":"accept","token":"t"}"#,
        ),
    )
    .await;
    assert_eq!(status, 404);
    // Foreign Origin -> 403.
    let (status, body, _) = http(
        addr,
        post(
            HOST,
            Some("https://evil.example.test"),
            "application/json",
            Some("erpx-account.session_token=s"),
            r#"{"action":"accept","token":"t"}"#,
        ),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    // Wrong Content-Type -> 422.
    let (status, _, _) = http(
        addr,
        post(HOST, Some(ORIGIN), "text/plain", None, "{}"),
    )
    .await;
    assert_eq!(status, 422);
    // Bad JSON -> 422 INVALID_JSON.
    let (status, body, _) = http(addr, good(HOST, None, "not-json")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");
    // Unknown action -> 422.
    let (status, _, _) = http(addr, good(HOST, None, r#"{"action":"bogus"}"#)).await;
    assert_eq!(status, 422);
    // Signup shape bounds -> 422.
    let (status, _, _) = http(
        addr,
        good(
            HOST,
            None,
            r#"{"action":"signup","token":"t","name":"N","password":"short"}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert!(probe.seen.lock().unwrap().is_empty());
    assert_eq!(*calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn oversize_body_is_413_before_dispatch() {
    let probe = Arc::new(EnrollProbe::default());
    let addr = serve_enroll(probe.clone(), Arc::new(Mutex::new(0)), None).await;
    let body = format!(r#"{{"action":"accept","token":"{}"}}"#, "t".repeat(16_100));
    let (status, json, _) = http(
        addr,
        good(HOST, Some("erpx-account.session_token=s"), &body),
    )
    .await;
    assert_eq!(status, 413);
    assert_eq!(json["error"]["code"], "BODY_TOO_LARGE");
    assert!(probe.seen.lock().unwrap().is_empty());
}
