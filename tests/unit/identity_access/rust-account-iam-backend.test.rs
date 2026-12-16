//! Owner proof for `PgAccountIamBackend`, the concrete
//! `AccountIamBackend` behind `account_iam_router`
//! (`GET|POST /api/v1/account/iam/{...path}`). The router dispatch
//! itself is proven by `rust-account-entry-http.test.rs`; this file
//! proves the backend command mapping against stub owner services:
//! emergency delegation, the MFA envelope passthrough with the
//! native MFA guards, the retired-TS seed shape, and the
//! family-scoped sessions/revoke semantics.
use erpx_identity_access_server::public::account_entry_http::{
    account_iam_router, AccountEntryFuture, AccountIamTarget, IamSessionPort, PgAccountIamBackend,
};
use erpx_identity_access_server::public::account_security::{
    AccountMfaRepository, AccountSecurity, AccountSecurityRepository, MfaEnrollment, MfaVerified,
    RevokeSecurity, RevokedSecurity, SecurityFamily, SecuritySeed,
};
use erpx_identity_access_server::public::native_lane_45::SessionRow;
use erpx_identity_access_server::public::recovery::{
    ActiveRow, EmergencyAccess, RecoveryCommands, RecoveryInput, RecoveryRegistry, RecoveryTarget,
};
use erpx_identity_access_server::public::{
    AccountFuture, AccountPolicy, DeviceProof, HoldingOrigin, RequestAudience,
    SystemAuthenticationSecrets,
};
use erpx_platform_runtime_server::public::http_support::{serve, HeaderMap, Router};
use erpx_platform_shared_server::public::{Clock, TimestampMillis};
use std::sync::{Arc, Mutex};

const HOST: &str = "account.example.test";
const ORIGIN: &str = "https://account.example.test";
const HANDLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
type Seen = Arc<Mutex<Vec<String>>>;

fn policy() -> AccountPolicy {
    AccountPolicy {
        account_origin: ORIGIN.into(),
        account_host: HOST.into(),
        environment: "development".into(),
        require_email_verification: false,
        holdings: vec![HoldingOrigin {
            origin: "https://acme.example.test".into(),
            audience: "holding:development:h001:acme.example.test".into(),
            host: "acme.example.test".into(),
        }],
        products: vec![],
    }
}

struct StubMfa {
    seen: Seen,
}

impl AccountMfaRepository for StubMfa {
    fn enroll<'a>(
        &'a self,
        _proof: DeviceProof,
        audience: RequestAudience,
    ) -> AccountFuture<'a, MfaEnrollment> {
        self.seen
            .lock()
            .unwrap()
            .push(format!("enroll:{audience:?}"));
        Box::pin(async move {
            Ok(MfaEnrollment {
                secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into(),
                uri: "otpauth://totp/ERPX:user-1?secret=GEZDGNBVGY3TQOJQ".into(),
            })
        })
    }

    fn verify<'a>(
        &'a self,
        _proof: DeviceProof,
        audience: RequestAudience,
        code: String,
    ) -> AccountFuture<'a, MfaVerified> {
        self.seen
            .lock()
            .unwrap()
            .push(format!("verify:{audience:?}:{code}"));
        Box::pin(async move {
            Ok(MfaVerified {
                verified_until: 1_800_000_300_000,
            })
        })
    }
}

struct StubRepo {
    seen: Seen,
    revoked: Arc<Mutex<Vec<(RevokeSecurity, String)>>>,
}

impl AccountSecurityRepository for StubRepo {
    fn read<'a>(&'a self, _proof: DeviceProof) -> AccountFuture<'a, SecuritySeed> {
        self.seen.lock().unwrap().push("read".into());
        Box::pin(async move {
            Ok(SecuritySeed {
                account_key: "a".repeat(64),
                revision: "b".repeat(64),
                mfa_enabled: true,
                mfa_fresh_until: Some(1_800_000_300_000),
                families: vec![SecurityFamily {
                    handle: HANDLE.into(),
                    current: true,
                    created_at: 1_800_000_000_000,
                    expires_at: 1_800_043_200_000,
                    user_agent: Some("UA".into()),
                    audiences: vec![],
                }],
                legacy_sessions: 0,
            })
        })
    }

    fn revoke<'a>(
        &'a self,
        _proof: DeviceProof,
        input: RevokeSecurity,
        key: String,
    ) -> AccountFuture<'a, RevokedSecurity> {
        self.seen.lock().unwrap().push(format!(
            "revoke:{}:{}:{}",
            input.scope,
            input.family.as_deref().unwrap_or("-"),
            input.reason
        ));
        self.revoked.lock().unwrap().push((input, key));
        Box::pin(async move {
            Ok(RevokedSecurity {
                revoked: true,
                count: 2,
                reauthenticate: false,
            })
        })
    }
}

struct StubCommands {
    seen: Seen,
}

impl RecoveryCommands for StubCommands {
    fn activate<'a>(
        &'a self,
        _proof: DeviceProof,
        _target: &'a RecoveryTarget,
        _input: &'a RecoveryInput,
        key: &'a str,
        _now: i64,
    ) -> AccountFuture<'a, serde_json::Value> {
        self.seen.lock().unwrap().push(format!("activate:{key}"));
        Box::pin(async move {
            Ok(serde_json::json!({
                "expiresAt": 1_800_003_600_000_i64,
                "message": "Emergency access activated for up to one hour."
            }))
        })
    }

    fn revoke<'a>(
        &'a self,
        _proof: DeviceProof,
        _target: &'a RecoveryTarget,
        _input: &'a RecoveryInput,
        key: &'a str,
        _now: i64,
    ) -> AccountFuture<'a, serde_json::Value> {
        self.seen.lock().unwrap().push(format!("revoke:{key}"));
        Box::pin(async move {
            Ok(serde_json::json!({
                "revoked": true,
                "message": "Temporary emergency access was revoked for this session."
            }))
        })
    }

    fn active<'a>(
        &'a self,
        _proof: DeviceProof,
        _company_id: &'a str,
        _now: i64,
    ) -> AccountFuture<'a, Vec<ActiveRow>> {
        self.seen.lock().unwrap().push("active".into());
        Box::pin(async move {
            Ok(vec![ActiveRow {
                company_id: "platform".into(),
                reason: "Reviewed outage response drill".into(),
                expires_at: 1_800_003_600_000,
            }])
        })
    }
}

struct StubRegistry {
    commands: Arc<StubCommands>,
}

impl RecoveryRegistry for StubRegistry {
    fn platform(&self) -> RecoveryTarget {
        RecoveryTarget {
            company_id: "platform".into(),
            holding_slug: None,
            display_name: "Platform".into(),
            commands: self.commands.clone(),
        }
    }

    fn holding(&self, _slug: &str) -> Option<RecoveryTarget> {
        None
    }

    fn holdings(&self) -> Vec<RecoveryTarget> {
        Vec::new()
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(1_800_000_000_000)
    }
}

struct StubSessions {
    seen: Seen,
}

impl IamSessionPort for StubSessions {
    fn facts<'a>(&'a self, _headers: &'a HeaderMap) -> AccountEntryFuture<'a, (String, String)> {
        self.seen.lock().unwrap().push("facts".into());
        Box::pin(async move { Ok(("user-1".into(), "session-1".into())) })
    }

    fn list<'a>(&'a self, user_id: &'a str) -> AccountEntryFuture<'a, Vec<SessionRow>> {
        self.seen.lock().unwrap().push(format!("list:{user_id}"));
        Box::pin(async move {
            Ok(vec![SessionRow {
                id: "session-1".into(),
                created_at: "2026-01-01T00:00:00.000Z".into(),
                expires_at: "2026-01-08T00:00:00.000Z".into(),
                user_agent: Some("UA".into()),
            }])
        })
    }
}

fn app() -> (
    Router,
    Seen,
    Seen,
    Arc<Mutex<Vec<(RevokeSecurity, String)>>>,
) {
    let mfa_seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let repo_seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let revoked = Arc::new(Mutex::new(Vec::new()));
    let security = Arc::new(
        AccountSecurity::new(
            policy(),
            Arc::new(StubMfa {
                seen: mfa_seen.clone(),
            }),
            Arc::new(StubRepo {
                seen: repo_seen.clone(),
                revoked: revoked.clone(),
            }),
            Arc::new(SystemAuthenticationSecrets),
        )
        .expect("policy"),
    );
    let commands_seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let emergency = Arc::new(EmergencyAccess::new(
        policy(),
        Arc::new(SystemAuthenticationSecrets),
        Arc::new(StubRegistry {
            commands: Arc::new(StubCommands {
                seen: commands_seen.clone(),
            }),
        }),
        Arc::new(FixedClock),
    ));
    let backend = Arc::new(PgAccountIamBackend::with_sessions(
        security,
        emergency,
        Arc::new(StubSessions {
            seen: repo_seen.clone(),
        }),
    ));
    let router = account_iam_router(vec![AccountIamTarget {
        host: HOST.into(),
        origin: ORIGIN.into(),
        account_audience: true,
        backend,
    }])
    .expect("router");
    (router, mfa_seen, commands_seen, revoked)
}

const COOKIE: &str = "__Secure-erpx-account.session_token=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

async fn serve_router(router: Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    addr
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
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
    )
}

fn get(path: &str, origin: Option<&str>) -> String {
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "GET {path} HTTP/1.1\r\nHost: {HOST}\r\n{origin}Cookie: {COOKIE}\r\nConnection: close\r\n\r\n"
    )
}

fn post(
    path: &str,
    origin: Option<&str>,
    key: Option<&str>,
    content_type: &str,
    body: &str,
) -> String {
    let origin = origin
        .map(|value| format!("Origin: {value}\r\n"))
        .unwrap_or_default();
    let key = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\nHost: {HOST}\r\n{origin}Cookie: {COOKIE}\r\nContent-Type: {content_type}\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn seed_default_and_emergency_active_delegate_to_owner_services() {
    let (router, _mfa, commands, _revoked) = app();
    let addr = serve_router(router).await;

    let (status, body) = http(addr, get("/api/v1/account/iam", Some(ORIGIN))).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["mfaEnabled"], true);
    assert_eq!(body["data"]["currentSessionId"], "session-1");
    assert_eq!(body["data"]["sessions"][0]["id"], "session-1");
    assert_eq!(
        body["data"]["sessions"][0]["createdAt"],
        "2026-01-01T00:00:00.000Z"
    );
    assert_eq!(body["data"]["sessions"][0]["userAgent"], "UA");

    let (status, body) = http(
        addr,
        get("/api/v1/account/iam/emergency/active", Some(ORIGIN)),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["access"][0]["companyId"], "platform");
    assert_eq!(body["data"]["unavailableScopes"], serde_json::json!([]));
    assert_eq!(commands.lock().unwrap().as_slice(), ["active"]);
}

#[tokio::test]
async fn emergency_activate_forwards_input_and_key() {
    let (router, _mfa, commands, _revoked) = app();
    let addr = serve_router(router).await;
    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/emergency/activate",
            Some(ORIGIN),
            Some("activate-key-1"),
            "application/json",
            r#"{"companyId":"platform","reason":"Reviewed outage response drill"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["expiresAt"], 1_800_003_600_000_i64);
    assert_eq!(
        commands.lock().unwrap().as_slice(),
        ["activate:activate-key-1"]
    );
}

#[tokio::test]
async fn mfa_passthrough_returns_native_envelope_and_guards() {
    let (router, mfa, _commands, _revoked) = app();
    let addr = serve_router(router).await;

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/mfa/enroll",
            Some(ORIGIN),
            None,
            "application/json",
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["secret"], "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/mfa/verify",
            Some(ORIGIN),
            None,
            "application/json",
            r#"{"code":"123456"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["verifiedUntil"], 1_800_000_300_000_i64);

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/mfa/verify",
            Some("https://outside.example.test"),
            None,
            "application/json",
            r#"{"code":"123456"}"#,
        ),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(
        body["error"]["message"],
        "Use the ERPX application to submit this request."
    );

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/mfa/enroll",
            Some(ORIGIN),
            None,
            "text/plain",
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 415, "{body}");
    assert_eq!(body["error"]["code"], "JSON_CONTENT_TYPE_REQUIRED");

    assert_eq!(
        mfa.lock().unwrap().as_slice(),
        ["enroll:Account", "verify:Account:123456",]
    );
}

#[tokio::test]
async fn sessions_revoke_scopes_to_current_family_handle() {
    let (router, _mfa, _commands, revoked) = app();
    let addr = serve_router(router).await;
    let revoke_body = format!(r#"{{"id":"{HANDLE}"}}"#);

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/sessions/revoke",
            Some(ORIGIN),
            Some("revoke-key-1"),
            "application/json",
            &revoke_body,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, serde_json::json!({"data": {"revoked": true}}));
    let seen = revoked.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0.scope, "family");
    assert_eq!(seen[0].0.family.as_deref(), Some(HANDLE));
    assert_eq!(seen[0].0.reason, "Revoke session from account IAM");
    assert_eq!(seen[0].1, "revoke-key-1");
    drop(seen);

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/sessions/revoke",
            Some(ORIGIN),
            Some("revoke-key-2"),
            "application/json",
            r#"{"id":"raw-session-id"}"#,
        ),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["error"]["code"], "ACCOUNT_SESSION_FAMILY_REQUIRED");

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/sessions/revoke",
            None,
            Some("revoke-key-3"),
            "application/json",
            &revoke_body,
        ),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(
        body["error"]["message"],
        "Use ERPX Account to manage your sign-ins."
    );

    let (status, body) = http(
        addr,
        post(
            "/api/v1/account/iam/sessions/revoke",
            Some(ORIGIN),
            None,
            "application/json",
            &revoke_body,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    assert_eq!(revoked.lock().unwrap().len(), 1);
}
