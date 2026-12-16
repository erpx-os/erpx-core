use crate::public::account_contracts::{AccountAuthError, AccountAuthErrorResponse};
use crate::{
    adapters::account_http::{failure, invalid, json, one_header, presented, private},
    application::account_security::AccountSecurity,
    domain::account_auth::RequestAudience,
    public::{account_contracts::AccountRevision, account_security_http::*},
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::Arc;

fn private_headers<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    router.layer(axum::middleware::from_fn(
        |request: Request, next: axum::middleware::Next| async move {
            let mut response = private(next.run(request).await, None);
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("private, no-store"),
            );
            response.headers_mut().insert(
                header::REFERRER_POLICY,
                axum::http::HeaderValue::from_static("no-referrer"),
            );
            response
        },
    ))
}

/// Explicit private composition only; this does not mount into the old runtime.
pub fn account_security_router(service: Arc<AccountSecurity>) -> Router {
    private_headers(
        Router::new()
            .route("/api/v1/account/iam/mfa/enroll", post(enroll))
            .route("/api/v1/account/iam/mfa/verify", post(verify))
            .route("/api/v1/account/security", get(read).post(revoke)),
    )
    .with_state(service)
}

/// Security surface only (`/api/v1/account/security`), for
/// compositions that mount the IAM catch-all router
/// (`account_iam_router`, which owns the MFA passthrough) beside
/// this owner instead of duplicating the MFA routes.
pub fn account_security_only_router(service: Arc<AccountSecurity>) -> Router {
    private_headers(Router::new().route("/api/v1/account/security", get(read).post(revoke)))
        .with_state(service)
}
fn audience(
    service: &AccountSecurity,
    request: &Request,
    personal: bool,
    mutation: bool,
) -> Result<RequestAudience, BusinessError> {
    let host = one_header(request.headers(), "host")?
        .ok_or_else(|| invalid("MISSING_REQUEST_AUTHORITY"))?;
    let audience = service
        .policy
        .audience(host)
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    if personal && audience != RequestAudience::Account {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        ));
    }
    let origin = one_header(request.headers(), "origin")?;
    // B0 personal POST requires an Origin; MFA keeps its existing missing-Origin
    // API behavior but rejects every supplied foreign origin on all audiences.
    if (personal && mutation && origin.is_none())
        || ((!personal || mutation) && origin.is_some_and(|o| o != format!("https://{host}")))
    {
        // Retained TS messages differ by surface: the personal security
        // route says "Use ERPX Account to manage your sign-ins.", while the
        // MFA sameOrigin guard says "Use the ERPX application...".
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            if personal {
                "Use ERPX Account to manage your sign-ins."
            } else {
                "Use the ERPX application to submit this request."
            },
        ));
    }
    Ok(audience)
}
fn failed(error: BusinessError) -> Response {
    let status = match error.code {
        "IAM_RATE_LIMIT" => Some(StatusCode::TOO_MANY_REQUESTS),
        "JSON_CONTENT_TYPE_REQUIRED" => Some(StatusCode::UNSUPPORTED_MEDIA_TYPE),
        "REQUEST_BODY_TOO_LARGE" => Some(StatusCode::PAYLOAD_TOO_LARGE),
        _ if error.kind == FailureKind::InvalidInput => Some(StatusCode::UNPROCESSABLE_ENTITY),
        _ => None,
    };
    // The shared failure() helper renders NotFound as plain text, but the
    // retained TS routes always return the JSON error envelope (including
    // ACCOUNT_FAMILY_NOT_FOUND); render that exact bytes locally.
    let mut response = if error.kind == FailureKind::NotFound {
        let mut response = private(
            Json(AccountAuthErrorResponse {
                error: AccountAuthError {
                    code: error.code.into(),
                    message: error.message.into(),
                },
            })
            .into_response(),
            None,
        );
        *response.status_mut() = StatusCode::NOT_FOUND;
        response
    } else {
        failure(error)
    };
    if let Some(status) = status {
        *response.status_mut() = status;
    }
    response
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account/iam/mfa/enroll",request_body=AccountMfaEnrollInput,responses((status=415,body=AccountAuthErrorResponse),(status=413,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse),(status=422,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=200,body=AccountMfaEnrollmentResponse),(status=403,body=AccountAuthErrorResponse),(status=429,body=AccountAuthErrorResponse))))]
async fn enroll(State(service): State<Arc<AccountSecurity>>, request: Request) -> Response {
    let result = async {
        let audience = audience(&service, &request, false, true)?;
        let proof = presented(request.headers(), &audience)?;
        let _: AccountMfaEnrollInput = json(request).await?;
        let enrollment = service.enroll(&proof, audience).await?;
        Ok::<_, BusinessError>(
            Json(AccountMfaEnrollmentResponse {
                data: AccountMfaEnrollment {
                    secret: enrollment.secret,
                    uri: enrollment.uri,
                },
            })
            .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(failed)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account/iam/mfa/verify",request_body=AccountMfaVerifyInput,responses((status=415,body=AccountAuthErrorResponse),(status=413,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=200,body=AccountMfaVerifiedResponse),(status=403,body=AccountAuthErrorResponse),(status=422,body=AccountAuthErrorResponse),(status=429,body=AccountAuthErrorResponse))))]
async fn verify(State(service): State<Arc<AccountSecurity>>, request: Request) -> Response {
    let result = async {
        let audience = audience(&service, &request, false, true)?;
        let proof = presented(request.headers(), &audience)?;
        let input: AccountMfaVerifyInput = json(request).await?;
        let result = service.verify(&proof, audience, input.code).await?;
        Ok::<_, BusinessError>(
            Json(AccountMfaVerifiedResponse {
                data: AccountMfaVerified {
                    verified_until: AccountRevision::new(result.verified_until)?,
                },
            })
            .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(failed)
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/api/v1/account/security",responses((status=503,body=AccountAuthErrorResponse),(status=422,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=200,body=AccountSecurityResponse),(status=401,body=AccountAuthErrorResponse))))]
async fn read(State(service): State<Arc<AccountSecurity>>, request: Request) -> Response {
    let result = async {
        let audience = audience(&service, &request, true, false)?;
        if request.uri().query().is_some_and(|q| !q.is_empty()) {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "ACCOUNT_SCOPE_NOT_ALLOWED",
                "Account security uses only your signed-in account.",
            ));
        }
        let proof = presented(request.headers(), &audience)?;
        drop(request);
        Ok::<_, BusinessError>(
            Json(AccountSecurityResponse {
                data: service.read(&proof).await?.try_into()?,
            })
            .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(failed)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account/security",request_body=AccountSecurityInput,responses((status=415,body=AccountAuthErrorResponse),(status=413,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse),(status=422,body=AccountAuthErrorResponse),(status=200,body=AccountSecurityRevokeResponse),(status=401,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse))))]
async fn revoke(State(service): State<Arc<AccountSecurity>>, request: Request) -> Response {
    let result = async {
        let audience = audience(&service, &request, true, true)?;
        let proof = presented(request.headers(), &audience)?;
        let key = one_header(request.headers(), "idempotency-key")?
            .unwrap_or_default()
            .to_owned();
        let input: AccountSecurityInput = json(request).await?;
        let result = service.revoke(&proof, input.into(), key).await?;
        let mut response = Json(AccountSecurityRevokeResponse {
            data: AccountSecurityRevoked {
                revoked: result.revoked,
                count: AccountRevision::new(
                    i64::try_from(result.count).map_err(|_| invalid("INVALID_SESSION_COUNT"))?,
                )?,
                reauthenticate: result.reauthenticate,
            },
        })
        .into_response();
        response.headers_mut().insert(
            header::REFERRER_POLICY,
            axum::http::HeaderValue::from_static("no-referrer"),
        );
        Ok::<_, BusinessError>(response)
    }
    .await;
    result.unwrap_or_else(failed)
}
#[cfg(feature = "contracts")]
pub fn security_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(OpenApi)]
    #[openapi(
        paths(enroll, verify, read, revoke),
        components(schemas(
            AccountRevision,
            AccountAuthError,
            AccountAuthErrorResponse,
            AccountMfaEnrollInput,
            AccountMfaVerifyInput,
            AccountMfaEnrollment,
            AccountMfaVerified,
            AccountMfaEnrollmentResponse,
            AccountMfaVerifiedResponse,
            AccountSecurityFamily,
            AccountSecuritySeed,
            AccountSecurityInput,
            AccountSecurityScope,
            AccountSecurityResponse,
            AccountSecurityRevoked,
            AccountSecurityRevokeResponse
        ))
    )]
    struct Api;
    Api::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::account_crypto::SystemAuthenticationSecrets;
    use crate::application::account_ports::AccountFuture;
    use crate::application::account_security::{AccountMfaRepository, AccountSecurityRepository};
    use crate::domain::account_auth::{AccountPolicy, HoldingOrigin};
    use crate::domain::account_mfa::{MfaEnrollment, MfaVerified};
    use crate::domain::account_security::{
        RevokeSecurity, RevokedSecurity, SecurityFamily, SecuritySeed,
    };
    use axum::http::HeaderMap;
    use std::sync::Mutex;
    use tower::ServiceExt;

    const ACCOUNT_HOST: &str = "account.example.test";
    const HOLDING_HOST: &str = "acme.example.test";
    type Reply<T> = Result<T, BusinessError>;

    fn clone_enrollment(reply: &Reply<MfaEnrollment>) -> Reply<MfaEnrollment> {
        reply
            .as_ref()
            .map(|e| MfaEnrollment {
                secret: e.secret.clone(),
                uri: e.uri.clone(),
            })
            .map_err(BusinessError::clone)
    }

    fn clone_verified(reply: &Reply<MfaVerified>) -> Reply<MfaVerified> {
        reply
            .as_ref()
            .map(|v| MfaVerified {
                verified_until: v.verified_until,
            })
            .map_err(BusinessError::clone)
    }

    fn clone_seed(reply: &Reply<SecuritySeed>) -> Reply<SecuritySeed> {
        reply
            .as_ref()
            .map(|s| SecuritySeed {
                account_key: s.account_key.clone(),
                revision: s.revision.clone(),
                mfa_enabled: s.mfa_enabled,
                mfa_fresh_until: s.mfa_fresh_until,
                families: s
                    .families
                    .iter()
                    .map(|f| SecurityFamily {
                        handle: f.handle.clone(),
                        current: f.current,
                        created_at: f.created_at,
                        expires_at: f.expires_at,
                        user_agent: f.user_agent.clone(),
                        audiences: f.audiences.clone(),
                    })
                    .collect(),
                legacy_sessions: s.legacy_sessions,
            })
            .map_err(BusinessError::clone)
    }

    fn clone_revoked(reply: &Reply<RevokedSecurity>) -> Reply<RevokedSecurity> {
        reply
            .as_ref()
            .map(|r| RevokedSecurity {
                revoked: r.revoked,
                count: r.count,
                reauthenticate: r.reauthenticate,
            })
            .map_err(BusinessError::clone)
    }

    struct StubMfa {
        enroll: Reply<MfaEnrollment>,
        verify: Reply<MfaVerified>,
        seen: Mutex<Vec<String>>,
    }
    impl AccountMfaRepository for StubMfa {
        fn enroll<'a>(
            &'a self,
            _proof: crate::application::account_ports::DeviceProof,
            audience: RequestAudience,
        ) -> AccountFuture<'a, MfaEnrollment> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("enroll:{audience:?}"));
            let reply = clone_enrollment(&self.enroll);
            Box::pin(async move { reply })
        }
        fn verify<'a>(
            &'a self,
            _proof: crate::application::account_ports::DeviceProof,
            audience: RequestAudience,
            code: String,
        ) -> AccountFuture<'a, MfaVerified> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("verify:{audience:?}:{code}"));
            let reply = clone_verified(&self.verify);
            Box::pin(async move { reply })
        }
    }

    struct StubRepo {
        read: Reply<SecuritySeed>,
        revoke: Reply<RevokedSecurity>,
        seen: Mutex<Vec<String>>,
        revoked: Mutex<Vec<(RevokeSecurity, String)>>,
    }
    impl AccountSecurityRepository for StubRepo {
        fn read<'a>(
            &'a self,
            proof: crate::application::account_ports::DeviceProof,
        ) -> AccountFuture<'a, SecuritySeed> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("read:active={}", proof.active.is_some()));
            let reply = clone_seed(&self.read);
            Box::pin(async move { reply })
        }
        fn revoke<'a>(
            &'a self,
            _proof: crate::application::account_ports::DeviceProof,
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
            let reply = clone_revoked(&self.revoke);
            Box::pin(async move { reply })
        }
    }

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: format!("https://{ACCOUNT_HOST}"),
            account_host: ACCOUNT_HOST.into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![HoldingOrigin {
                origin: format!("https://{HOLDING_HOST}"),
                audience: format!("holding:development:h001:{HOLDING_HOST}"),
                host: HOLDING_HOST.into(),
            }],
            products: vec![],
        }
    }

    fn service(mfa: Arc<StubMfa>, repo: Arc<StubRepo>) -> Arc<AccountSecurity> {
        Arc::new(
            AccountSecurity::new(policy(), mfa, repo, Arc::new(SystemAuthenticationSecrets))
                .expect("policy"),
        )
    }

    fn seed() -> SecuritySeed {
        SecuritySeed {
            account_key: "a".repeat(64),
            revision: "b".repeat(64),
            mfa_enabled: true,
            mfa_fresh_until: Some(1_800_000_300_000),
            families: vec![SecurityFamily {
                handle: "c".repeat(64),
                current: true,
                created_at: 1_800_000_000_000,
                expires_at: 1_800_043_200_000,
                user_agent: Some("UA".into()),
                audiences: vec![],
            }],
            legacy_sessions: 0,
        }
    }

    fn ok_stubs() -> (Arc<StubMfa>, Arc<StubRepo>) {
        (
            Arc::new(StubMfa {
                enroll: Ok(MfaEnrollment {
                    secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into(),
                    uri: "otpauth://totp/ERPX:user-1?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=ERPX&algorithm=SHA1&digits=6&period=30".into(),
                }),
                verify: Ok(MfaVerified {
                    verified_until: 1_800_000_300_000,
                }),
                seen: Mutex::new(Vec::new()),
            }),
            Arc::new(StubRepo {
                read: Ok(seed()),
                revoke: Ok(RevokedSecurity {
                    revoked: true,
                    count: 2,
                    reauthenticate: false,
                }),
                seen: Mutex::new(Vec::new()),
                revoked: Mutex::new(Vec::new()),
            }),
        )
    }

    fn request(
        method: &str,
        uri: &str,
        host: Option<&str>,
        origin: Option<&str>,
        body: &str,
        json_content: bool,
        idempotency: Option<&str>,
    ) -> Request {
        let mut builder = axum::http::Request::builder().method(method).uri(uri);
        if let Some(host) = host {
            builder = builder.header("host", host);
        }
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder = builder.header(
            "cookie",
            format!("__Secure-erpx-account.session_token={}", "a".repeat(64)),
        );
        if json_content {
            builder = builder.header("content-type", "application/json");
        }
        if let Some(key) = idempotency {
            builder = builder.header("idempotency-key", key);
        }
        builder
            .body(axum::body::Body::from(body.to_owned()))
            .expect("request")
    }

    async fn exchange(app: Router, req: Request) -> (StatusCode, HeaderMap, String) {
        let response = app.oneshot(req).await.expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_private(headers: &HeaderMap) {
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn account_security_read_exact_seed_bytes_and_headers() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa, repo.clone()));
        let (status, headers, body) = exchange(
            app,
            request(
                "GET",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/security"),
                Some(ACCOUNT_HOST),
                None,
                "",
                false,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_private(&headers);
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            body,
            format!(
                "{{\"data\":{{\"accountKey\":\"{}\",\"revision\":\"{}\",\"mfaEnabled\":true,\"mfaFreshUntil\":1800000300000,\"families\":[{{\"handle\":\"{}\",\"current\":true,\"createdAt\":1800000000000,\"expiresAt\":1800043200000,\"userAgent\":\"UA\",\"audiences\":[]}}],\"legacySessions\":0}}}}",
                "a".repeat(64),
                "b".repeat(64),
                "c".repeat(64)
            )
        );
        assert_eq!(
            repo.seen.lock().unwrap().as_slice(),
            &["read:active=true".to_owned()]
        );
    }

    #[tokio::test]
    async fn account_security_unknown_or_holding_host_is_exact_json_404() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa, repo));
        for host in ["elsewhere.example.test", HOLDING_HOST] {
            let (status, headers, body) = exchange(
                app.clone(),
                request(
                    "GET",
                    &format!("http://{host}/api/v1/account/security"),
                    Some(host),
                    None,
                    "",
                    false,
                    None,
                ),
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{host}");
            assert_private(&headers);
            assert_eq!(
                body, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
                "{host}"
            );
        }
    }

    #[tokio::test]
    async fn account_security_read_query_is_422_with_ts_message() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa, repo));
        let (status, _, body) = exchange(
            app,
            request(
                "GET",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/security?scope=all"),
                Some(ACCOUNT_HOST),
                None,
                "",
                false,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"ACCOUNT_SCOPE_NOT_ALLOWED","message":"Account security uses only your signed-in account."}}"#
        );
    }

    fn revoke_body(scope: &str, family: Option<&str>) -> String {
        let family = family
            .map(|f| format!(r#""family":"{f}","#))
            .unwrap_or_default();
        format!(
            "{{\"accountKey\":\"{}\",\"expectedRevision\":\"{}\",\"scope\":\"{scope}\",{family}\"reason\":\"Lost device\"}}",
            "a".repeat(64),
            "b".repeat(64)
        )
    }

    #[tokio::test]
    async fn account_security_revoke_exact_bytes_headers_and_recorded_input() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa, repo.clone()));
        let (status, headers, body) = exchange(
            app.clone(),
            request(
                "POST",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/security"),
                Some(ACCOUNT_HOST),
                Some(&format!("https://{ACCOUNT_HOST}")),
                &revoke_body("all", None),
                true,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_private(&headers);
        assert_eq!(
            body,
            r#"{"data":{"revoked":true,"count":2,"reauthenticate":false}}"#
        );
        {
            let revoked = repo.revoked.lock().unwrap();
            assert_eq!(revoked.len(), 1);
            assert_eq!(revoked[0].1, "key-12345");
            assert_eq!(revoked[0].0.scope, "all");
            assert_eq!(revoked[0].0.family, None);
            assert_eq!(revoked[0].0.reason, "Lost device");
        }
        let family = "c".repeat(64);
        let (status, _, body) = exchange(
            app,
            request(
                "POST",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/security"),
                Some(ACCOUNT_HOST),
                Some(&format!("https://{ACCOUNT_HOST}")),
                &revoke_body("family", Some(&family)),
                true,
                Some("key-67890"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"revoked":true,"count":2,"reauthenticate":false}}"#
        );
        let seen = repo.seen.lock().unwrap();
        assert!(
            seen.contains(&format!("revoke:family:{family}:Lost device")),
            "{seen:?}"
        );
    }

    #[tokio::test]
    async fn account_security_revoke_origin_key_and_json_guards() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa, repo));
        let uri = format!("http://{ACCOUNT_HOST}/api/v1/account/security");
        let good_origin = format!("https://{ACCOUNT_HOST}");
        // Missing Origin on the personal POST is forbidden (TS 403).
        let (status, _, body) = exchange(
            app.clone(),
            request(
                "POST",
                &uri,
                Some(ACCOUNT_HOST),
                None,
                &revoke_body("all", None),
                true,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use ERPX Account to manage your sign-ins."}}"#
        );
        // Foreign Origin is forbidden with the same TS security message.
        let (status, _, body) = exchange(
            app.clone(),
            request(
                "POST",
                &uri,
                Some(ACCOUNT_HOST),
                Some("https://evil.example.test"),
                &revoke_body("all", None),
                true,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("ORIGIN_FORBIDDEN"), "{body}");
        // Missing/invalid Idempotency-Key is 422 before any repository call.
        let (status, _, body) = exchange(
            app.clone(),
            request(
                "POST",
                &uri,
                Some(ACCOUNT_HOST),
                Some(&good_origin),
                &revoke_body("all", None),
                true,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Keep the original security request key when retrying."}}"#
        );
        // Wrong content type is 415; oversize and malformed JSON follow TS statuses.
        let (status, _, _) = exchange(
            app.clone(),
            request(
                "POST",
                &uri,
                Some(ACCOUNT_HOST),
                Some(&good_origin),
                &revoke_body("all", None),
                false,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let (status, _, _) = exchange(
            app.clone(),
            request(
                "POST",
                &uri,
                Some(ACCOUNT_HOST),
                Some(&good_origin),
                &"x".repeat(8193),
                true,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        let (status, _, _) = exchange(
            app,
            request(
                "POST",
                &uri,
                Some(ACCOUNT_HOST),
                Some(&good_origin),
                "{",
                true,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn account_security_family_not_found_is_exact_json_404() {
        let (mfa, mut_repo) = ok_stubs();
        let repo = Arc::new(StubRepo {
            read: clone_seed(&mut_repo.read),
            revoke: Err(BusinessError::new(
                FailureKind::NotFound,
                "ACCOUNT_FAMILY_NOT_FOUND",
                "This sign-in is no longer available.",
            )),
            seen: Mutex::new(Vec::new()),
            revoked: Mutex::new(Vec::new()),
        });
        let _ = &mut_repo;
        let app = account_security_router(service(mfa, repo));
        let (status, headers, body) = exchange(
            app,
            request(
                "POST",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/security"),
                Some(ACCOUNT_HOST),
                Some(&format!("https://{ACCOUNT_HOST}")),
                &revoke_body("family", Some(&"c".repeat(64))),
                true,
                Some("key-12345"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_private(&headers);
        assert_eq!(
            body,
            r#"{"error":{"code":"ACCOUNT_FAMILY_NOT_FOUND","message":"This sign-in is no longer available."}}"#
        );
    }

    #[tokio::test]
    async fn account_security_mfa_enroll_verify_exact_and_error_statuses() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa.clone(), repo));
        // Enroll succeeds with no Origin (TS sameOrigin only rejects a
        // supplied foreign Origin) and returns the exact enrollment bytes.
        let (status, headers, body) = exchange(
            app.clone(),
            request(
                "POST",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/iam/mfa/enroll"),
                Some(ACCOUNT_HOST),
                None,
                "{}",
                true,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_private(&headers);
        assert_eq!(
            body,
            r#"{"data":{"secret":"GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ","uri":"otpauth://totp/ERPX:user-1?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=ERPX&algorithm=SHA1&digits=6&period=30"}}"#
        );
        // A supplied foreign Origin is the TS MFA 403 with its exact message.
        let (status, _, body) = exchange(
            app.clone(),
            request(
                "POST",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/iam/mfa/enroll"),
                Some(ACCOUNT_HOST),
                Some("https://evil.example.test"),
                "{}",
                true,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the ERPX application to submit this request."}}"#
        );
        // Verify returns exact verifiedUntil bytes.
        let (status, _, body) = exchange(
            app.clone(),
            request(
                "POST",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/iam/mfa/verify"),
                Some(ACCOUNT_HOST),
                Some(&format!("https://{ACCOUNT_HOST}")),
                r#"{"code":"287082"}"#,
                true,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"data":{"verifiedUntil":1800000300000}}"#);
        assert!(
            mfa.seen
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("287082")),
            "{:?}",
            mfa.seen.lock().unwrap()
        );

        // Malformed code is 422, wrong code is 403, throttling is 429.
        for (reply, expected) in [
            (
                Err(BusinessError::invalid(
                    "MFA_INVALID",
                    "Enter a six-digit authenticator code.",
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "MFA_INVALID",
                    "The code is invalid or already used.",
                )),
                StatusCode::FORBIDDEN,
            ),
            (
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IAM_RATE_LIMIT",
                    "Too many attempts. Wait five minutes before trying again.",
                )),
                StatusCode::TOO_MANY_REQUESTS,
            ),
        ] {
            let (mfa, repo) = ok_stubs();
            let mfa = Arc::new(StubMfa {
                enroll: clone_enrollment(&mfa.enroll),
                verify: reply,
                seen: Mutex::new(Vec::new()),
            });
            let app = account_security_router(service(mfa, repo));
            let (status, _, _) = exchange(
                app,
                request(
                    "POST",
                    &format!("http://{ACCOUNT_HOST}/api/v1/account/iam/mfa/verify"),
                    Some(ACCOUNT_HOST),
                    Some(&format!("https://{ACCOUNT_HOST}")),
                    r#"{"code":"000000"}"#,
                    true,
                    None,
                ),
            )
            .await;
            assert_eq!(status, expected);
        }
    }

    #[tokio::test]
    async fn account_security_method_not_allowed_keeps_private_headers() {
        let (mfa, repo) = ok_stubs();
        let app = account_security_router(service(mfa, repo));
        let (status, headers, _) = exchange(
            app,
            request(
                "DELETE",
                &format!("http://{ACCOUNT_HOST}/api/v1/account/security"),
                Some(ACCOUNT_HOST),
                None,
                "",
                false,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        let allow = headers[header::ALLOW].to_str().unwrap();
        assert!(allow.contains("GET"), "{allow}");
        assert!(allow.contains("POST"), "{allow}");
        assert_private(&headers);
    }
}
