//! Actual router tests for the public native Customer Portal signup.
//!
//! Proves the retained TS enroll-route outcome mapping on the wire: the
//! better-auth `{token: null, user}` success shape, 429 past the attempt
//! cap, both 503 `VERIFICATION_EMAIL_DELIVERY_FAILED` branches, passthrough
//! rejections, and the host/body guards. The reserve/credential/delivery
//! orchestration is proved in the owner unit suites.
use erpx_customer_authority_server::public::portal_signup::{
    PortalSignupFailure, PortalSignupHttpBackend, PortalSignupHttpFuture, PortalSignupHttpRequest,
    PortalSignupHttpTarget, PortalSignupOutcome, SignupUser, portal_signup_http_router,
};
use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{Arc, Mutex};

struct FakeBackend {
    outcome: Arc<Mutex<Result<PortalSignupOutcome, PortalSignupFailure>>>,
}

impl PortalSignupHttpBackend for FakeBackend {
    fn execute<'a>(
        &'a self,
        _request: PortalSignupHttpRequest<'a>,
    ) -> PortalSignupHttpFuture<'a, PortalSignupOutcome> {
        let outcome = self.outcome.lock().unwrap().clone();
        Box::pin(async move { outcome })
    }
}

async fn serve_with(
    outcome: Result<PortalSignupOutcome, PortalSignupFailure>,
) -> std::net::SocketAddr {
    let router = portal_signup_http_router(vec![PortalSignupHttpTarget {
        host: "account.example.test".into(),
        backend: Arc::new(FakeBackend {
            outcome: Arc::new(Mutex::new(outcome)),
        }),
    }])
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

fn post(host: &str, body: &str) -> String {
    format!(
        "POST /api/customer-portal/enroll/signup HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

const VALID: &str =
    r#"{"token":"signed.token","name":"Invited Customer","password":"fictional-password-2026!"}"#;

#[tokio::test]
async fn created_returns_better_auth_shape_with_private_headers() {
    let user = SignupUser::created(
        "usr_portal_1".into(),
        "Invited Customer".into(),
        "invited@example.test".into(),
        1_800_000_000_000,
    );
    let addr = serve_with(Ok(PortalSignupOutcome::Created { user })).await;
    let (status, body, headers) = http(addr, post("account.example.test", VALID)).await;
    assert_eq!(status, 200);
    assert!(headers.contains("cache-control: private, no-store"));
    assert!(headers.contains("referrer-policy: no-referrer"));
    assert_eq!(body["token"], serde_json::Value::Null);
    assert_eq!(body["user"]["id"], "usr_portal_1");
    assert_eq!(body["user"]["name"], "Invited Customer");
    assert_eq!(body["user"]["email"], "invited@example.test");
    assert_eq!(body["user"]["emailVerified"], false);
    assert_eq!(body["user"]["image"], serde_json::Value::Null);
    assert_eq!(body["user"]["createdAt"], "2027-01-15T08:00:00.000Z");
    assert_eq!(body["user"]["updatedAt"], "2027-01-15T08:00:00.000Z");
}

#[tokio::test]
async fn rate_limited_and_both_verification_branches_map_exactly() {
    let addr = serve_with(Ok(PortalSignupOutcome::RateLimited)).await;
    let (status, body, _) = http(addr, post("account.example.test", VALID)).await;
    assert_eq!(status, 429);
    assert_eq!(body["error"]["code"], "INVITATION_RATE_LIMIT");
    assert_eq!(
        body["error"]["message"],
        "Too many attempts. Check the invited email or ask the sender to issue a new link."
    );

    let addr = serve_with(Ok(PortalSignupOutcome::VerificationDeliveryFailed {
        created: true,
    }))
    .await;
    let (status, body, _) = http(addr, post("account.example.test", VALID)).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "VERIFICATION_EMAIL_DELIVERY_FAILED");
    assert_eq!(
        body["error"]["message"],
        "Your account was created, but its verification email could not be sent. Use Resend verification email for the invited address."
    );

    let addr = serve_with(Ok(PortalSignupOutcome::VerificationDeliveryFailed {
        created: false,
    }))
    .await;
    let (status, body, _) = http(addr, post("account.example.test", VALID)).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "VERIFICATION_EMAIL_DELIVERY_FAILED");
    assert_eq!(
        body["error"]["message"],
        "Your account could not be confirmed by email. Request a fresh verification email for the invited address and try again."
    );
}

#[tokio::test]
async fn rejected_and_business_failures_map_status() {
    let addr = serve_with(Err(PortalSignupFailure::Rejected {
        status: 400,
        code: "PASSWORD_TOO_LONG".into(),
        message: "Password too long".into(),
    }))
    .await;
    let (status, body, _) = http(addr, post("account.example.test", VALID)).await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "PASSWORD_TOO_LONG");
    assert_eq!(body["error"]["message"], "Password too long");

    let addr = serve_with(Err(PortalSignupFailure::Business(Box::new(
        BusinessError::new(
            FailureKind::Unavailable,
            "EMAIL_NOT_CONFIGURED",
            "Invitation account verification is not configured.",
        ),
    ))))
    .await;
    let (status, body, _) = http(addr, post("account.example.test", VALID)).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "EMAIL_NOT_CONFIGURED");
}

#[tokio::test]
async fn host_and_body_guards_run_before_backend() {
    let addr = serve_with(Ok(PortalSignupOutcome::RateLimited)).await;

    let (status, body, _) = http(addr, post("outside.example.test", VALID)).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    for bad in [
        r#"{"token":"t","name":"N","password":"short"}"#,
        r#"{"token":"t","name":"  ","password":"fictional-password-2026!"}"#,
        r#"{"token":"","name":"N","password":"fictional-password-2026!"}"#,
    ] {
        let (status, body, _) = http(addr, post("account.example.test", bad)).await;
        assert_eq!(status, 422, "{bad}");
        assert_eq!(
            body["error"]["code"],
            "CUSTOMER_PORTAL_ENROLLMENT_REQUEST_INVALID"
        );
    }

    let long_token = format!(
        r#"{{"token":"{}","name":"N","password":"fictional-password-2026!"}}"#,
        "x".repeat(2049)
    );
    let (status, body, _) = http(addr, post("account.example.test", &long_token)).await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["code"],
        "CUSTOMER_PORTAL_ENROLLMENT_REQUEST_INVALID"
    );
}
