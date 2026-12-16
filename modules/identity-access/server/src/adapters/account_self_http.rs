//! Native successors of the two Better Auth endpoints the TypeScript
//! catch-all still delegated to `createAuth(...).handler`:
//! `GET /api/auth/list-sessions` and `POST /api/auth/update-user`.
//! Inbound HTTP only: policy/ports are assembled by the composition
//! crate, which mounts [`account_self_router`] beside the account
//! router and retires the TypeScript legacy branch.

use super::account_http::{
    ACCOUNT_COOKIE, PRODUCT_COOKIE, authority, cookie, failure, invalid, json, one_header,
    presented, private,
};
use crate::{
    application::account_auth::AccountAuthentication,
    domain::account_auth::{ListedSession, RequestAudience, UserProfileUpdate},
    public::account_contracts::AccountOperationResponse,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

pub fn account_self_router(service: Arc<AccountAuthentication>) -> Router {
    Router::new()
        .route("/api/auth/list-sessions", get(list_sessions))
        .route("/api/auth/update-user", post(update_user))
        .with_state(service)
}

/// BA `list-sessions` wire row. BA returns every session field including
/// `token`; native rows store the labelled session digest in that
/// column, so the proof is omitted instead of echoed (see domain).
#[derive(Serialize)]
#[cfg_attr(feature = "contracts", derive(utoipa::ToSchema))]
struct ListedSessionDto {
    id: String,
    #[serde(rename = "userId")]
    user_id: String,
    #[serde(rename = "expiresAt")]
    expires_at: String,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "updatedAt")]
    updated_at: String,
    #[serde(rename = "ipAddress")]
    ip_address: Option<String>,
    #[serde(rename = "userAgent")]
    user_agent: Option<String>,
}

fn session_date(millis: i64) -> Result<String, BusinessError> {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
        .ok()
        .and_then(|value| {
            value
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .ok_or_else(|| invalid("INVALID_SESSION_TIME"))
}

impl TryFrom<ListedSession> for ListedSessionDto {
    type Error = BusinessError;

    fn try_from(session: ListedSession) -> Result<Self, Self::Error> {
        Ok(Self {
            id: session.id,
            user_id: session.user_id,
            expires_at: session_date(session.expires_at)?,
            created_at: session_date(session.created_at)?,
            updated_at: session_date(session.updated_at)?,
            ip_address: session.ip_address,
            user_agent: session.user_agent,
        })
    }
}

fn audience_origin(
    service: &AccountAuthentication,
    audience: &RequestAudience,
) -> Result<String, BusinessError> {
    match audience {
        RequestAudience::Account => Ok(service.policy.account_origin.clone()),
        RequestAudience::Holding { audience: target } => service
            .policy
            .holdings
            .iter()
            .find(|holding| &holding.audience == target)
            .map(|holding| holding.origin.clone())
            .or_else(|| {
                service
                    .policy
                    .products
                    .iter()
                    .find(|product| &product.audience == target)
                    .map(|product| product.origin.clone())
            })
            .ok_or_else(|| invalid("INVALID_REQUEST_AUTHORITY")),
    }
}

/// BA `updateUser` body interpretation on the raw JSON value: the
/// endpoint schema is a free record, `email` is refused when truthy,
/// and only `name`/`image` count (ERPX configures no additional user
/// fields). Types BA would hand to the database are refused here as
/// invalid input instead of surfacing as a 500.
fn parse_update(value: &Value) -> Result<UserProfileUpdate, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("BODY_MUST_BE_AN_OBJECT"))?;
    let truthy = |candidate: &Value| match candidate {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_none_or(|float| float != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    };
    if object.get("email").is_some_and(truthy) {
        return Err(BusinessError::invalid(
            "EMAIL_CAN_NOT_BE_UPDATED",
            "Email can not be updated",
        ));
    }
    let name = match object.get("name") {
        None => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return Err(invalid("INVALID_REQUEST_BODY")),
    };
    let image = match object.get("image") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => return Err(invalid("INVALID_REQUEST_BODY")),
    };
    let update = UserProfileUpdate { name, image };
    update.validate()?;
    Ok(update)
}

#[cfg_attr(feature="contracts",utoipa::path(get,path="/api/auth/list-sessions",responses((status=200,body=Vec<ListedSessionDto>),(status=401,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=403,body=crate::public::account_contracts::AccountAuthErrorResponse))))]
async fn list_sessions(
    State(service): State<Arc<AccountAuthentication>>,
    request: Request,
) -> Response {
    let headers = request.into_parts().0.headers;
    let result = async {
        let audience = authority(&service, &headers)?;
        let proof = presented(&headers, &audience)?;
        let listed = service.list_sessions(&proof, audience).await?;
        let dtos = listed
            .into_iter()
            .map(ListedSessionDto::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        Ok::<_, BusinessError>(private(Json(dtos).into_response(), None))
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/update-user",request_body=serde_json::Value,responses((status=200,body=AccountOperationResponse),(status=400,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=401,body=crate::public::account_contracts::AccountAuthErrorResponse),(status=403,body=crate::public::account_contracts::AccountAuthErrorResponse))))]
async fn update_user(
    State(service): State<Arc<AccountAuthentication>>,
    request: Request,
) -> Response {
    let result = async {
        let audience = authority(&service, request.headers())?;
        let origin = one_header(request.headers(), "origin")?
            .ok_or_else(|| invalid("MISSING_REQUEST_ORIGIN"))?;
        if origin != audience_origin(&service, &audience)? {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "INVALID_ORIGIN",
                "Update your profile from the current Account or Holding origin.",
            ));
        }
        let proof = presented(request.headers(), &audience)?;
        let value: Value = json(request).await?;
        let update = parse_update(&value)?;
        let updated = service
            .update_user(&proof, audience.clone(), update)
            .await?;
        let mut response = Json(AccountOperationResponse { status: true }).into_response();
        // BA `setSessionCookie` after `updateUser`: refresh the active
        // session cookie with the same secret (12h persistence, matching
        // the BA session `expiresIn` on this deployment).
        cookie(
            &mut response,
            if audience == RequestAudience::Account {
                ACCOUNT_COOKIE
            } else {
                PRODUCT_COOKIE
            },
            updated.session_secret.expose(),
            true,
        );
        Ok::<_, BusinessError>(private(response, None))
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg(feature = "contracts")]
pub fn account_self_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(OpenApi)]
    #[openapi(
        paths(list_sessions, update_user),
        components(schemas(
            ListedSessionDto,
            AccountOperationResponse,
            crate::public::account_contracts::AccountAuthError,
            crate::public::account_contracts::AccountAuthErrorResponse
        ))
    )]
    struct SelfApi;
    SelfApi::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::account_ports::{
            AccountFuture, AccountRepository, AuthenticationSecrets, CompleteSignIn,
            CompletedSignIn, DeviceProof, DeviceSelection, PasswordHashing, ReserveSignIn,
            SelectedDevice, SignInReservation,
        },
        domain::account_auth::{
            AccountPolicy, AccountSession, AccountUser, DeviceAccounts, HoldingOrigin,
            OpaqueSecret, Password, PasswordHash, SecretDigest, SecretPurpose, denied,
            session_is_fresh, session_not_fresh, unauthorized,
        },
    };
    use axum::body::{Body, to_bytes};
    use erpx_platform_shared_server::public::{BusinessError, Clock, TimestampMillis};
    use sha2::{Digest, Sha256};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    use tower::ServiceExt;

    const HOST: &str = "account.example.test";
    const ORIGIN: &str = "https://account.example.test";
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
        fn verify(&self, _: Password, _: Option<PasswordHash>) -> AccountFuture<'_, bool> {
            Box::pin(async { Ok(false) })
        }
    }

    struct SelfFake {
        user: Mutex<AccountUser>,
        authenticated_at: i64,
        listed: Vec<ListedSession>,
        authed: bool,
    }
    impl SelfFake {
        fn resolve(&self, proof: &DeviceProof) -> Result<AccountSession, BusinessError> {
            if !self.authed || proof.active.is_none() {
                return Err(unauthorized());
            }
            Ok(AccountSession {
                id: "session-1".into(),
                user: self.user.lock().unwrap().clone(),
                authenticated_at: self.authenticated_at,
                expires_at: NOW + 43_200_000,
            })
        }
    }
    impl AccountRepository for SelfFake {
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
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<AccountSession>> {
            Box::pin(async move { Ok(self.resolve(&proof).ok()) })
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
            proof: DeviceProof,
            _: RequestAudience,
            now: i64,
        ) -> AccountFuture<'_, Vec<ListedSession>> {
            Box::pin(async move {
                let session = self.resolve(&proof)?;
                if !session_is_fresh(session.authenticated_at, now) {
                    return Err(session_not_fresh());
                }
                Ok(self.listed.clone())
            })
        }
        fn update_user(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            update: UserProfileUpdate,
            _: i64,
        ) -> AccountFuture<'_, AccountUser> {
            Box::pin(async move {
                self.resolve(&proof)?;
                let mut user = self.user.lock().unwrap();
                if let Some(name) = &update.name {
                    user.name = name.clone();
                }
                if let Some(image) = &update.image {
                    user.image = image.clone();
                }
                Ok(user.clone())
            })
        }
    }

    fn fake(authenticated_at: i64) -> Arc<SelfFake> {
        Arc::new(SelfFake {
            user: Mutex::new(AccountUser {
                id: "user-1".into(),
                name: "Synthetic User".into(),
                email: "synthetic@example.test".into(),
                email_verified: true,
                image: Some("https://example.test/avatar.png".into()),
            }),
            authenticated_at,
            listed: vec![
                ListedSession::new(
                    "session-1".into(),
                    "user-1".into(),
                    NOW + 43_200_000,
                    NOW - 3_600_000,
                    NOW - 3_600_000,
                    Some("203.0.113.7".into()),
                    Some("ERPX/1.0".into()),
                )
                .unwrap(),
            ],
            authed: true,
        })
    }

    fn router(fake: Arc<SelfFake>) -> Router {
        let policy = AccountPolicy {
            account_origin: ORIGIN.into(),
            account_host: HOST.into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        };
        let service = AccountAuthentication::new(
            policy,
            fake,
            Arc::new(StubPasswords),
            Arc::new(FixedSecrets {
                counter: AtomicUsize::new(0),
            }),
            Arc::new(FixedClock),
        )
        .unwrap();
        account_self_router(Arc::new(service))
    }

    fn request(
        method: &str,
        path: &str,
        host: &str,
        cookie: Option<String>,
        origin: Option<&str>,
        body: &str,
    ) -> Request {
        let mut builder = Request::builder()
            .method(method)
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

    async fn call(req: Request) -> (axum::http::StatusCode, axum::http::HeaderMap, String) {
        let response = router(fake(NOW - 1_000)).oneshot(req).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn list_sessions_requires_a_valid_session() {
        let (status, _, body) = call(request(
            "GET",
            "/api/auth/list-sessions",
            HOST,
            None,
            None,
            "",
        ))
        .await;
        assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);
        assert!(body.contains("UNAUTHORIZED"), "{body}");
    }

    #[tokio::test]
    async fn list_sessions_returns_bare_array_without_token() {
        let (status, headers, body) = call(request(
            "GET",
            "/api/auth/list-sessions",
            HOST,
            Some(account_cookie()),
            None,
            "",
        ))
        .await;
        assert_eq!(status, axum::http::StatusCode::OK);
        assert_eq!(headers["cache-control"], "no-store");
        let value: Value = serde_json::from_str(&body).unwrap();
        let rows = value.as_array().expect("bare BA array");
        assert_eq!(rows.len(), 1);
        let row = rows[0].as_object().unwrap();
        assert_eq!(row["userId"], "user-1");
        assert!(row["expiresAt"].as_str().unwrap().ends_with('Z'));
        assert_eq!(row["ipAddress"], "203.0.113.7");
        assert!(
            !row.contains_key("token"),
            "stored proof must not echo: {row:?}"
        );
        // `serde_json::Value` maps are unordered without the
        // `preserve_order` feature, so assert key order on the raw body.
        let mut last = 0;
        for key in [
            "\"id\"",
            "\"userId\"",
            "\"expiresAt\"",
            "\"createdAt\"",
            "\"updatedAt\"",
            "\"ipAddress\"",
            "\"userAgent\"",
        ] {
            let at = body
                .find(key)
                .unwrap_or_else(|| panic!("missing {key} in {body}"));
            assert!(at > last, "{key} out of order in {body}");
            last = at;
        }
    }

    #[tokio::test]
    async fn list_sessions_rejects_stale_session() {
        let stale = router(fake(NOW - 86_400_000));
        let response = stale
            .oneshot(request(
                "GET",
                "/api/auth/list-sessions",
                HOST,
                Some(account_cookie()),
                None,
                "",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        assert!(
            String::from_utf8(bytes.to_vec())
                .unwrap()
                .contains("SESSION_NOT_FRESH")
        );
    }

    #[tokio::test]
    async fn update_user_gates_on_exact_audience_origin() {
        let missing = call(request(
            "POST",
            "/api/auth/update-user",
            HOST,
            Some(account_cookie()),
            None,
            r#"{"name":"Renamed"}"#,
        ))
        .await;
        assert_eq!(missing.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(
            missing.2.contains("MISSING_REQUEST_ORIGIN"),
            "{}",
            missing.2
        );
        let wrong = call(request(
            "POST",
            "/api/auth/update-user",
            HOST,
            Some(account_cookie()),
            Some("https://acme.example.test"),
            r#"{"name":"Renamed"}"#,
        ))
        .await;
        assert_eq!(wrong.0, axum::http::StatusCode::FORBIDDEN);
        assert!(wrong.2.contains("INVALID_ORIGIN"), "{}", wrong.2);
    }

    #[tokio::test]
    async fn update_user_rejects_email_empty_and_typed_bodies() {
        for (body, code) in [
            (
                r#"{"email":"new@example.test"}"#,
                "EMAIL_CAN_NOT_BE_UPDATED",
            ),
            (r#"{}"#, "No fields to update"),
            (r#"{"unknown":1}"#, "No fields to update"),
            (r#"{"name":123}"#, "INVALID_REQUEST_BODY"),
            (r#"{"image":7}"#, "INVALID_REQUEST_BODY"),
            ("[]", "BODY_MUST_BE_AN_OBJECT"),
        ] {
            let (status, _, text) = call(request(
                "POST",
                "/api/auth/update-user",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                body,
            ))
            .await;
            assert_eq!(status, axum::http::StatusCode::BAD_REQUEST, "{body}");
            assert!(text.contains(code), "{body} -> {text}");
        }
        // Falsy email values fall through to the no-fields refusal.
        let (status, _, text) = call(request(
            "POST",
            "/api/auth/update-user",
            HOST,
            Some(account_cookie()),
            Some(ORIGIN),
            r#"{"email":""}"#,
        ))
        .await;
        assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
        assert!(text.contains("No fields to update"), "{text}");
    }

    #[tokio::test]
    async fn update_user_applies_name_and_refreshes_session_cookie() {
        let account = fake(NOW - 1_000);
        let app = router(account.clone());
        let response = app
            .oneshot(request(
                "POST",
                "/api/auth/update-user",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                r#"{"name":"Renamed User"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let set_cookie = response.headers()["set-cookie"].to_str().unwrap();
        assert!(
            set_cookie.starts_with(&format!("{ACCOUNT_COOKIE}={TOKEN}")),
            "{set_cookie}"
        );
        assert!(set_cookie.contains("Max-Age=43200"), "{set_cookie}");
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            r#"{"status":true}"#
        );
        assert_eq!(account.user.lock().unwrap().name, "Renamed User");
        assert_eq!(
            account.user.lock().unwrap().image.as_deref(),
            Some("https://example.test/avatar.png")
        );
    }

    #[tokio::test]
    async fn update_user_clears_image_and_supports_holding_audience() {
        let account = fake(NOW - 1_000);
        let app = router(account.clone());
        let cleared = app
            .clone()
            .oneshot(request(
                "POST",
                "/api/auth/update-user",
                HOST,
                Some(account_cookie()),
                Some(ORIGIN),
                r#"{"image":null}"#,
            ))
            .await
            .unwrap();
        assert_eq!(cleared.status(), axum::http::StatusCode::OK);
        assert_eq!(account.user.lock().unwrap().image, None);

        let holding = app
            .oneshot(request(
                "POST",
                "/api/auth/update-user",
                "acme.example.test",
                Some(format!("{PRODUCT_COOKIE}={TOKEN}")),
                Some("https://acme.example.test"),
                r#"{"image":"https://example.test/new.png"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(holding.status(), axum::http::StatusCode::OK);
        let set_cookie = holding.headers()["set-cookie"].to_str().unwrap();
        assert!(
            set_cookie.starts_with(&format!("{PRODUCT_COOKIE}={TOKEN}")),
            "{set_cookie}"
        );
        assert_eq!(
            account.user.lock().unwrap().image.as_deref(),
            Some("https://example.test/new.png")
        );
    }

    #[tokio::test]
    async fn update_user_without_session_is_unauthorized() {
        let (status, _, body) = call(request(
            "POST",
            "/api/auth/update-user",
            HOST,
            None,
            Some(ORIGIN),
            r#"{"name":"Renamed"}"#,
        ))
        .await;
        assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);
        assert!(body.contains("UNAUTHORIZED"), "{body}");
    }
}
