use crate::{
    adapters::account_http::{central, failure, json, private},
    application::{account_auth::AccountAuthentication, account_invitations::AccountInvitations},
    public::account_contracts::*,
};
use axum::{
    Json, Router,
    extract::{Query, Request, State},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;
#[derive(Clone)]
struct InvitationHttpState {
    authentication: Arc<AccountAuthentication>,
    invitations: Arc<AccountInvitations>,
}
pub fn account_invitations_router(
    authentication: Arc<AccountAuthentication>,
    invitations: Arc<AccountInvitations>,
) -> Result<Router, BusinessError> {
    let policy = invitations.policy();
    if authentication.policy.account_origin != policy.account_origin
        || authentication.policy.account_host != policy.account_host
        || authentication.policy.environment != policy.environment
    {
        return Err(BusinessError::invalid(
            "ACCOUNT_AUTHORITY_MISMATCH",
            "Assemble Account services with the same exact authority.",
        ));
    }
    Ok(Router::new()
        .route("/api/v1/account-invitations", get(inspect).post(accept))
        .with_state(InvitationHttpState {
            authentication,
            invitations,
        }))
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/api/v1/account-invitations",params(("token"=String,Query,description="Private invitation bearer proof")),responses((status=200,body=AccountInvitationInspectResponse),(status=403,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn inspect(State(state): State<InvitationHttpState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    drop(body);
    let result = async {
        central(&state.authentication, &parts.headers, false, false)?;
        if parts.uri.query().is_some_and(|q| q.chars().count() > 4096) {
            return Err(BusinessError::invalid(
                "INVALID_INVITATION_QUERY",
                "Use the current invitation link.",
            ));
        }
        let Query(input) = Query::<AccountInvitationInspectInput>::try_from_uri(&parts.uri)
            .map_err(|_| {
                BusinessError::invalid(
                    "INVALID_INVITATION_QUERY",
                    "Use the current invitation link.",
                )
            })?;
        let state = state.invitations.inspect(input.token).await?;
        Ok::<_, BusinessError>(private(
            Json(AccountInvitationInspectResponse {
                data: AccountInvitationInfo {
                    name: state.name,
                    email: state.email,
                    existing_account: state.existing_account,
                },
            })
            .into_response(),
            None,
        ))
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account-invitations",request_body=AccountInvitationAcceptInput,responses((status=200,body=AccountInvitationAcceptResponse),(status=400,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn accept(State(state): State<InvitationHttpState>, request: Request) -> Response {
    let result = async {
        central(&state.authentication, request.headers(), true, true)?;
        let input: AccountInvitationAcceptInput = json(request).await?;
        state
            .invitations
            .accept(input.token, input.password)
            .await?;
        Ok::<_, BusinessError>(private(
            Json(AccountInvitationAcceptResponse {
                data: AccountInvitationAccepted { activated: true },
            })
            .into_response(),
            None,
        ))
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg(feature = "contracts")]
pub fn invitation_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(inspect, accept),
        components(schemas(
            AccountInvitationInspectInput,
            AccountInvitationAcceptInput,
            AccountInvitationInfo,
            AccountInvitationInspectResponse,
            AccountInvitationAccepted,
            AccountInvitationAcceptResponse,
            AccountAuthError,
            AccountAuthErrorResponse
        ))
    )]
    struct Document;
    Document::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adapters::account_crypto::{SystemAccountClock, SystemAuthenticationSecrets},
        application::{
            account_credentials::{
                AccountCredentialRepository, AccountCredentials, AccountMailCryptography,
                ChangeCredential, PreparedCredentialMail, ResetCredential, SignUpCredential,
                VerifiedCredential, VerifyCredential,
            },
            account_invitations::{AccountInvitationRepository, InvitationAccountState},
            account_ports::{
                AccountFuture, AccountRepository, CompleteSignIn, CompletedSignIn, DeviceProof,
                DeviceSelection, PasswordHashing, ReserveSignIn, SelectedDevice, SignInReservation,
            },
        },
        domain::{
            account_auth::{
                AccountPolicy, AccountSession, CredentialSnapshot, DeviceAccounts, OpaqueSecret,
                Password, PasswordHash, RequestAudience, SecretDigest,
            },
            account_credentials::CredentialProofKind,
        },
    };
    use axum::{
        body::{Body, to_bytes},
        http::{StatusCode, header},
    };
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HASH: &str = "$argon2id$v=19$fixturehash";

    fn unavailable<T>() -> Result<T, BusinessError> {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "UNAVAILABLE",
            "Unavailable.",
        ))
    }

    struct UnusedAuthRepository;
    impl AccountRepository for UnusedAuthRepository {
        fn reserve_sign_in(&self, _: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
            Box::pin(async { unavailable() })
        }
        fn complete_sign_in(&self, _: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
            Box::pin(async { unavailable() })
        }
        fn release_sign_in(&self, _: SignInReservation) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn session(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<AccountSession>> {
            Box::pin(async { unavailable() })
        }
        fn devices(&self, _: DeviceProof, _: i64) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { unavailable() })
        }
        fn initialize_device(
            &self,
            _: DeviceProof,
            _: SecretDigest,
            _: Option<i64>,
            _: i64,
        ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
            Box::pin(async { unavailable() })
        }
        fn select_device(&self, _: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
            Box::pin(async { unavailable() })
        }
        fn remove_device(&self, _: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { unavailable() })
        }
        fn sign_out(&self, _: DeviceProof, _: RequestAudience, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn list_sessions(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Vec<crate::domain::account_auth::ListedSession>> {
            Box::pin(async { unavailable() })
        }
        fn update_user(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: crate::domain::account_auth::UserProfileUpdate,
            _: i64,
        ) -> AccountFuture<'_, crate::domain::account_auth::AccountUser> {
            Box::pin(async { unavailable() })
        }
    }

    struct UnusedCredentialRepository;
    impl AccountCredentialRepository for UnusedCredentialRepository {
        fn inspect_password_reset(&self, _: SecretDigest, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn inspect_legacy_password_reset(&self, _: String, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn request_mail(&self, _: PreparedCredentialMail) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn reset_password(&self, _: ResetCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn verify_email(&self, _: VerifyCredential) -> AccountFuture<'_, VerifiedCredential> {
            Box::pin(async { unavailable() })
        }
        fn current_credential(
            &self,
            _: DeviceProof,
            _: i64,
        ) -> AccountFuture<'_, CredentialSnapshot> {
            Box::pin(async { unavailable() })
        }
        fn change_password(&self, _: ChangeCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn sign_up(&self, _: SignUpCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn sign_up_legal(&self, _: SignUpCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavailable() })
        }
        fn sign_up_portal(
            &self,
            _: SignUpCredential,
        ) -> AccountFuture<
            '_,
            Option<crate::application::account_credentials::CreatedPortalCredential>,
        > {
            Box::pin(async { unavailable() })
        }
    }

    struct UnusedMail;
    impl AccountMailCryptography for UnusedMail {
        fn seal(
            &self,
            _: &str,
            _: CredentialProofKind,
            _: &str,
            _: &str,
            _: &OpaqueSecret,
        ) -> Result<String, BusinessError> {
            unavailable()
        }
    }

    struct FakePasswords(bool);
    impl PasswordHashing for FakePasswords {
        fn hash(&self, _: Password) -> AccountFuture<'_, PasswordHash> {
            Box::pin(async { PasswordHash::new(HASH.into()) })
        }
        fn verify(&self, _: Password, _: Option<PasswordHash>) -> AccountFuture<'_, bool> {
            let ok = self.0;
            Box::pin(async move { Ok(ok) })
        }
    }

    struct FakeInvitations {
        credential: Option<CredentialSnapshot>,
        activated: Arc<Mutex<bool>>,
    }
    impl AccountInvitationRepository for FakeInvitations {
        fn current(&self, _: SecretDigest, _: i64) -> AccountFuture<'_, InvitationAccountState> {
            let credential = self.credential.clone();
            Box::pin(async move {
                Ok(InvitationAccountState {
                    name: "Synthetic Invitee".into(),
                    email: "invited@example.test".into(),
                    credential,
                    existing_account: false,
                })
            })
        }
        fn activate(&self, _: SecretDigest, _: PasswordHash) -> AccountFuture<'_, ()> {
            let activated = self.activated.clone();
            Box::pin(async move {
                *activated.lock().unwrap() = true;
                Ok(())
            })
        }
    }

    fn policy(environment: &str) -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: environment.into(),
            require_email_verification: true,
            holdings: vec![],
            products: vec![],
        }
    }

    fn credential() -> CredentialSnapshot {
        CredentialSnapshot {
            user_id: "fixture-a".into(),
            name: "Synthetic Invitee".into(),
            email: "invited@example.test".into(),
            image: None,
            email_verified: true,
            active: true,
            password_hash: PasswordHash::new(HASH.into()).unwrap(),
        }
    }

    fn services(
        verify: bool,
        with_credential: bool,
        invitation_environment: &str,
    ) -> (
        Arc<AccountAuthentication>,
        Arc<AccountInvitations>,
        Arc<Mutex<bool>>,
    ) {
        let passwords = Arc::new(FakePasswords(verify));
        let secrets = Arc::new(SystemAuthenticationSecrets);
        let clock = Arc::new(SystemAccountClock);
        let authentication = Arc::new(
            AccountAuthentication::new(
                policy("development"),
                Arc::new(UnusedAuthRepository),
                passwords.clone(),
                secrets.clone(),
                clock.clone(),
            )
            .unwrap(),
        );
        let credentials = Arc::new(
            AccountCredentials::new(
                policy(invitation_environment),
                Arc::new(UnusedCredentialRepository),
                passwords.clone(),
                secrets.clone(),
                Arc::new(UnusedMail),
                clock.clone(),
            )
            .unwrap(),
        );
        let activated = Arc::new(Mutex::new(false));
        let invitations = Arc::new(AccountInvitations::new(
            Arc::new(FakeInvitations {
                credential: with_credential.then(credential),
                activated: activated.clone(),
            }),
            credentials,
            passwords,
            secrets,
            clock,
        ));
        (authentication, invitations, activated)
    }

    fn invitation_router(verify: bool, with_credential: bool) -> (Router, Arc<Mutex<bool>>) {
        let (authentication, invitations, activated) =
            services(verify, with_credential, "development");
        (
            account_invitations_router(authentication, invitations).unwrap(),
            activated,
        )
    }

    async fn bytes(response: Response) -> String {
        String::from_utf8(to_bytes(response.into_body(), 8192).await.unwrap().to_vec()).unwrap()
    }

    fn assert_private(response: &Response) {
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["vary"], "Origin, Cookie");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
    }

    // Retained TS client (account-auth.ts invitationInfo) accepts exactly
    // {"data":{"name":..,"email":..,"existingAccount":..}} and error bodies
    // exactly {"error":{"code":..,"message":..}} (authError validator).
    #[tokio::test]
    async fn account_invitations_inspect_success_bytes_are_exact() {
        let (router, _) = invitation_router(true, false);
        let response = router
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/account-invitations?token={TOKEN}"))
                    .header("host", "account.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_private(&response);
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        let body = bytes(response).await;
        assert_eq!(
            body,
            r#"{"data":{"name":"Synthetic Invitee","email":"invited@example.test","existingAccount":false}}"#
        );
        assert!(!body.contains(TOKEN));
    }

    #[tokio::test]
    async fn account_invitations_inspect_rejects_host_and_query_exact() {
        let (router, _) = invitation_router(true, false);
        let unknown = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/account-invitations?token={TOKEN}"))
                    .header("host", "unknown.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            unknown.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
        assert_private(&unknown);
        assert_eq!(bytes(unknown).await, "Not found.");

        for uri in [
            "/api/v1/account-invitations".to_owned(),
            format!("/api/v1/account-invitations?token={}", "a".repeat(4100)),
        ] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header("host", "account.example.test")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
            assert_private(&response);
            assert_eq!(
                bytes(response).await,
                r#"{"error":{"code":"INVALID_INVITATION_QUERY","message":"Use the current invitation link."}}"#
            );
        }
    }

    #[tokio::test]
    async fn account_invitations_accept_success_bytes_are_exact() {
        let (router, activated) = invitation_router(true, true);
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/account-invitations")
                    .header("host", "account.example.test")
                    .header("origin", "https://account.example.test")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({"token": TOKEN, "password": "synthetic-fixture-password"})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_private(&response);
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        assert_eq!(bytes(response).await, r#"{"data":{"activated":true}}"#);
        assert!(*activated.lock().unwrap());
    }

    #[tokio::test]
    async fn account_invitations_accept_rejects_origin_body_and_password_exact() {
        let (router, activated) = invitation_router(true, true);
        let valid = serde_json::json!({"token": TOKEN, "password": "synthetic-fixture-password"})
            .to_string();
        for (origin, content_type, body, status, expected) in [
            (
                Some("https://acme.example.test"),
                "application/json",
                valid.clone(),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"INVALID_ORIGIN","message":"Open Account from an approved origin."}}"#,
            ),
            (
                None,
                "application/json",
                valid.clone(),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"INVALID_ORIGIN","message":"Open Account from an approved origin."}}"#,
            ),
            (
                Some("https://account.example.test"),
                "text/plain",
                valid.clone(),
                StatusCode::BAD_REQUEST,
                r#"{"error":{"code":"JSON_CONTENT_TYPE_REQUIRED","message":"The Account request is invalid."}}"#,
            ),
            (
                Some("https://account.example.test"),
                "application/json",
                "{broken".to_owned(),
                StatusCode::BAD_REQUEST,
                r#"{"error":{"code":"INVALID_REQUEST_BODY","message":"The Account request is invalid."}}"#,
            ),
            (
                Some("https://account.example.test"),
                "application/json",
                r#"{"token":"x","password":"synthetic-fixture-password","extra":1}"#.to_owned(),
                StatusCode::BAD_REQUEST,
                r#"{"error":{"code":"INVALID_REQUEST_BODY","message":"The Account request is invalid."}}"#,
            ),
            (
                Some("https://account.example.test"),
                "application/json",
                serde_json::json!({"token": TOKEN, "password": "short"}).to_string(),
                StatusCode::BAD_REQUEST,
                r#"{"error":{"code":"PASSWORD_TOO_SHORT","message":"Use at least 12 characters."}}"#,
            ),
        ] {
            let mut request = Request::builder()
                .method("POST")
                .uri("/api/v1/account-invitations")
                .header("host", "account.example.test")
                .header("content-type", content_type);
            if let Some(origin) = origin {
                request = request.header("origin", origin);
            }
            let response = router
                .clone()
                .oneshot(request.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), status);
            assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
            assert_private(&response);
            assert_eq!(bytes(response).await, expected);
            assert!(!*activated.lock().unwrap());
        }

        let (router, activated) = invitation_router(false, true);
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/account-invitations")
                    .header("host", "account.example.test")
                    .header("origin", "https://account.example.test")
                    .header("content-type", "application/json")
                    .body(Body::from(valid))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            bytes(response).await,
            r#"{"error":{"code":"ACTIVATION_RETRY_PASSWORD","message":"Use the password from your first activation attempt."}}"#
        );
        assert!(!*activated.lock().unwrap());
    }

    #[test]
    fn account_invitations_router_rejects_authority_mismatch() {
        let (authentication, invitations, _) = services(true, true, "production");
        let error = account_invitations_router(authentication, invitations).unwrap_err();
        assert_eq!(error.code, "ACCOUNT_AUTHORITY_MISMATCH");
        assert_eq!(
            error.message,
            "Assemble Account services with the same exact authority."
        );
    }
}
