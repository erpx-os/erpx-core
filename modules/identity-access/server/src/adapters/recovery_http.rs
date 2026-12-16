use super::account_http::{failure, json, one_header, presented, private};
use crate::application::recovery::EmergencyAccess;
use crate::domain::account_auth::RequestAudience;
use crate::public::account_contracts::{AccountAuthError, AccountAuthErrorResponse};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::Arc;

/// Reviewed temporary Account access. Mounted beside the native Account
/// security router; the body never selects the actor.
pub fn recovery_router(service: Arc<EmergencyAccess>) -> Router {
    Router::new()
        .route("/api/v1/account/iam/emergency/active", get(active))
        .route("/api/v1/account/iam/emergency/activate", post(activate))
        .route("/api/v1/account/iam/emergency/revoke", post(revoke))
        .layer(axum::middleware::from_fn(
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
        .with_state(service)
}

fn failed(error: BusinessError) -> Response {
    let status = match error.code {
        "IDEMPOTENCY_CONFLICT" => Some(StatusCode::CONFLICT),
        _ if error.kind == FailureKind::InvalidInput => Some(StatusCode::UNPROCESSABLE_ENTITY),
        _ => None,
    };
    // The shared failure() helper renders NotFound as plain text, but the
    // retained TS routes always return the JSON error envelope (including
    // EMERGENCY_ACCESS_NOT_ACTIVE and NOT_FOUND); render those exact bytes
    // locally so the native recovery client can read code and message.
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

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retained TS `sameOrigin` rule: an absent Origin is allowed (non-browser
/// callers) on reads and writes alike; a present Origin must be the public
/// origin for this host on every emergency route.
fn require_origin(host: &str, origin: Option<&str>) -> Result<(), BusinessError> {
    if origin.is_some_and(|value| value != format!("https://{host}")) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the ERPX application to submit this request.",
        ));
    }
    Ok(())
}

/// Resolves the Account-only proof after the retained same-origin guard.
fn proof(
    service: &EmergencyAccess,
    headers: &HeaderMap,
) -> Result<crate::application::account_ports::DeviceProof, BusinessError> {
    let host = one_header(headers, "host")?.ok_or_else(not_found)?;
    require_origin(&host, one_header(headers, "origin")?)?;
    service.proof(&host, &presented(headers, &RequestAudience::Account)?)
}

fn data(value: Value) -> Response {
    Json(json!({ "data": value })).into_response()
}

async fn active(State(service): State<Arc<EmergencyAccess>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let proof = proof(&service, &headers)?;
        service.active(proof).await.map(data)
    }
    .await;
    result.unwrap_or_else(failed)
}

async fn activate(State(service): State<Arc<EmergencyAccess>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let proof = proof(&service, &headers)?;
        let key = one_header(&headers, "idempotency-key")?.unwrap_or_default();
        let body: Value = json(request).await?;
        service.activate(proof, &body, &key).await.map(data)
    }
    .await;
    result.unwrap_or_else(failed)
}

async fn revoke(State(service): State<Arc<EmergencyAccess>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let proof = proof(&service, &headers)?;
        let key = one_header(&headers, "idempotency-key")?.unwrap_or_default();
        let body: Value = json(request).await?;
        service.revoke(proof, &body, &key).await.map(data)
    }
    .await;
    result.unwrap_or_else(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::account_crypto::SystemAuthenticationSecrets;
    use crate::application::account_ports::{AccountFuture, DeviceProof};
    use crate::application::recovery::{
        ActiveRow, RecoveryCommands, RecoveryRegistry, RecoveryTarget,
    };
    use crate::domain::account_auth::{AccountPolicy, HoldingOrigin};
    use crate::domain::recovery::{RecoveryInput, idempotency_conflict, not_active};
    use axum::http::HeaderMap;
    use erpx_platform_shared_server::public::{Clock, TimestampMillis};
    use std::sync::Mutex;
    use tower::ServiceExt;

    const ACCOUNT_HOST: &str = "account.example.test";
    const HOLDING_HOST: &str = "acme.example.test";
    const BODY: &str = r#"{"companyId":"platform","reason":"Restore access while the administrator is unavailable."}"#;
    const ORIGIN_FORBIDDEN_BODY: &str = r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the ERPX application to submit this request."}}"#;

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Ok,
        NotActive,
        Conflict,
    }

    struct StubCommands {
        mode: Mode,
        seen: Mutex<Vec<String>>,
    }

    impl RecoveryCommands for StubCommands {
        fn activate<'a>(
            &'a self,
            proof: DeviceProof,
            _target: &'a RecoveryTarget,
            _input: &'a RecoveryInput,
            key: &'a str,
            _now: i64,
        ) -> AccountFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("activate:active={}:{key}", proof.active.is_some()));
            let reply = match self.mode {
                Mode::Ok => Ok(json!({
                    "expiresAt": 1_800_003_600_000_i64,
                    "message": "Emergency access activated for up to one hour."
                })),
                Mode::NotActive => Err(not_active()),
                Mode::Conflict => Err(idempotency_conflict()),
            };
            Box::pin(async move { reply })
        }

        fn revoke<'a>(
            &'a self,
            proof: DeviceProof,
            _target: &'a RecoveryTarget,
            _input: &'a RecoveryInput,
            key: &'a str,
            _now: i64,
        ) -> AccountFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("revoke:active={}:{key}", proof.active.is_some()));
            let reply = match self.mode {
                Mode::Ok => Ok(json!({
                    "revoked": true,
                    "message": "Temporary emergency access was revoked for this session."
                })),
                Mode::NotActive => Err(not_active()),
                Mode::Conflict => Err(idempotency_conflict()),
            };
            Box::pin(async move { reply })
        }

        fn active<'a>(
            &'a self,
            _proof: DeviceProof,
            _company_id: &'a str,
            _now: i64,
        ) -> AccountFuture<'a, Vec<ActiveRow>> {
            self.seen.lock().unwrap().push("active".to_owned());
            Box::pin(async move {
                Ok(vec![ActiveRow {
                    company_id: "platform".to_owned(),
                    reason: "Reviewed outage response drill".to_owned(),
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
                company_id: "platform".to_owned(),
                holding_slug: None,
                display_name: "Platform".to_owned(),
                commands: self.commands.clone(),
            }
        }

        fn holding(&self, slug: &str) -> Option<RecoveryTarget> {
            if slug == "acme" {
                Some(RecoveryTarget {
                    company_id: "platform".to_owned(),
                    holding_slug: Some("acme".to_owned()),
                    display_name: "Acme".to_owned(),
                    commands: self.commands.clone(),
                })
            } else {
                None
            }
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

    fn app(mode: Mode) -> (Router, Arc<StubCommands>) {
        let commands = Arc::new(StubCommands {
            mode,
            seen: Mutex::new(Vec::new()),
        });
        let service = Arc::new(EmergencyAccess::new(
            policy(),
            Arc::new(SystemAuthenticationSecrets),
            Arc::new(StubRegistry {
                commands: commands.clone(),
            }),
            Arc::new(FixedClock),
        ));
        (recovery_router(service), commands)
    }

    fn request(
        method: &str,
        path: &str,
        host: Option<&str>,
        origin: Option<&str>,
        body: &str,
        key: Option<&str>,
    ) -> Request {
        let mut builder = axum::http::Request::builder()
            .method(method)
            .uri(format!("http://{ACCOUNT_HOST}{path}"));
        if let Some(host) = host {
            builder = builder.header("host", host);
        }
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder = builder
            .header(
                "cookie",
                format!("__Secure-erpx-account.session_token={}", "a".repeat(64)),
            )
            .header("content-type", "application/json");
        if let Some(key) = key {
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

    const ACTIVE_BODY: &str = r#"{"data":{"access":[{"companyId":"platform","expiresAt":1800003600000,"holdingSlug":null,"reason":"Reviewed outage response drill","scopeLabel":"Platform administration"}],"unavailableScopes":[]}}"#;
    const ACTIVATED_BODY: &str = r#"{"data":{"expiresAt":1800003600000,"message":"Emergency access activated for up to one hour."}}"#;

    #[tokio::test]
    async fn retained_same_origin_applies_to_reads_and_writes() {
        let (router, commands) = app(Mode::Ok);
        let foreign = Some("https://evil.example.test");
        // A foreign Origin on the read is forbidden before the backend,
        // exactly like the retained TS sameOrigin guard.
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "GET",
                "/api/v1/account/iam/emergency/active",
                Some(ACCOUNT_HOST),
                foreign,
                "",
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body, ORIGIN_FORBIDDEN_BODY);
        assert!(commands.seen.lock().unwrap().is_empty());
        // A foreign Origin on the write is forbidden with the TS message.
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/activate",
                Some(ACCOUNT_HOST),
                foreign,
                BODY,
                Some("reviewed:activate-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body, ORIGIN_FORBIDDEN_BODY);
        assert!(commands.seen.lock().unwrap().is_empty());
        // An absent Origin is allowed on the write (non-browser callers).
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/activate",
                Some(ACCOUNT_HOST),
                None,
                BODY,
                Some("reviewed:activate-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, ACTIVATED_BODY);
        // An absent Origin is allowed on the read.
        let (status, headers, body) = exchange(
            router.clone(),
            request(
                "GET",
                "/api/v1/account/iam/emergency/active",
                Some(ACCOUNT_HOST),
                None,
                "",
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(body, ACTIVE_BODY);
        // The matching public origin is allowed on read and write.
        let good = Some("https://account.example.test");
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "GET",
                "/api/v1/account/iam/emergency/active",
                Some(ACCOUNT_HOST),
                good,
                "",
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, ACTIVE_BODY);
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/activate",
                Some(ACCOUNT_HOST),
                good,
                BODY,
                Some("reviewed:activate-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, ACTIVATED_BODY);
        assert_eq!(
            commands.seen.lock().unwrap().as_slice(),
            &[
                "activate:active=true:reviewed:activate-2026".to_owned(),
                "active".to_owned(),
                "active".to_owned(),
                "activate:active=true:reviewed:activate-2026".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn not_found_errors_keep_the_exact_json_envelope() {
        // EMERGENCY_ACCESS_NOT_ACTIVE from the owner port keeps its code
        // and message instead of degrading to plain text.
        let (router, _) = app(Mode::NotActive);
        let (status, headers, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/revoke",
                Some(ACCOUNT_HOST),
                Some("https://account.example.test"),
                BODY,
                Some("reviewed:revoke-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            body,
            r#"{"error":{"code":"EMERGENCY_ACCESS_NOT_ACTIVE","message":"No active temporary access exists for this session and workspace."}}"#
        );
        // A Holding host is not the Account surface: the same NOT_FOUND
        // envelope, never plain text.
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/activate",
                Some(HOLDING_HOST),
                Some("https://acme.example.test"),
                BODY,
                Some("reviewed:activate-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        // A missing Host header takes the same NOT_FOUND envelope.
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "GET",
                "/api/v1/account/iam/emergency/active",
                None,
                None,
                "",
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
    }

    #[tokio::test]
    async fn conflict_and_validation_statuses_stay_exact() {
        let (router, _) = app(Mode::Conflict);
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/activate",
                Some(ACCOUNT_HOST),
                Some("https://account.example.test"),
                BODY,
                Some("reviewed:activate-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            body,
            r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This request key was already used for a different emergency access action."}}"#
        );
        let (router, _) = app(Mode::Ok);
        let (status, _, body) = exchange(
            router.clone(),
            request(
                "POST",
                "/api/v1/account/iam/emergency/activate",
                Some(ACCOUNT_HOST),
                Some("https://account.example.test"),
                r#"{"companyId":"platform","reason":"short"}"#,
                Some("reviewed:activate-2026"),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Describe the reviewed emergency reason."}}"#
        );
    }
}
