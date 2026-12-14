use crate::{
    adapters::account_http::{
        ACCOUNT_COOKIE, DEVICE_COOKIE, SAVED_PREFIX, SignInSurface, central, clear_cookie, cookie,
        cors_response, failure, invalid, json, one_header, presented, private, sign_in_response,
    },
    application::account_auth::AccountAuthentication,
    domain::account_auth::RequestAudience,
    public::{account_contracts::*, account_device_http::DeviceAccountsResponse},
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

pub(crate) fn device_accounts_router(service: Arc<AccountAuthentication>) -> Router {
    Router::new()
        .route(
            "/api/v1/account/device-accounts",
            get(devices).delete(remove).options(preflight),
        )
        .route(
            "/api/v1/account/device-accounts/initialize",
            post(initialize).options(preflight),
        )
        .route(
            "/api/v1/account/device-accounts/active",
            post(select).options(preflight),
        )
        .route(
            "/api/v1/account/device-accounts/sign-in",
            post(device_sign_in).options(preflight),
        )
        .layer(axum::middleware::from_fn_with_state(
            service.clone(),
            cors_response,
        ))
        .with_state(service)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account/device-accounts/sign-in",request_body=EmailSignInInput,responses((status=200,body=DeviceAccountsResponse),(status=400,body=AccountAuthErrorResponse),(status=401,body=AccountAuthErrorResponse),(status=403,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse),(status=503,body=AccountAuthErrorResponse))))]
async fn device_sign_in(
    State(service): State<Arc<AccountAuthentication>>,
    request: Request,
) -> Response {
    sign_in_response(service, request, SignInSurface::Device).await
}

#[cfg_attr(feature="contracts",utoipa::path(get,path="/api/v1/account/device-accounts",responses((status=200,body=DeviceAccountsResponse),(status=403,body=AccountAuthErrorResponse))))]
async fn devices(State(service): State<Arc<AccountAuthentication>>, request: Request) -> Response {
    let headers = request.into_parts().0.headers;
    let result = async {
        let origin = central(&service, &headers, false, false)?;
        let proof = presented(&headers, &RequestAudience::Account)?;
        let devices = DeviceAccountsDto::try_from(service.devices(&proof).await?)?;
        Ok::<_, BusinessError>(private(
            Json(DeviceAccountsResponse { data: devices }).into_response(),
            origin.as_deref(),
        ))
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account/device-accounts/initialize",request_body=DeviceInitializeInput,responses((status=200,body=DeviceAccountsResponse),(status=403,body=AccountAuthErrorResponse))))]
async fn initialize(
    State(service): State<Arc<AccountAuthentication>>,
    request: Request,
) -> Response {
    let result = async {
        let origin = central(&service, request.headers(), true, false)?;
        let proof = presented(request.headers(), &RequestAudience::Account)?;
        let input: DeviceInitializeInput = json(request).await?;
        let initialized = service
            .initialize(&proof, input.revision.map(AccountRevision::get))
            .await?;
        let mut response = Json(DeviceAccountsResponse {
            data: DeviceAccountsDto::try_from(initialized.devices)?,
        })
        .into_response();
        if let Some(secret) = initialized.browser_secret {
            cookie(&mut response, DEVICE_COOKIE, secret.expose(), true);
        }
        Ok::<_, BusinessError>(private(response, origin.as_deref()))
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(post,path="/api/v1/account/device-accounts/active",request_body=DeviceSelectionInput,responses((status=200,body=DeviceAccountsResponse),(status=403,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse))))]
async fn select(State(service): State<Arc<AccountAuthentication>>, request: Request) -> Response {
    let result = async {
        let origin = central(&service, request.headers(), true, false)?;
        let proof = presented(request.headers(), &RequestAudience::Account)?;
        let input: DeviceSelectionInput = json(request).await?;
        let selected = service
            .select(&proof, input.handle, input.revision.get())
            .await?;
        let mut response = Json(DeviceAccountsResponse {
            data: DeviceAccountsDto::try_from(selected.devices)?,
        })
        .into_response();
        cookie(
            &mut response,
            ACCOUNT_COOKIE,
            selected.session_secret.expose(),
            true,
        );
        Ok::<_, BusinessError>(private(response, origin.as_deref()))
    }
    .await;
    result.unwrap_or_else(failure)
}
#[cfg_attr(feature="contracts",utoipa::path(delete,path="/api/v1/account/device-accounts",request_body=DeviceSelectionInput,responses((status=200,body=DeviceAccountsResponse),(status=403,body=AccountAuthErrorResponse),(status=409,body=AccountAuthErrorResponse))))]
async fn remove(State(service): State<Arc<AccountAuthentication>>, request: Request) -> Response {
    let result = async {
        let origin = central(&service, request.headers(), true, false)?;
        let proof = presented(request.headers(), &RequestAudience::Account)?;
        let input: DeviceSelectionInput = json(request).await?;
        let handle = input.handle.clone();
        let before = service.devices(&proof).await?;
        // Retained oracle (`deviceSessionSelected(..., false)`): no device
        // row resolves as selected, so an absent device determination
        // (empty, uninitialized snapshot) counts the removed account as
        // active when the presented active cookie is its own saved token.
        // A resolved snapshot governs through its `current` flags instead.
        let absent_device = !before.initialized && before.accounts.is_empty();
        let presented_active = proof.active.as_ref().is_some_and(|active| {
            proof.saved.iter().any(|(saved_handle, secret)| {
                saved_handle == &handle && secret.expose() == active.expose()
            })
        });
        let was_active = before.revision == input.revision.get()
            && (before
                .accounts
                .iter()
                .any(|account| account.handle == handle && account.current)
                || (absent_device && presented_active));
        let removed = service
            .remove(&proof, input.handle, input.revision.get())
            .await?;
        let mut response = Json(DeviceAccountsResponse {
            data: DeviceAccountsDto::try_from(removed)?,
        })
        .into_response();
        clear_cookie(&mut response, &format!("{SAVED_PREFIX}{handle}"));
        if was_active {
            clear_cookie(&mut response, ACCOUNT_COOKIE);
        }
        Ok::<_, BusinessError>(private(response, origin.as_deref()))
    }
    .await;
    result.unwrap_or_else(failure)
}
async fn preflight(
    State(service): State<Arc<AccountAuthentication>>,
    request: Request,
) -> Response {
    let headers = request.into_parts().0.headers;
    let result = async {
        let origin = central(&service, &headers, true, false)?;
        let method = one_header(&headers, "access-control-request-method")?
            .ok_or_else(|| invalid("INVALID_PREFLIGHT"))?;
        if !["GET", "POST", "DELETE"].contains(&method) {
            return Err(invalid("INVALID_PREFLIGHT"));
        }
        if one_header(&headers, "access-control-request-headers")?.is_some_and(|headers| {
            headers
                .split(',')
                .map(str::trim)
                .any(|name| !name.eq_ignore_ascii_case("content-type"))
        }) {
            return Err(invalid("INVALID_PREFLIGHT"));
        }
        let mut response = private(StatusCode::NO_CONTENT.into_response(), origin.as_deref());
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
        );
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Content-Type"),
        );
        response.headers_mut().insert(
            header::ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static("600"),
        );
        Ok::<_, BusinessError>(response)
    }
    .await;
    result.unwrap_or_else(failure)
}

#[cfg(feature = "contracts")]
pub(crate) fn device_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(OpenApi)]
    #[openapi(
        paths(devices, initialize, select, remove, device_sign_in),
        components(schemas(
            DeviceAccountsResponse,
            DeviceAccountsDto,
            DeviceAccountDto,
            DeviceSelectionInput,
            DeviceInitializeInput,
            EmailSignInInput,
            AccountRevision,
            AccountAuthErrorResponse,
            AccountAuthError
        ))
    )]
    struct DeviceApi;
    DeviceApi::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adapters::account_crypto::SystemAuthenticationSecrets,
        application::account_ports::{
            AccountFuture, AccountRepository, CompleteSignIn, CompletedSignIn, DeviceProof,
            DeviceSelection, PasswordHashing, ReserveSignIn, SelectedDevice, SignInReservation,
        },
        domain::account_auth::{
            AccountPolicy, AccountSession, DeviceAccount, DeviceAccounts, HoldingOrigin, Password,
            PasswordHash,
        },
    };
    use axum::{
        body::{Body, to_bytes},
        http::{HeaderMap, Request},
    };
    use erpx_platform_shared_server::public::{Clock, TimestampMillis};
    use tower::ServiceExt;

    const ACCOUNT_ORIGIN: &str = "https://account.example.test";
    const ACME_ORIGIN: &str = "https://acme.example.test";
    const HOST: &str = "account.example.test";
    const HANDLE: &str = "11111111-1111-4111-8111-111111111111";
    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    struct ParityPasswords;
    impl PasswordHashing for ParityPasswords {
        fn hash(&self, _: Password) -> AccountFuture<'_, PasswordHash> {
            Box::pin(async { panic!("hashing is not part of the device HTTP contract") })
        }
        fn verify(&self, _: Password, _: Option<PasswordHash>) -> AccountFuture<'_, bool> {
            Box::pin(async { panic!("verification is not part of the device HTTP contract") })
        }
    }

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_800_000_000_000)
        }
    }

    #[derive(Clone)]
    struct ParityRepository {
        listed: DeviceAccounts,
        initialized: DeviceAccounts,
        removed: DeviceAccounts,
    }
    impl ParityRepository {
        fn account(current: bool) -> DeviceAccount {
            DeviceAccount {
                handle: HANDLE.into(),
                name: "Alice Example".into(),
                email: "a@example.test".into(),
                image: None,
                current,
            }
        }
        fn listed() -> DeviceAccounts {
            DeviceAccounts {
                initialized: true,
                revision: 1,
                maximum: 5,
                accounts: vec![Self::account(true)],
            }
        }
        fn empty(initialized: bool, revision: i64) -> DeviceAccounts {
            DeviceAccounts {
                initialized,
                revision,
                maximum: 5,
                accounts: Vec::new(),
            }
        }
    }
    impl AccountRepository for ParityRepository {
        fn reserve_sign_in(&self, _: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
            Box::pin(async { panic!("sign-in reservation is not part of this contract") })
        }
        fn complete_sign_in(&self, _: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
            Box::pin(async { panic!("sign-in completion is not part of this contract") })
        }
        fn release_sign_in(&self, _: SignInReservation) -> AccountFuture<'_, ()> {
            Box::pin(async { panic!("sign-in release is not part of this contract") })
        }
        fn session(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<AccountSession>> {
            Box::pin(async { panic!("session reads are not part of this contract") })
        }
        fn devices(&self, _: DeviceProof, _: i64) -> AccountFuture<'_, DeviceAccounts> {
            let listed = self.listed.clone();
            Box::pin(async move { Ok(listed) })
        }
        fn initialize_device(
            &self,
            _: DeviceProof,
            _: crate::domain::account_auth::SecretDigest,
            _: Option<i64>,
            _: i64,
        ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
            let initialized = self.initialized.clone();
            Box::pin(async move { Ok((initialized, true)) })
        }
        fn select_device(&self, input: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
            let digest = input
                .proof
                .saved
                .iter()
                .find(|(handle, _)| handle == &input.handle)
                .map(|(_, digest)| digest.clone())
                .expect("the saved proof digest is echoed as the selected device digest");
            let mut devices = self.listed.clone();
            devices.revision = input.expected_revision + 1;
            Box::pin(async move {
                Ok(SelectedDevice {
                    devices,
                    session_digest: digest,
                })
            })
        }
        fn remove_device(&self, _: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
            let removed = self.removed.clone();
            Box::pin(async move { Ok(removed) })
        }
        fn sign_out(&self, _: DeviceProof, _: RequestAudience, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { panic!("sign-out is not part of this contract") })
        }
        fn list_sessions(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Vec<crate::domain::account_auth::ListedSession>> {
            Box::pin(async { panic!("list-sessions is not part of this contract") })
        }
        fn update_user(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: crate::domain::account_auth::UserProfileUpdate,
            _: i64,
        ) -> AccountFuture<'_, crate::domain::account_auth::AccountUser> {
            Box::pin(async { panic!("update-user is not part of this contract") })
        }
    }

    fn router(repository: ParityRepository) -> Router {
        let service = AccountAuthentication::new(
            AccountPolicy {
                account_origin: ACCOUNT_ORIGIN.into(),
                account_host: HOST.into(),
                environment: "development".into(),
                require_email_verification: true,
                holdings: vec![HoldingOrigin {
                    origin: ACME_ORIGIN.into(),
                    host: "acme.example.test".into(),
                    audience: "holding:development:h001:acme.example.test".into(),
                }],
                products: Vec::new(),
            },
            Arc::new(repository),
            Arc::new(ParityPasswords),
            Arc::new(SystemAuthenticationSecrets),
            Arc::new(FixedClock),
        )
        .unwrap();
        device_accounts_router(Arc::new(service))
    }

    fn default_router() -> Router {
        router(ParityRepository {
            listed: DeviceAccounts::empty(),
            initialized: ParityRepository::listed(),
            removed: ParityRepository::empty(true, 2),
        })
    }

    async fn send(router: &Router, request: Request<Body>) -> (StatusCode, String, HeaderMap) {
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 32 * 1024).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap(), headers)
    }

    fn request(method: &str, path: &str) -> axum::http::request::Builder {
        Request::builder()
            .method(method)
            .uri(path)
            .header("host", HOST)
    }

    fn cookies(headers: &HeaderMap) -> Vec<String> {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect()
    }

    // Retained TS (native-session-server.test.ts) pins the drawer preflight at
    // 204 with the exact Holding origin echoed and credentials allowed. The
    // native owner additionally declares the closed method/header transport.
    #[tokio::test]
    async fn account_device_preflight_exact_wire_contract() {
        let router = default_router();
        let (status, body, headers) = send(
            &router,
            request("OPTIONS", "/api/v1/account/device-accounts")
                .header("origin", ACME_ORIGIN)
                .header("access-control-request-method", "DELETE")
                .header("access-control-request-headers", "content-type")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(body, "");
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], ACME_ORIGIN);
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_CREDENTIALS], "true");
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_METHODS],
            "GET, POST, DELETE, OPTIONS"
        );
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_HEADERS],
            "Content-Type"
        );
        assert_eq!(headers[header::ACCESS_CONTROL_MAX_AGE], "600");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::VARY], "Origin, Cookie");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert!(!headers.contains_key(header::SET_COOKIE));
    }

    #[tokio::test]
    async fn account_device_preflight_rejects_undeclared_transport_exact_bytes() {
        let router = default_router();
        let expected = "{\"error\":{\"code\":\"INVALID_PREFLIGHT\",\
            \"message\":\"The Account request is invalid.\"}}";
        for (method, requested_headers) in [
            (Some("PUT"), Some("content-type")),
            (Some("POST"), Some("Authorization")),
            (None, None),
        ] {
            let mut builder = request("OPTIONS", "/api/v1/account/device-accounts/active")
                .header("origin", ACME_ORIGIN);
            if let Some(method) = method {
                builder = builder.header("access-control-request-method", method);
            }
            if let Some(requested_headers) = requested_headers {
                builder = builder.header("access-control-request-headers", requested_headers);
            }
            let (status, body, headers) = send(&router, builder.body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body, expected);
            assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], ACME_ORIGIN);
            assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_HEADERS));
            assert!(!headers.contains_key(header::SET_COOKIE));
        }
    }

    #[tokio::test]
    async fn account_device_foreign_origin_is_forbidden_exact_bytes() {
        let router = default_router();
        let expected = "{\"error\":{\"code\":\"INVALID_ORIGIN\",\
            \"message\":\"Open Account from an approved origin.\"}}";
        let (status, body, headers) = send(
            &router,
            request("OPTIONS", "/api/v1/account/device-accounts")
                .header("origin", "https://foreign.example.test")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body, expected);
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));

        let (status, body, headers) = send(
            &router,
            request("GET", "/api/v1/account/device-accounts")
                .header("origin", "https://foreign.example.test")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body, expected);
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }

    // The retained facade envelope is exactly `{data:{initialized,revision,
    // maximum,accounts}}` (postgres parity suite, anonymous discovery case).
    #[tokio::test]
    async fn account_device_discovery_exact_bytes_and_authority() {
        let router = default_router();
        let (status, body, headers) = send(
            &router,
            request("GET", "/api/v1/account/device-accounts")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"data\":{\"initialized\":false,\"revision\":0,\"maximum\":5,\"accounts\":[]}}"
        );
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::VARY], "Origin, Cookie");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
        assert!(!headers.contains_key(header::SET_COOKIE));

        let (status, body, headers) = send(
            &router,
            request("GET", "/api/v1/account/device-accounts")
                .header("origin", ACME_ORIGIN)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], ACME_ORIGIN);
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_CREDENTIALS], "true");
        assert!(body.starts_with("{\"data\":"));

        let (status, body, headers) = send(
            &router,
            Request::builder()
                .method("GET")
                .uri("/api/v1/account/device-accounts")
                .header("host", "unrelated.example.test")
                .header("origin", ACME_ORIGIN)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "Not found.");
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }

    #[tokio::test]
    async fn account_device_initialize_exact_bytes_and_device_cookie() {
        let router = default_router();
        let (status, body, headers) = send(
            &router,
            request("POST", "/api/v1/account/device-accounts/initialize")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"data\":{\"initialized\":true,\"revision\":1,\"maximum\":5,\"accounts\":[\
             {\"handle\":\"11111111-1111-4111-8111-111111111111\",\
             \"name\":\"Alice Example\",\"email\":\"a@example.test\",\"image\":null,\
             \"current\":true}]}}"
        );
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], ACME_ORIGIN);
        let cookies = cookies(&headers);
        assert_eq!(cookies.len(), 1);
        let cookie = &cookies[0];
        assert!(cookie.starts_with("__Host-erpx-device="), "{cookie}");
        assert!(
            cookie.ends_with("; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=43200"),
            "{cookie}"
        );
        let secret = cookie
            .strip_prefix("__Host-erpx-device=")
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        assert_eq!(secret.len(), 64);
        assert!(secret.bytes().all(|byte| byte.is_ascii_hexdigit()));

        let (status, body, _) = send(
            &router,
            request("POST", "/api/v1/account/device-accounts/initialize")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .body(Body::from("{\"revision\":0,\"role\":\"holding_owner\"}"))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"INVALID_REQUEST_BODY\",\
             \"message\":\"The Account request is invalid.\"}}"
        );
    }

    #[tokio::test]
    async fn account_device_select_exact_bytes_and_account_cookie() {
        let router = router(ParityRepository {
            listed: ParityRepository::listed(),
            initialized: ParityRepository::listed(),
            removed: ParityRepository::empty(true, 2),
        });
        let (status, body, headers) = send(
            &router,
            request("POST", "/api/v1/account/device-accounts/active")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .header(
                    "cookie",
                    format!("__Secure-erpx-account.session_token_multi-{HANDLE}={TOKEN}"),
                )
                .body(Body::from(format!(
                    "{{\"handle\":\"{HANDLE}\",\"revision\":1}}"
                )))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"data\":{\"initialized\":true,\"revision\":2,\"maximum\":5,\"accounts\":[\
             {\"handle\":\"11111111-1111-4111-8111-111111111111\",\
             \"name\":\"Alice Example\",\"email\":\"a@example.test\",\"image\":null,\
             \"current\":true}]}}"
        );
        assert_eq!(
            cookies(&headers),
            vec![format!(
                "__Secure-erpx-account.session_token={TOKEN}; \
                 Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=43200"
            )]
        );
    }

    #[tokio::test]
    async fn account_device_remove_clears_cookies_exactly() {
        let cookie = format!(
            "__Secure-erpx-account.session_token={TOKEN}; \
             __Secure-erpx-account.session_token_multi-{HANDLE}={TOKEN}"
        );
        let body_input = format!("{{\"handle\":\"{HANDLE}\",\"revision\":1}}");

        let active_router = router(ParityRepository {
            listed: ParityRepository::listed(),
            initialized: ParityRepository::listed(),
            removed: ParityRepository::empty(true, 2),
        });
        let (status, body, headers) = send(
            &active_router,
            request("DELETE", "/api/v1/account/device-accounts")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(body_input.clone()))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"data\":{\"initialized\":true,\"revision\":2,\"maximum\":5,\"accounts\":[]}}"
        );
        assert_eq!(
            cookies(&headers),
            vec![
                format!(
                    "__Secure-erpx-account.session_token_multi-{HANDLE}=; \
                     Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
                ),
                "__Secure-erpx-account.session_token=; \
                 Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
                    .to_owned(),
            ]
        );

        let mut inactive = ParityRepository::listed();
        inactive.accounts[0].current = false;
        let inactive_router = router(ParityRepository {
            listed: inactive,
            initialized: ParityRepository::listed(),
            removed: ParityRepository::empty(true, 2),
        });
        let (status, _, headers) = send(
            &inactive_router,
            request("DELETE", "/api/v1/account/device-accounts")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(body_input))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            cookies(&headers),
            vec![format!(
                "__Secure-erpx-account.session_token_multi-{HANDLE}=; \
                 Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
            )]
        );
    }

    // Retained oracle (`deviceSessionSelected(..., false)` in
    // product-sso-store): no device row resolves as selected. At this HTTP
    // layer an absent device determination (empty, uninitialized snapshot)
    // therefore clears the Account cookie when the presented active cookie
    // is the removed account's own saved token.
    #[tokio::test]
    async fn account_device_remove_absent_device_row_clears_active_cookie() {
        let absent_router = router(ParityRepository {
            listed: DeviceAccounts::empty(),
            initialized: ParityRepository::listed(),
            removed: ParityRepository::empty(true, 2),
        });
        let cookie = format!(
            "__Secure-erpx-account.session_token={TOKEN}; \
             __Secure-erpx-account.session_token_multi-{HANDLE}={TOKEN}"
        );
        let (status, body, headers) = send(
            &absent_router,
            request("DELETE", "/api/v1/account/device-accounts")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .header("cookie", &cookie)
                .body(Body::from(format!(
                    "{{\"handle\":\"{HANDLE}\",\"revision\":0}}"
                )))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"data\":{\"initialized\":true,\"revision\":2,\"maximum\":5,\"accounts\":[]}}"
        );
        assert_eq!(
            cookies(&headers),
            vec![
                format!(
                    "__Secure-erpx-account.session_token_multi-{HANDLE}=; \
                     Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
                ),
                "__Secure-erpx-account.session_token=; \
                 Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
                    .to_owned(),
            ]
        );

        // Absent device row must not sign out a different presented active
        // account when the removed handle is inactive.
        let other_active = "b".repeat(64);
        let inactive_cookie = format!(
            "__Secure-erpx-account.session_token={other_active}; \
             __Secure-erpx-account.session_token_multi-{HANDLE}={TOKEN}"
        );
        let (status, _, headers) = send(
            &absent_router,
            request("DELETE", "/api/v1/account/device-accounts")
                .header("origin", ACME_ORIGIN)
                .header("content-type", "application/json")
                .header("cookie", &inactive_cookie)
                .body(Body::from(format!(
                    "{{\"handle\":\"{HANDLE}\",\"revision\":0}}"
                )))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            cookies(&headers),
            vec![format!(
                "__Secure-erpx-account.session_token_multi-{HANDLE}=; \
                 Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0"
            )]
        );
    }
}
