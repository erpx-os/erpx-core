//! Native successors of the BA session actions behind
//! `sensitiveSessionMiddleware`: `POST /api/auth/revoke-session`,
//! `/revoke-sessions`, `/revoke-other-sessions`, `/verify-password`.
//! Inbound HTTP only; the composition crate mounts
//! [`account_session_ops_router`] beside the account routers.
//! Declared from `account_sessions` until the lead wiring moves it
//! to `mod.rs`, so paths here are crate-absolute.

use crate::adapters::account_http::{
    ACCOUNT_COOKIE, PRODUCT_COOKIE, authority, clear_cookie, failure, invalid, json, one_header,
    presented, private,
};
use crate::{
    application::{account_auth::AccountAuthentication, account_session_ops::SessionOps},
    domain::account_auth::RequestAudience,
    public::account_contracts::AccountOperationResponse,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

pub fn account_session_ops_router(service: Arc<SessionOps>) -> Router {
    Router::new()
        .route("/api/auth/revoke-session", post(revoke_session))
        .route("/api/auth/revoke-sessions", post(revoke_sessions))
        .route(
            "/api/auth/revoke-other-sessions",
            post(revoke_other_sessions),
        )
        .route("/api/auth/verify-password", post(verify_password))
        .with_state(service)
}

/// The exact audience-origin gate `sign-out` enforces: the action
/// must be posted from the current Account or Holding origin.
fn check_origin(
    service: &AccountAuthentication,
    audience: &RequestAudience,
    headers: &axum::http::HeaderMap,
) -> Result<(), BusinessError> {
    let origin = one_header(headers, "origin")?.ok_or_else(|| invalid("MISSING_REQUEST_ORIGIN"))?;
    let expected = match audience {
        RequestAudience::Account => &service.policy.account_origin,
        RequestAudience::Holding { audience: target } => service
            .policy
            .holdings
            .iter()
            .find(|holding| &holding.audience == target)
            .map(|holding| &holding.origin)
            .or_else(|| {
                service
                    .policy
                    .products
                    .iter()
                    .find(|product| &product.audience == target)
                    .map(|product| &product.origin)
            })
            .ok_or_else(|| invalid("INVALID_REQUEST_AUTHORITY"))?,
    };
    if origin != expected {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INVALID_ORIGIN",
            "Run this action from the current Account or Holding origin.",
        ));
    }
    Ok(())
}

/// BA bodies are single-field records (`{token}`, `{password}`); a
/// missing or non-string field is the house `INVALID_REQUEST_BODY`.
fn string_field(value: &Value, name: &str) -> Result<String, BusinessError> {
    value
        .as_object()
        .and_then(|object| object.get(name))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| invalid("INVALID_REQUEST_BODY"))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeSessionBody {
    token: String,
}

fn revoke_token(body: RevokeSessionBody) -> Result<String, BusinessError> {
    (!body.token.trim().is_empty())
        .then_some(body.token)
        .ok_or_else(|| invalid("INVALID_REQUEST_BODY"))
}

fn status() -> Response {
    private(
        Json(AccountOperationResponse { status: true }).into_response(),
        None,
    )
}

#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/revoke-session",request_body=serde_json::Value,responses((status=200,body=AccountOperationResponse),(status=400,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=401,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=403,body=crate::public::account_contracts::AccountAuthErrorResponse))))]
async fn revoke_session(State(service): State<Arc<SessionOps>>, request: Request) -> Response {
    let result = async {
        let audience = authority(service.authentication(), request.headers())?;
        check_origin(service.authentication(), &audience, request.headers())?;
        let proof = presented(request.headers(), &audience)?;
        let body: RevokeSessionBody = json(request).await?;
        let token = revoke_token(body)?;
        service.revoke_session(&proof, audience, &token).await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/revoke-sessions",responses((status=200,body=AccountOperationResponse),(status=401,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=403,body=crate::public::account_contracts::AccountAuthErrorResponse))))]
async fn revoke_sessions(State(service): State<Arc<SessionOps>>, request: Request) -> Response {
    let headers = request.into_parts().0.headers;
    let result = async {
        let audience = authority(service.authentication(), &headers)?;
        check_origin(service.authentication(), &audience, &headers)?;
        let proof = presented(&headers, &audience)?;
        service.revoke_sessions(&proof, audience.clone()).await?;
        let mut response = status();
        // Every session is gone, the presenting one included: clear
        // its cookie like `sign-out` does.
        clear_cookie(
            &mut response,
            if audience == RequestAudience::Account {
                ACCOUNT_COOKIE
            } else {
                PRODUCT_COOKIE
            },
        );
        Ok::<_, BusinessError>(response)
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/revoke-other-sessions",responses((status=200,body=AccountOperationResponse),(status=401,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=403,body=crate::public::account_contracts::AccountAuthErrorResponse))))]
async fn revoke_other_sessions(
    State(service): State<Arc<SessionOps>>,
    request: Request,
) -> Response {
    let headers = request.into_parts().0.headers;
    let result = async {
        let audience = authority(service.authentication(), &headers)?;
        check_origin(service.authentication(), &audience, &headers)?;
        let proof = presented(&headers, &audience)?;
        service.revoke_other_sessions(&proof, audience).await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/verify-password",request_body=serde_json::Value,responses((status=200,body=AccountOperationResponse),(status=400,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=401,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=403,body=crate::public::account_contracts::AccountAuthErrorResponse))))]
async fn verify_password(State(service): State<Arc<SessionOps>>, request: Request) -> Response {
    let result = async {
        let audience = authority(service.authentication(), request.headers())?;
        check_origin(service.authentication(), &audience, request.headers())?;
        let proof = presented(request.headers(), &audience)?;
        let value: Value = json(request).await?;
        let password = string_field(&value, "password")?;
        service.verify_password(&proof, audience, password).await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg(feature = "contracts")]
pub fn account_session_ops_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(OpenApi)]
    #[openapi(
        paths(
            revoke_session,
            revoke_sessions,
            revoke_other_sessions,
            verify_password
        ),
        components(schemas(
            AccountOperationResponse,
            crate::public::account_contracts::AccountAuthError,
            crate::public::account_contracts::AccountAuthErrorResponse
        ))
    )]
    struct SessionOpsApi;
    SessionOpsApi::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::{
            account_auth::AccountAuthentication,
            account_ports::{
                AccountFuture, AccountRepository, AuthenticationSecrets, CompleteSignIn,
                CompletedSignIn, DeviceProof, DeviceSelection, PasswordHashing, ReserveSignIn,
                SelectedDevice, SignInReservation,
            },
            account_session_ops::SessionOpsRepository,
        },
        domain::account_auth::{
            AccountPolicy, AccountSession, AccountUser, DeviceAccounts, HoldingOrigin,
            ListedSession, OpaqueSecret, Password, PasswordHash, SecretDigest, SecretPurpose,
            UserProfileUpdate, denied, unauthorized,
        },
    };
    use axum::body::{Body, to_bytes};
    use erpx_platform_shared_server::public::{Clock, TimestampMillis};
    use sha2::{Digest, Sha256};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    use tower::ServiceExt;

    const HOST: &str = "account.example.test";
    const ORIGIN: &str = "https://account.example.test";
    const HOLDING_HOST: &str = "acme.example.test";
    const HOLDING_ORIGIN: &str = "https://acme.example.test";
    const NOW: i64 = 1_800_000_000_000;
    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(NOW)
        }
    }

    struct FixedSecrets {
        counter: AtomicUsize,
    }
    impl AuthenticationSecrets for FixedSecrets {
        fn issue(&self) -> Result<OpaqueSecret, BusinessError> {
            let next = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
            OpaqueSecret::new(format!("{next:064x}"))
        }
        fn digest(&self, purpose: SecretPurpose, secret: &OpaqueSecret) -> SecretDigest {
            let label = match purpose {
                SecretPurpose::Session => "session",
                SecretPurpose::DeviceBrowser => "device",
                SecretPurpose::Reservation => "reservation",
                SecretPurpose::EmailVerification => "email-verification",
                SecretPurpose::PasswordReset => "password-reset",
                SecretPurpose::Invitation => "invitation",
            };
            let mut hash = Sha256::new();
            hash.update(label.as_bytes());
            hash.update(secret.expose().as_bytes());
            SecretDigest::new(hex::encode(hash.finalize())).unwrap()
        }
        fn identifier(&self) -> Result<String, BusinessError> {
            Ok("00000000-0000-4000-8000-000000000001".into())
        }
    }

    struct StubPasswords;
    impl PasswordHashing for StubPasswords {
        fn hash(&self, _: Password) -> AccountFuture<'_, PasswordHash> {
            Box::pin(async { Err(denied()) })
        }
        fn verify(
            &self,
            password: Password,
            expected: Option<PasswordHash>,
        ) -> AccountFuture<'_, bool> {
            Box::pin(
                async move { Ok(expected.is_some() && password.as_bytes() == b"correct-password") },
            )
        }
    }

    struct StubRepo;
    impl AccountRepository for StubRepo {
        fn reserve_sign_in(&self, _: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
            Box::pin(async { Err(denied()) })
        }
        fn complete_sign_in(&self, _: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
            Box::pin(async { Err(denied()) })
        }
        fn release_sign_in(&self, _: SignInReservation) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn session(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<AccountSession>> {
            Box::pin(async { Ok(None) })
        }
        fn devices(&self, _: DeviceProof, _: i64) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { Ok(DeviceAccounts::empty()) })
        }
        fn initialize_device(
            &self,
            _: DeviceProof,
            _: SecretDigest,
            _: Option<i64>,
            _: i64,
        ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
            Box::pin(async { Err(denied()) })
        }
        fn select_device(&self, _: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
            Box::pin(async { Err(denied()) })
        }
        fn remove_device(&self, _: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { Err(denied()) })
        }
        fn sign_out(&self, _: DeviceProof, _: RequestAudience, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn list_sessions(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Vec<ListedSession>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn update_user(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: UserProfileUpdate,
            _: i64,
        ) -> AccountFuture<'_, AccountUser> {
            Box::pin(async { Err(denied()) })
        }
    }

    #[derive(Default)]
    struct FakeOps {
        calls: Mutex<Vec<String>>,
        target: Mutex<Option<String>>,
        hash: Option<PasswordHash>,
    }
    impl FakeOps {
        fn check(&self, proof: &DeviceProof) -> Result<(), BusinessError> {
            if proof.active.is_none() {
                return Err(unauthorized());
            }
            Ok(())
        }
    }
    impl SessionOpsRepository for FakeOps {
        fn revoke_session(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            target: Option<SecretDigest>,
            _: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("revoke".into());
                *self.target.lock().unwrap() = target.map(|value| value.as_str().to_owned());
                Ok(())
            })
        }
        fn revoke_sessions(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("all".into());
                Ok(())
            })
        }
        fn revoke_other_sessions(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("others".into());
                Ok(())
            })
        }
        fn credential_password(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<PasswordHash>> {
            Box::pin(async move {
                self.check(&proof)?;
                Ok(self.hash.clone())
            })
        }
    }

    fn credential() -> Option<PasswordHash> {
        PasswordHash::new(format!("$argon2id$v=19$m=19456,t=2,p=1${}", "a".repeat(64))).ok()
    }

    fn router(fake: Arc<FakeOps>) -> Router {
        let policy = AccountPolicy {
            account_origin: ORIGIN.into(),
            account_host: HOST.into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: HOLDING_ORIGIN.into(),
                host: HOLDING_HOST.into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        };
        let auth = AccountAuthentication::new(
            policy,
            Arc::new(StubRepo),
            Arc::new(StubPasswords),
            Arc::new(FixedSecrets {
                counter: AtomicUsize::new(0),
            }),
            Arc::new(FixedClock),
        )
        .unwrap();
        account_session_ops_router(Arc::new(SessionOps::new(Arc::new(auth), fake)))
    }

    fn request(
        path: &str,
        host: &str,
        cookie: Option<String>,
        origin: Option<&str>,
        body: &str,
    ) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri(format!("http://{host}{path}"))
            .header("host", host);
        if let Some(cookie) = cookie {
            builder = builder.header("cookie", cookie);
        }
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if !body.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn account_cookie() -> String {
        format!("{ACCOUNT_COOKIE}={TOKEN}")
    }

    async fn call(
        fake: Arc<FakeOps>,
        req: Request,
    ) -> (axum::http::StatusCode, axum::http::HeaderMap, String) {
        let response = router(fake).oneshot(req).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn authed() -> Arc<FakeOps> {
        Arc::new(FakeOps {
            hash: credential(),
            ..Default::default()
        })
    }

    #[tokio::test]
    async fn revoke_session_requires_a_valid_session() {
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/revoke-session",
                HOST,
                None,
                Some(ORIGIN),
                &format!(r#"{{"token":"{TOKEN}"}}"#),
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);
        assert!(body.contains("UNAUTHORIZED"), "{body}");
    }

    #[tokio::test]
    async fn revoke_session_requires_the_audience_origin() {
        let body = format!(r#"{{"token":"{TOKEN}"}}"#);
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/revoke-session",
                HOST,
                Some(account_cookie()),
                None,
                &body,
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
        assert!(body.contains("MISSING_REQUEST_ORIGIN"), "{body}");
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/revoke-session",
                HOST,
                Some(account_cookie()),
                Some("https://evil.example.test"),
                &body,
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
        assert!(body.contains("INVALID_ORIGIN"), "{body}");
    }

    #[tokio::test]
    async fn revoke_session_digests_the_body_token() {
        let fake = authed();
        let (status, _, body) = call(
            fake.clone(),
            request(
                "/api/auth/revoke-session",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                &format!(r#"{{"token":"{TOKEN}"}}"#),
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert!(body.contains("\"status\":true"), "{body}");
        let mut digest = Sha256::new();
        digest.update(b"session");
        digest.update(TOKEN.as_bytes());
        assert_eq!(
            *fake.target.lock().unwrap(),
            Some(hex::encode(digest.finalize()))
        );
    }

    #[tokio::test]
    async fn revoke_session_malformed_token_and_missing_field() {
        let fake = authed();
        let (status, _, _) = call(
            fake.clone(),
            request(
                "/api/auth/revoke-session",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                r#"{"token":"not-a-token"}"#,
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert_eq!(*fake.target.lock().unwrap(), None);
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/revoke-session",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
        assert!(body.contains("INVALID_REQUEST_BODY"), "{body}");
    }

    #[tokio::test]
    async fn revoke_session_rejects_ambiguous_bodies_without_revoking() {
        let fake = authed();
        let bodies = [
            format!(r#"{{"token":"{TOKEN}","userId":"victim"}}"#),
            format!(r#"{{"token":"{TOKEN}","all":true}}"#),
            format!(r#"{{"token":"{}","token":"{}"}}"#, TOKEN, "b".repeat(64)),
            r#"{"token":""}"#.to_owned(),
        ];
        for body in &bodies {
            let (status, _, text) = call(
                fake.clone(),
                request(
                    "/api/auth/revoke-session",
                    HOST,
                    Some(account_cookie()),
                    Some(ORIGIN),
                    body,
                ),
            )
            .await;
            assert_eq!(status, axum::http::StatusCode::BAD_REQUEST, "{body}");
            assert!(text.contains("INVALID_REQUEST_BODY"), "{body}: {text}");
        }
        assert!(fake.calls.lock().unwrap().is_empty());
        assert_eq!(*fake.target.lock().unwrap(), None);
    }

    #[tokio::test]
    async fn revoke_sessions_clears_the_active_cookie() {
        let (status, headers, body) = call(
            authed(),
            request(
                "/api/auth/revoke-sessions",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                "",
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert!(body.contains("\"status\":true"), "{body}");
        let cookies = headers
            .get_all(axum::http::header::SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(cookies.contains(ACCOUNT_COOKIE), "{cookies}");
        assert!(cookies.contains("Max-Age=0"), "{cookies}");
    }

    #[tokio::test]
    async fn revoke_other_sessions_on_a_holding_keeps_the_cookie() {
        let (status, headers, body) = call(
            authed(),
            request(
                "/api/auth/revoke-other-sessions",
                HOLDING_HOST,
                Some(format!("{PRODUCT_COOKIE}={TOKEN}")),
                Some(HOLDING_ORIGIN),
                "",
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert!(body.contains("\"status\":true"), "{body}");
        assert!(headers.get(axum::http::header::SET_COOKIE).is_none());
    }

    #[tokio::test]
    async fn verify_password_accepts_rejects_and_validates() {
        let ok = r#"{"password":"correct-password"}"#;
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/verify-password",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                ok,
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert!(body.contains("\"status\":true"), "{body}");
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/verify-password",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                r#"{"password":"wrong-password"}"#,
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
        assert!(body.contains("INVALID_PASSWORD"), "{body}");
        let (status, _, body) = call(
            authed(),
            request(
                "/api/auth/verify-password",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
        assert!(body.contains("INVALID_REQUEST_BODY"), "{body}");
    }
}
