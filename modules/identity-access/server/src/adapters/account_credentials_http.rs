use crate::{
    adapters::account_http::{central, clear_cookie, cookie, failure, json, presented, private},
    application::{
        account_auth::{AccountAuthentication, PresentedSecrets, SignedIn},
        account_credentials::AccountCredentials,
    },
    domain::{
        account_auth::RequestAudience,
        account_credentials::{CredentialProofKind, account_return_path},
    },
    public::account_contracts::*,
};
use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeSet, sync::Arc};

/// Raw mail-link query bound. The decoded callback is bounded by
/// `account_return_path` at 4096 UTF-16 units (retained TS
/// `safeProductReturnPath` on `value.length`); percent-encoding
/// widens one unit to at most 9 raw chars (3 UTF-8 bytes, 3 chars
/// per encoded byte), so 4096 units cost at most 36,864 raw chars.
/// The slack covers parameter keys, the 64-char proof, a revision,
/// and a same-origin absolute callback's origin prefix. A raw
/// bound near 4096 would reject domain-valid links whose
/// callbacks merely encode widely.
const MAX_LINK_QUERY_BYTES: usize = 4096 * 3 * 3 + 512;

#[derive(Clone)]
struct CredentialHttpState {
    authentication: Arc<AccountAuthentication>,
    credentials: Arc<AccountCredentials>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VerificationLinkInput {
    token: String,
    #[serde(rename = "callbackURL")]
    callback_url: Option<String>,
    revision: Option<String>,
}
pub fn account_credentials_router(
    authentication: Arc<AccountAuthentication>,
    credentials: Arc<AccountCredentials>,
) -> Result<Router, BusinessError> {
    if authentication.policy.account_origin != credentials.policy.account_origin
        || authentication.policy.account_host != credentials.policy.account_host
        || authentication.policy.environment != credentials.policy.environment
    {
        return Err(BusinessError::invalid(
            "ACCOUNT_AUTHORITY_MISMATCH",
            "Assemble Account services with the same exact authority.",
        ));
    }
    Ok(Router::new()
        .route("/api/auth/sign-up/email", post(sign_up))
        .route("/api/auth/request-password-reset", post(request_reset))
        .route(
            "/api/auth/send-verification-email",
            post(request_verification),
        )
        .route("/api/auth/reset-password", post(reset_password))
        .route("/api/auth/reset-password/{token}", get(reset_link))
        .route("/api/auth/change-password", post(change_password))
        .route(
            "/api/auth/verify-email",
            get(verify_link).post(verify_email),
        )
        .with_state(CredentialHttpState {
            authentication,
            credentials,
        }))
}
fn signed(signed: SignedIn, presented: &PresentedSecrets) -> Response {
    let retained = signed
        .result
        .devices
        .accounts
        .iter()
        .map(|account| account.handle.as_str())
        .collect::<BTreeSet<_>>();
    let removed = presented
        .saved
        .iter()
        .filter(|(handle, _)| !retained.contains(handle.as_str()))
        .map(|(handle, _)| format!("__Secure-erpx-account.session_token_multi-{handle}"))
        .collect::<Vec<_>>();
    let mut response = Json(EmailSignInResponse {
        user: signed.result.session.user.into(),
    })
    .into_response();
    for name in removed {
        clear_cookie(&mut response, &name);
    }
    if let Some(browser) = signed.browser_secret {
        cookie(&mut response, "__Host-erpx-device", browser.expose(), true);
    }
    cookie(
        &mut response,
        "__Secure-erpx-account.session_token",
        signed.session_secret.expose(),
        true,
    );
    cookie(
        &mut response,
        &format!(
            "__Secure-erpx-account.session_token_multi-{}",
            signed.handle
        ),
        signed.session_secret.expose(),
        true,
    );
    private(response, None)
}
fn status() -> Response {
    private(
        Json(AccountOperationResponse { status: true }).into_response(),
        None,
    )
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/api/auth/reset-password/{token}",params(("token"=String,Path,description="Opaque one-use reset proof"),("callbackURL"=String,Query,description="Relative Account return path")),responses((status=302,description="Private redirect to the reset form; proof is not consumed"),(status=400,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn reset_link(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    drop(body);
    let result = async {
        central(&state.authentication, &parts.headers, false, false)?;
        if parts
            .uri
            .query()
            .is_some_and(|query| query.chars().count() > MAX_LINK_QUERY_BYTES)
        {
            return Err(BusinessError::invalid(
                "INVALID_RETURN_PATH",
                "Use the current Account reset link.",
            ));
        }
        let Query(input) = Query::<AccountPasswordResetLinkQuery>::try_from_uri(&parts.uri)
            .map_err(|_| {
                BusinessError::invalid("INVALID_RETURN_PATH", "Use the current Account reset link.")
            })?;
        let callback = input.callback_url.as_str();
        let same_origin_path = url::Url::parse(callback)
            .ok()
            .filter(|target| {
                target.origin().ascii_serialization() == state.authentication.policy.account_origin
            })
            .map(|target| {
                let mut path = target.path().to_owned();
                if let Some(query) = target.query() {
                    path.push('?');
                    path.push_str(query);
                }
                path
            });
        let return_path = account_return_path(same_origin_path.as_deref().or(Some(callback)))?;
        let mut target = url::Url::parse(&state.authentication.policy.account_origin)
            .map_err(|_| BusinessError::invalid("INVALID_RETURN_PATH", "Use the Account origin."))?
            .join(&return_path)
            .map_err(|_| {
                BusinessError::invalid("INVALID_RETURN_PATH", "Use the Account origin.")
            })?;
        if target.origin().ascii_serialization() != state.authentication.policy.account_origin {
            return Err(BusinessError::invalid(
                "INVALID_RETURN_PATH",
                "Use the Account origin.",
            ));
        }
        let retained = target
            .query_pairs()
            .filter(|(key, _)| key != "token" && key != "error")
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();
        target.set_query(None);
        target.query_pairs_mut().extend_pairs(retained);
        let token = parts
            .uri
            .path()
            .strip_prefix("/api/auth/reset-password/")
            .unwrap_or_default()
            .to_owned();
        match state
            .credentials
            .inspect_password_reset(token.clone())
            .await
        {
            Ok(()) => {
                target.query_pairs_mut().append_pair("token", &token);
            }
            Err(error) if error.kind == FailureKind::Unavailable => return Err(error),
            Err(_) => {
                target
                    .query_pairs_mut()
                    .append_pair("error", "INVALID_TOKEN");
            }
        }
        let mut response = StatusCode::FOUND.into_response();
        response.headers_mut().insert(
            header::LOCATION,
            HeaderValue::from_str(target.as_str()).map_err(|_| {
                BusinessError::invalid("INVALID_RETURN_PATH", "Use the Account reset link.")
            })?,
        );
        Ok::<_, BusinessError>(private(response, None))
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/sign-up/email",request_body=EmailSignUpInput,responses((status=200,body=AccountOperationResponse),(status=400,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn sign_up(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let input: EmailSignUpInput = json(request).await?;
        state
            .credentials
            .sign_up(
                input.name,
                &input.email,
                input.password,
                input.invitation_token,
                input.callback_url.as_deref(),
            )
            .await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/request-password-reset",request_body=PasswordResetRequestInput,responses((status=200,body=AccountOperationResponse),(status=400,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn request_reset(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let input: PasswordResetRequestInput = json(request).await?;
        state
            .credentials
            .request(
                CredentialProofKind::PasswordReset,
                &input.email,
                input.redirect_to.as_deref(),
            )
            .await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/send-verification-email",request_body=EmailVerificationRequestInput,responses((status=200,body=AccountOperationResponse),(status=400,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn request_verification(
    State(state): State<CredentialHttpState>,
    request: Request,
) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let input: EmailVerificationRequestInput = json(request).await?;
        state
            .credentials
            .request(
                CredentialProofKind::EmailVerification,
                &input.email,
                input.callback_url.as_deref(),
            )
            .await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/reset-password",request_body=PasswordResetInput,responses((status=200,body=AccountOperationResponse),(status=400,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn reset_password(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let input: PasswordResetInput = json(request).await?;
        state
            .credentials
            .reset_password(input.token, input.new_password)
            .await?;
        Ok::<_, BusinessError>(status())
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/change-password",request_body=PasswordChangeInput,responses((status=200,body=AccountOperationResponse),(status=400,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn change_password(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let proof = presented(request.headers(), &RequestAudience::Account)?;
        let input: PasswordChangeInput = json(request).await?;
        state
            .credentials
            .change_password(&proof, input.current_password, input.new_password)
            .await?;
        let mut response = status();
        clear_cookie(&mut response, "__Secure-erpx-account.session_token");
        for (handle, secret) in &proof.saved {
            if proof
                .active
                .as_ref()
                .is_some_and(|active| active.expose() == secret.expose())
            {
                clear_cookie(
                    &mut response,
                    &format!("__Secure-erpx-account.session_token_multi-{handle}"),
                );
            }
        }
        Ok::<_, BusinessError>(response)
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/auth/verify-email",request_body=EmailVerificationInput,responses((status=200,body=EmailSignInResponse),(status=400,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn verify_email(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let proof = presented(request.headers(), &RequestAudience::Account)?;
        let input: EmailVerificationInput = json(request).await?;
        account_return_path(input.callback_url.as_deref())?;
        let verified = state
            .credentials
            .verify_email(
                input.token,
                &proof,
                input.revision.map(AccountRevision::get),
            )
            .await?;
        Ok::<_, BusinessError>(signed(verified, &proof))
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/api/auth/verify-email",params(("token"=String,Query,description="Single-use email proof"),("callbackURL"=Option<String>,Query),("revision"=Option<i64>,Query)),responses((status=303,description="Verified and redirected within Account; session cookies are host-only"),(status=400,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn verify_link(State(state): State<CredentialHttpState>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let headers = parts.headers;
    let uri = parts.uri;

    let result = async {
        central(&state.authentication, &headers, false, true)?;
        let proof = presented(&headers, &RequestAudience::Account)?;
        if uri
            .query()
            .is_some_and(|value| value.chars().count() > MAX_LINK_QUERY_BYTES)
        {
            return Err(BusinessError::invalid(
                "INVALID_VERIFICATION_LINK",
                "Open a valid Account verification link.",
            ));
        }
        let Query(input) = Query::<VerificationLinkInput>::try_from_uri(&uri).map_err(|_| {
            BusinessError::invalid(
                "INVALID_VERIFICATION_LINK",
                "Open a valid Account verification link.",
            )
        })?;
        let revision = input
            .revision
            .as_deref()
            .map(serde_json::from_str::<AccountRevision>)
            .transpose()
            .map_err(|_| {
                BusinessError::invalid(
                    "INVALID_DEVICE_REVISION",
                    "Review the current saved account revision.",
                )
            })?;
        let path = account_return_path(input.callback_url.as_deref())?;
        let location = HeaderValue::from_str(&path).map_err(|_| {
            BusinessError::invalid("INVALID_RETURN_PATH", "Choose a valid Account return path.")
        })?;
        let verified = state
            .credentials
            .verify_email(input.token, &proof, revision.map(AccountRevision::get))
            .await?;
        let mut response = signed(verified, &proof);
        *response.status_mut() = StatusCode::SEE_OTHER;
        response.headers_mut().insert(header::LOCATION, location);
        response.headers_mut().remove(header::CONTENT_TYPE);
        *response.body_mut() = axum::body::Body::empty();
        Ok::<_, BusinessError>(response)
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg(feature = "contracts")]
pub fn credentials_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(OpenApi)]
    #[openapi(
        paths(
            sign_up,
            request_reset,
            request_verification,
            reset_password,
            reset_link,
            change_password,
            verify_email,
            verify_link
        ),
        components(schemas(
            EmailSignUpInput,
            PasswordResetRequestInput,
            PasswordResetInput,
            AccountPasswordResetLinkQuery,
            PasswordChangeInput,
            EmailVerificationRequestInput,
            EmailVerificationInput
        ))
    )]
    struct CredentialsApi;
    CredentialsApi::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::{
            account_credentials::{
                AccountCredentialRepository, AccountMailCryptography, ChangeCredential,
                CreatedPortalCredential, PortalSignupOutcome, PreparedCredentialMail,
                ResetCredential, SignUpCredential, VerifiedCredential, VerifyCredential,
            },
            account_ports::{
                AccountFuture, AccountRepository, AuthenticationSecrets, CompleteSignIn,
                CompletedSignIn, DeviceProof, DeviceSelection, PasswordHashing, ReserveSignIn,
                SelectedDevice, SignInReservation,
            },
        },
        domain::account_auth::{
            AccountPolicy, AccountSession, AccountUser, CredentialSnapshot, DeviceAccount,
            DeviceAccounts, HoldingOrigin, OpaqueSecret, Password, PasswordHash, SecretDigest,
            SecretPurpose,
        },
    };
    use axum::{
        body::{Body, to_bytes},
        http::{HeaderMap, HeaderValue, Request},
    };
    use erpx_platform_shared_server::public::{Clock, TimestampMillis};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
    };
    use tower::ServiceExt;

    const NOW: i64 = 1_800_000_000_000;
    const SECRET: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HANDLE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const OTHER_HANDLE: &str = "cccccccccccccccccccccccccccccccccccc";
    const OTHER_SECRET: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        }
    }
    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(NOW)
        }
    }
    struct FixedSecrets;
    impl AuthenticationSecrets for FixedSecrets {
        fn issue(&self) -> Result<OpaqueSecret, BusinessError> {
            Ok(OpaqueSecret::new(SECRET.into()).unwrap())
        }
        fn digest(&self, _purpose: SecretPurpose, _secret: &OpaqueSecret) -> SecretDigest {
            SecretDigest::new("c".repeat(64)).unwrap()
        }
        fn identifier(&self) -> Result<String, BusinessError> {
            Ok(HANDLE.into())
        }
    }
    struct FakePasswords {
        verify_ok: AtomicBool,
    }
    fn fake_hash() -> PasswordHash {
        PasswordHash::new("$argon2id$v=19$fake".into()).unwrap()
    }
    impl PasswordHashing for FakePasswords {
        fn hash(&self, _password: Password) -> AccountFuture<'_, PasswordHash> {
            Box::pin(async { Ok(fake_hash()) })
        }
        fn verify(
            &self,
            _password: Password,
            _expected: Option<PasswordHash>,
        ) -> AccountFuture<'_, bool> {
            let ok = self.verify_ok.load(Ordering::SeqCst);
            Box::pin(async move { Ok(ok) })
        }
    }
    struct FakeAuthRepo;
    fn unavail<T>() -> Result<T, BusinessError> {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "FAKE_UNAVAILABLE",
            "fake unavailable",
        ))
    }
    impl AccountRepository for FakeAuthRepo {
        fn reserve_sign_in(&self, _input: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
            Box::pin(async { unavail() })
        }
        fn complete_sign_in(&self, _input: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
            Box::pin(async { unavail() })
        }
        fn release_sign_in(&self, _reservation: SignInReservation) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn session(
            &self,
            _proof: DeviceProof,
            _audience: RequestAudience,
            _now: i64,
        ) -> AccountFuture<'_, Option<AccountSession>> {
            Box::pin(async { unavail() })
        }
        fn devices(&self, _proof: DeviceProof, _now: i64) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { unavail() })
        }
        fn initialize_device(
            &self,
            _proof: DeviceProof,
            _candidate: SecretDigest,
            _expected_revision: Option<i64>,
            _now: i64,
        ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
            Box::pin(async { unavail() })
        }
        fn select_device(&self, _input: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
            Box::pin(async { unavail() })
        }
        fn remove_device(&self, _input: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { unavail() })
        }
        fn sign_out(
            &self,
            _proof: DeviceProof,
            _audience: RequestAudience,
            _now: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn list_sessions(
            &self,
            _proof: DeviceProof,
            _audience: RequestAudience,
            _now: i64,
        ) -> AccountFuture<'_, Vec<crate::domain::account_auth::ListedSession>> {
            Box::pin(async { unavail() })
        }
        fn update_user(
            &self,
            _proof: DeviceProof,
            _audience: RequestAudience,
            _update: crate::domain::account_auth::UserProfileUpdate,
            _now: i64,
        ) -> AccountFuture<'_, crate::domain::account_auth::AccountUser> {
            Box::pin(async { unavail() })
        }
    }
    struct FakeMail;
    impl AccountMailCryptography for FakeMail {
        fn seal(
            &self,
            _proof_id: &str,
            _kind: CredentialProofKind,
            _account_origin: &str,
            _return_path: &str,
            _token: &OpaqueSecret,
        ) -> Result<String, BusinessError> {
            Ok("sealed".into())
        }
    }
    struct FakeCredRepo {
        calls: Mutex<Vec<String>>,
        inspect_mode: AtomicU8,
        verify_ok: AtomicBool,
        portal_exists: AtomicBool,
    }
    impl FakeCredRepo {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                inspect_mode: AtomicU8::new(0),
                verify_ok: AtomicBool::new(true),
                portal_exists: AtomicBool::new(false),
            }
        }
        fn record(&self, call: &str) {
            self.calls.lock().unwrap().push(call.to_owned());
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
        fn inspect_result(&self) -> Result<(), BusinessError> {
            match self.inspect_mode.load(Ordering::SeqCst) {
                1 => Err(crate::domain::account_credentials::invalid_proof()),
                2 => unavail(),
                _ => Ok(()),
            }
        }
    }
    impl AccountCredentialRepository for FakeCredRepo {
        fn inspect_password_reset(&self, _token: SecretDigest, _now: i64) -> AccountFuture<'_, ()> {
            self.record("inspect_password_reset");
            let result = self.inspect_result();
            Box::pin(async move { result })
        }
        fn inspect_legacy_password_reset(
            &self,
            _token: String,
            _now: i64,
        ) -> AccountFuture<'_, ()> {
            self.record("inspect_legacy_password_reset");
            let result = self.inspect_result();
            Box::pin(async move { result })
        }
        fn request_mail(&self, input: PreparedCredentialMail) -> AccountFuture<'_, ()> {
            self.record(&format!("request_mail:{}", input.kind.as_str()));
            Box::pin(async move { Ok(()) })
        }
        fn reset_password(&self, _input: ResetCredential) -> AccountFuture<'_, ()> {
            self.record("reset_password");
            Box::pin(async { Ok(()) })
        }
        fn verify_email(&self, input: VerifyCredential) -> AccountFuture<'_, VerifiedCredential> {
            self.record("verify_email");
            let ok = self.verify_ok.load(Ordering::SeqCst);
            Box::pin(async move {
                if !ok {
                    return Err(crate::domain::account_credentials::invalid_proof());
                }
                let user = AccountUser {
                    id: "user-1".into(),
                    name: "Ada Synthetic".into(),
                    email: "ada@example.test".into(),
                    email_verified: true,
                    image: None,
                };
                Ok(VerifiedCredential {
                    completed: CompletedSignIn {
                        session: AccountSession {
                            id: "session-1".into(),
                            user,
                            authenticated_at: NOW,
                            expires_at: NOW + 43_200_000,
                        },
                        devices: DeviceAccounts {
                            initialized: true,
                            revision: 1,
                            maximum: 5,
                            accounts: vec![DeviceAccount {
                                handle: input.handle.clone(),
                                name: "Ada Synthetic".into(),
                                email: "ada@example.test".into(),
                                image: None,
                                current: true,
                            }],
                        },
                    },
                    created_browser: true,
                })
            })
        }
        fn current_credential(
            &self,
            _proof: DeviceProof,
            _now: i64,
        ) -> AccountFuture<'_, CredentialSnapshot> {
            self.record("current_credential");
            Box::pin(async {
                Ok(CredentialSnapshot {
                    user_id: "user-1".into(),
                    name: "Ada Synthetic".into(),
                    email: "ada@example.test".into(),
                    image: None,
                    email_verified: true,
                    active: true,
                    password_hash: fake_hash(),
                })
            })
        }
        fn change_password(&self, _input: ChangeCredential) -> AccountFuture<'_, ()> {
            self.record("change_password");
            Box::pin(async { Ok(()) })
        }
        fn sign_up(&self, _input: SignUpCredential) -> AccountFuture<'_, ()> {
            self.record("sign_up");
            Box::pin(async { Ok(()) })
        }
        fn sign_up_legal(&self, _input: SignUpCredential) -> AccountFuture<'_, ()> {
            self.record("sign_up_legal");
            Box::pin(async { Ok(()) })
        }
        fn sign_up_portal(
            &self,
            _input: SignUpCredential,
        ) -> AccountFuture<'_, Option<CreatedPortalCredential>> {
            self.record("sign_up_portal");
            let exists = self.portal_exists.load(Ordering::SeqCst);
            Box::pin(async move {
                Ok((!exists).then(|| CreatedPortalCredential {
                    user_id: "usr_portal_fixture".into(),
                    created_at: NOW,
                }))
            })
        }
    }

    struct Fixture {
        router: Router,
        cred: Arc<FakeCredRepo>,
        passwords: Arc<FakePasswords>,
    }
    fn fixture(cred_policy: AccountPolicy) -> Fixture {
        let cred = Arc::new(FakeCredRepo::new());
        let passwords = Arc::new(FakePasswords {
            verify_ok: AtomicBool::new(true),
        });
        let passwords_port: Arc<dyn PasswordHashing> = passwords.clone();
        let secrets: Arc<dyn AuthenticationSecrets> = Arc::new(FixedSecrets);
        let clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock);
        let auth = Arc::new(
            AccountAuthentication::new(
                policy(),
                Arc::new(FakeAuthRepo),
                passwords_port.clone(),
                secrets.clone(),
                clock.clone(),
            )
            .unwrap(),
        );
        let credentials = Arc::new(
            AccountCredentials::new(
                cred_policy,
                cred.clone(),
                passwords_port,
                secrets,
                Arc::new(FakeMail),
                clock,
            )
            .unwrap(),
        );
        Fixture {
            router: account_credentials_router(auth, credentials).unwrap(),
            cred,
            passwords,
        }
    }
    fn default_fixture() -> Fixture {
        fixture(policy())
    }

    fn portal_credentials(repo: Arc<FakeCredRepo>) -> AccountCredentials {
        AccountCredentials::new(
            policy(),
            repo,
            Arc::new(FakePasswords {
                verify_ok: AtomicBool::new(true),
            }),
            Arc::new(FixedSecrets),
            Arc::new(FakeMail),
            Arc::new(FixedClock),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn portal_signup_creates_credential_and_returns_verification_token() {
        let repo = Arc::new(FakeCredRepo::new());
        let credentials = portal_credentials(repo.clone());
        let outcome = credentials
            .sign_up_portal(
                "Invited Customer".into(),
                "Invited@Example.Test",
                "fictional-password-2026!".into(),
                "signed.portal.token",
                Some("/customer-portal/enroll?verified=1"),
            )
            .await
            .unwrap();
        match outcome {
            PortalSignupOutcome::Created {
                user_id,
                name,
                email,
                created_at,
                verification_token,
            } => {
                assert_eq!(user_id, "usr_portal_fixture");
                assert_eq!(name, "Invited Customer");
                // Email normalized like retained better-auth sign-up.
                assert_eq!(email.as_str(), "invited@example.test");
                assert_eq!(created_at, NOW);
                assert!(!verification_token.is_empty());
            }
            _ => panic!("expected Created outcome"),
        }
        assert_eq!(repo.calls(), ["sign_up_portal"]);
    }

    #[tokio::test]
    async fn portal_signup_existing_account_and_validation_rejections() {
        let repo = Arc::new(FakeCredRepo::new());
        repo.portal_exists.store(true, Ordering::SeqCst);
        let credentials = portal_credentials(repo.clone());
        let outcome = credentials
            .sign_up_portal(
                "Invited Customer".into(),
                "invited@example.test",
                "fictional-password-2026!".into(),
                "signed.portal.token",
                Some("/customer-portal/enroll?verified=1"),
            )
            .await
            .unwrap();
        assert_eq!(outcome, PortalSignupOutcome::AlreadyExists);

        // Over-long password: better-auth BAD_REQUEST parity, repo untouched.
        let repo = Arc::new(FakeCredRepo::new());
        let credentials = portal_credentials(repo.clone());
        let outcome = credentials
            .sign_up_portal(
                "Invited Customer".into(),
                "invited@example.test",
                "a".repeat(129),
                "signed.portal.token",
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            outcome,
            PortalSignupOutcome::Rejected {
                status: 400,
                code: "PASSWORD_TOO_LONG".into(),
                message: "Password too long".into(),
            }
        );
        assert!(repo.calls().is_empty());
    }

    async fn call(
        router: Router,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let response = router
            .oneshot(builder.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 8192).await.unwrap().to_vec();
        (parts.status, parts.headers, bytes)
    }
    fn post_json(
        router: Router,
        uri: &str,
        value: serde_json::Value,
    ) -> impl Future<Output = (StatusCode, HeaderMap, Vec<u8>)> {
        call(
            router,
            "POST",
            uri,
            &[
                ("host", "account.example.test"),
                ("origin", "https://account.example.test"),
                ("content-type", "application/json"),
            ],
            serde_json::to_vec(&value).unwrap(),
        )
    }
    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).unwrap()
    }
    fn set_cookies(headers: &HeaderMap) -> Vec<String> {
        headers
            .get_all("set-cookie")
            .iter()
            .map(|value: &HeaderValue| value.to_str().unwrap().to_owned())
            .collect()
    }
    fn assert_private(headers: &HeaderMap) {
        assert_eq!(headers["referrer-policy"], "no-referrer");
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["vary"], "Origin, Cookie");
        assert_eq!(headers["x-content-type-options"], "nosniff");
    }
    const HOST: (&str, &str) = ("host", "account.example.test");
    fn token64() -> String {
        "e".repeat(64)
    }

    #[test]
    fn router_rejects_mismatched_authority_with_exact_error() {
        let mut other = policy();
        other.account_host = "other-account.example.test".into();
        other.account_origin = "https://other-account.example.test".into();
        let cred = Arc::new(FakeCredRepo::new());
        let passwords: Arc<dyn PasswordHashing> = Arc::new(FakePasswords {
            verify_ok: AtomicBool::new(true),
        });
        let secrets: Arc<dyn AuthenticationSecrets> = Arc::new(FixedSecrets);
        let clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock);
        let auth = Arc::new(
            AccountAuthentication::new(
                policy(),
                Arc::new(FakeAuthRepo),
                passwords.clone(),
                secrets.clone(),
                clock.clone(),
            )
            .unwrap(),
        );
        let credentials = Arc::new(
            AccountCredentials::new(other, cred, passwords, secrets, Arc::new(FakeMail), clock)
                .unwrap(),
        );
        let error = account_credentials_router(auth, credentials).unwrap_err();
        assert_eq!(error.code, "ACCOUNT_AUTHORITY_MISMATCH");
        assert_eq!(
            error.message,
            "Assemble Account services with the same exact authority."
        );
    }

    #[tokio::test]
    async fn mail_requests_return_identical_private_status_bytes() {
        let fx = default_fixture();
        for (path, kind) in [
            ("/api/auth/request-password-reset", "password_reset"),
            ("/api/auth/send-verification-email", "email_verification"),
        ] {
            let (status, headers, body) = post_json(
                fx.router.clone(),
                path,
                serde_json::json!({"email": "ada@example.test"}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(text(&body), r#"{"status":true}"#);
            assert_eq!(headers["content-type"], "application/json");
            assert!(set_cookies(&headers).is_empty());
            assert_private(&headers);
            assert_eq!(
                fx.cred.calls().last().unwrap(),
                &format!("request_mail:{kind}")
            );
        }
    }

    #[tokio::test]
    async fn mutation_gates_are_exact_and_never_reach_repository() {
        let fx = default_fixture();
        // Missing Origin on a mutation.
        let (status, headers, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/request-password-reset",
            &[HOST, ("content-type", "application/json")],
            br#"{"email":"ada@example.test"}"#.to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"INVALID_ORIGIN","message":"Open Account from an approved origin."}}"#
        );
        assert_private(&headers);
        // Wrong Origin.
        let (status, _, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/request-password-reset",
            &[
                HOST,
                ("origin", "https://evil.example.test"),
                ("content-type", "application/json"),
            ],
            br#"{"email":"ada@example.test"}"#.to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(text(&body).contains("INVALID_ORIGIN"));
        // Wrong host is the private plain-text 404.
        let (status, headers, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/request-password-reset",
            &[
                ("host", "acme.example.test"),
                ("origin", "https://account.example.test"),
                ("content-type", "application/json"),
            ],
            br#"{"email":"ada@example.test"}"#.to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(text(&body), "Not found.");
        assert_eq!(headers["content-type"], "text/plain; charset=utf-8");
        assert_private(&headers);
        // Wrong content type and unknown fields are exact 400 codes.
        let (status, _, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/request-password-reset",
            &[
                HOST,
                ("origin", "https://account.example.test"),
                ("content-type", "text/plain"),
            ],
            br#"{"email":"ada@example.test"}"#.to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"JSON_CONTENT_TYPE_REQUIRED","message":"The Account request is invalid."}}"#
        );
        let (status, _, body) = post_json(
            fx.router.clone(),
            "/api/auth/request-password-reset",
            serde_json::json!({"email": "ada@example.test", "extra": 1}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"INVALID_REQUEST_BODY","message":"The Account request is invalid."}}"#
        );
        assert!(
            fx.cred.calls().is_empty(),
            "gates must not reach the repository: {:?}",
            fx.cred.calls()
        );
    }

    #[tokio::test]
    async fn sign_up_without_invitation_is_exact_403_and_open_sign_up_needs_no_session() {
        let fx = default_fixture();
        let (status, _, body) = post_json(
            fx.router.clone(),
            "/api/auth/sign-up/email",
            serde_json::json!({"name": "New Staff", "email": "new@example.test", "password": "synthetic-fixture-password"}),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"INVITATION_REQUIRED","message":"Use a current approved invitation to create an Account."}}"#
        );
        assert!(fx.cred.calls().is_empty());
        let token = token64();
        let (status, headers, body) = post_json(
            fx.router.clone(),
            "/api/auth/sign-up/email",
            serde_json::json!({"name": "New Staff", "email": "new@example.test", "password": "synthetic-fixture-password", "invitationToken": token}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text(&body), r#"{"status":true}"#);
        assert!(set_cookies(&headers).is_empty());
        assert_eq!(fx.cred.calls(), vec!["sign_up".to_owned()]);
    }

    #[tokio::test]
    async fn reset_password_post_maps_proof_and_password_failures_exactly() {
        let fx = default_fixture();
        let token = token64();
        let (status, _, body) = post_json(
            fx.router.clone(),
            "/api/auth/reset-password",
            serde_json::json!({"token": token, "newPassword": "different-synthetic-password"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text(&body), r#"{"status":true}"#);
        assert_eq!(fx.cred.calls(), vec!["reset_password".to_owned()]);
        let (status, _, body) = post_json(
            fx.router.clone(),
            "/api/auth/reset-password",
            serde_json::json!({"token": "abc", "newPassword": "different-synthetic-password"}),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"ACCOUNT_PROOF_UNAVAILABLE","message":"This link expired, was replaced or was already used. Request a new link."}}"#
        );
        let (status, _, body) = post_json(
            fx.router.clone(),
            "/api/auth/reset-password",
            serde_json::json!({"token": token64(), "newPassword": "short"}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"PASSWORD_TOO_SHORT","message":"Use at least 12 characters."}}"#
        );
        assert_eq!(fx.cred.calls(), vec!["reset_password".to_owned()]);
    }

    #[tokio::test]
    async fn change_password_clears_only_the_active_session_cookies() {
        let fx = default_fixture();
        let cookie = format!(
            "__Secure-erpx-account.session_token={SECRET}; __Secure-erpx-account.session_token_multi-{HANDLE}={SECRET}; __Secure-erpx-account.session_token_multi-{OTHER_HANDLE}={OTHER_SECRET}"
        );
        fx.passwords.verify_ok.store(false, Ordering::SeqCst);
        let (status, _, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/change-password",
            &[HOST, ("origin", "https://account.example.test"), ("content-type", "application/json"), ("cookie", &cookie)],
            br#"{"currentPassword":"synthetic-fixture-password","newPassword":"different-synthetic-password"}"#.to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"INVALID_EMAIL_OR_PASSWORD","message":"Check your email, password or approved Directory sign-in."}}"#
        );
        fx.passwords.verify_ok.store(true, Ordering::SeqCst);
        let (status, headers, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/change-password",
            &[HOST, ("origin", "https://account.example.test"), ("content-type", "application/json"), ("cookie", &cookie)],
            br#"{"currentPassword":"synthetic-fixture-password","newPassword":"different-synthetic-password"}"#.to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text(&body), r#"{"status":true}"#);
        assert_eq!(
            set_cookies(&headers),
            vec![
                "__Secure-erpx-account.session_token=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0".to_owned(),
                format!("__Secure-erpx-account.session_token_multi-{HANDLE}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"),
            ]
        );
        assert_private(&headers);
    }

    #[tokio::test]
    async fn verify_email_post_returns_exact_user_bytes_and_cookie_order() {
        let fx = default_fixture();
        let cookie =
            format!("__Secure-erpx-account.session_token_multi-{OTHER_HANDLE}={OTHER_SECRET}");
        let (status, headers, body) = call(
            fx.router.clone(),
            "POST",
            "/api/auth/verify-email",
            &[
                HOST,
                ("origin", "https://account.example.test"),
                ("content-type", "application/json"),
                ("cookie", &cookie),
            ],
            format!(r#"{{"token":"{}","callbackURL":"/onboarding"}}"#, token64()).into_bytes(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            text(&body),
            r#"{"user":{"id":"user-1","name":"Ada Synthetic","email":"ada@example.test","emailVerified":true,"image":null}}"#
        );
        assert_eq!(
            set_cookies(&headers),
            vec![
                format!(
                    "__Secure-erpx-account.session_token_multi-{OTHER_HANDLE}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
                ),
                format!(
                    "__Host-erpx-device={SECRET}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=43200"
                ),
                format!(
                    "__Secure-erpx-account.session_token={SECRET}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=43200"
                ),
                format!(
                    "__Secure-erpx-account.session_token_multi-{HANDLE}={SECRET}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=43200"
                ),
            ]
        );
        assert_private(&headers);
        // A hostile callback is rejected before the proof is consumed.
        let calls_before = fx.cred.calls();
        let (status, _, body) = post_json(
            fx.router.clone(),
            "/api/auth/verify-email",
            serde_json::json!({"token": token64(), "callbackURL": "//evil.example.test"}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(text(&body).contains("INVALID_RETURN_PATH"));
        assert_eq!(fx.cred.calls(), calls_before);
    }

    #[tokio::test]
    async fn verify_email_link_is_303_empty_private_and_does_not_consume_on_bad_revision() {
        let fx = default_fixture();
        let uri = format!(
            "/api/auth/verify-email?token={}&callbackURL=%2Fonboarding&revision=0",
            token64()
        );
        let (status, headers, body) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(headers["location"], "/onboarding");
        assert!(body.is_empty());
        assert!(
            !headers.contains_key("content-type"),
            "303 redirect must not carry a body content type"
        );
        assert_eq!(set_cookies(&headers).len(), 3);
        assert_private(&headers);
        // Bad revision and bad callback fail before consumption.
        for (bad_uri, code) in [
            (
                format!(
                    "/api/auth/verify-email?token={}&callbackURL=%2Fonboarding&revision=abc",
                    token64()
                ),
                "INVALID_DEVICE_REVISION",
            ),
            (
                format!(
                    "/api/auth/verify-email?token={}&callbackURL=%2F%2Fevil.example.test",
                    token64()
                ),
                "INVALID_RETURN_PATH",
            ),
        ] {
            let calls_before = fx.cred.calls();
            let (status, _, body) = call(fx.router.clone(), "GET", &bad_uri, &[HOST], vec![]).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad_uri}");
            assert!(text(&body).contains(code), "{}", text(&body));
            assert_eq!(fx.cred.calls(), calls_before);
        }
    }

    #[tokio::test]
    async fn reset_password_link_redirects_with_token_or_error_and_never_consumes() {
        let fx = default_fixture();
        let token = token64();
        let uri = format!("/api/auth/reset-password/{token}?callbackURL=%2Freset-password");
        let (status, headers, body) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            headers["location"],
            format!("https://account.example.test/reset-password?token={token}")
        );
        assert!(body.is_empty());
        assert!(set_cookies(&headers).is_empty());
        assert_private(&headers);
        assert_eq!(fx.cred.calls(), vec!["inspect_password_reset".to_owned()]);
        // Same-origin absolute callback keeps its query, drops token/error, then appends the proof.
        let uri = format!(
            "/api/auth/reset-password/{token}?callbackURL=https%3A%2F%2Faccount.example.test%2Freset-password%3Ffoo%3Dbar%26error%3Dx"
        );
        let (status, headers, _) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            headers["location"],
            format!("https://account.example.test/reset-password?foo=bar&token={token}")
        );
        // Invalid proof redirects to the error form, still unconsumed.
        fx.cred.inspect_mode.store(1, Ordering::SeqCst);
        let uri = format!("/api/auth/reset-password/bad-token?callbackURL=%2Freset-password");
        let (status, headers, _) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            headers["location"],
            "https://account.example.test/reset-password?error=INVALID_TOKEN"
        );
        assert_eq!(
            fx.cred.calls().last().unwrap(),
            "inspect_legacy_password_reset"
        );
        // Unavailable stays a private 503 JSON error, not a redirect.
        fx.cred.inspect_mode.store(2, Ordering::SeqCst);
        let uri = format!("/api/auth/reset-password/{token}?callbackURL=%2Freset-password");
        let (status, headers, body) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            text(&body),
            r#"{"error":{"code":"FAKE_UNAVAILABLE","message":"fake unavailable"}}"#
        );
        assert_private(&headers);
        // Foreign callback is rejected before any repository read.
        let calls_before = fx.cred.calls();
        let uri = format!(
            "/api/auth/reset-password/{token}?callbackURL=https%3A%2F%2Fevil.example.test%2Freset-password"
        );
        let (status, _, _) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(fx.cred.calls(), calls_before);
    }

    #[tokio::test]
    async fn mail_links_accept_callbacks_at_the_decoded_utf16_bound() {
        // Retained TS bounds the decoded callback at 4096 UTF-16 units
        // (`safeProductReturnPath` on `value.length`); mail rendering
        // percent-encodes the return path, so a domain-valid callback
        // at the bound arrives as a raw query far beyond 4096 bytes.
        // Both GET links must accept it, reject one unit over at the
        // decoded bound without touching the repository, and still
        // reject a raw query beyond the encoded bound.
        let fx = default_fixture();
        let token = token64();
        let encoded =
            |path: &str| url::form_urlencoded::byte_serialize(path.as_bytes()).collect::<String>();
        let at_bound = format!("/{}", "\u{00e9}".repeat(4095));
        let over_bound = format!("/{}", "\u{00e9}".repeat(4096));
        assert!(encoded(&at_bound).len() > 8192);
        let uri = format!(
            "/api/auth/reset-password/{token}?callbackURL={}",
            encoded(&at_bound)
        );
        let (status, headers, _) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::FOUND);
        let location = headers["location"].to_str().unwrap();
        assert!(
            location.starts_with("https://account.example.test/%C3%A9"),
            "{location}"
        );
        assert!(location.ends_with(&format!("?token={token}")), "{location}");
        assert_eq!(fx.cred.calls(), vec!["inspect_password_reset".to_owned()]);
        let uri = format!(
            "/api/auth/verify-email?token={}&callbackURL={}",
            token64(),
            encoded(&at_bound)
        );
        let (status, headers, _) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(headers["location"].as_bytes(), at_bound.as_bytes());
        assert_eq!(fx.cred.calls().last().unwrap(), "verify_email");
        for (uri, code) in [
            (
                format!(
                    "/api/auth/reset-password/{token}?callbackURL={}",
                    encoded(&over_bound)
                ),
                "INVALID_RETURN_PATH",
            ),
            (
                format!(
                    "/api/auth/verify-email?token={}&callbackURL={}",
                    token64(),
                    encoded(&over_bound)
                ),
                "INVALID_RETURN_PATH",
            ),
        ] {
            let calls_before = fx.cred.calls();
            let (status, _, body) = call(fx.router.clone(), "GET", &uri, &[HOST], vec![]).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            assert!(text(&body).contains(code), "{}", text(&body));
            assert_eq!(fx.cred.calls(), calls_before);
        }
        let huge = "a".repeat(MAX_LINK_QUERY_BYTES + 1);
        let (status, _, body) = call(
            fx.router.clone(),
            "GET",
            &format!("/api/auth/reset-password/{token}?callbackURL={huge}"),
            &[HOST],
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(text(&body).contains("INVALID_RETURN_PATH"));
        let (status, _, body) = call(
            fx.router.clone(),
            "GET",
            &format!(
                "/api/auth/verify-email?token={}&callbackURL={huge}",
                token64()
            ),
            &[HOST],
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(text(&body).contains("INVALID_VERIFICATION_LINK"));
    }

    #[tokio::test]
    async fn unsupported_method_on_known_path_is_405() {
        let fx = default_fixture();
        let (status, _, _) = call(
            fx.router.clone(),
            "GET",
            "/api/auth/sign-up/email",
            &[HOST],
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }
}
