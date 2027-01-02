use crate::{
    adapters::account_http::{
        ACCOUNT_COOKIE, DEVICE_COOKIE, SAVED_PREFIX, SignInSurface, central, clear_cookie, cookie,
        cors_response, failure, invalid, json, one_header, presented, private, sign_in_response,
    },
    application::account_auth::AccountAuthentication,
    domain::account_auth::{AccountPolicy, RequestAudience},
    domain::account_sso::SsoReturnPath,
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
        .route("/account/device-return", get(device_return))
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
const DEVICE_RETURN_APPS: &[&str] = &[
    "apps",
    "admin",
    "pos",
    "pms",
    "finance",
    "people",
    "sales",
    "supply",
    "assets",
    "projects",
    "recruit",
    "learn",
    "support",
    "service",
    "legal",
    "manufacturing",
];
const DEVICE_RETURN_HOLDINGS: &[(&str, &str)] = &[
    ("acme", "h001"),
    ("northstar", "h002"),
    ("erpx", "h003"),
    ("ezze", "h004"),
];

fn device_return_target(value: &str) -> Option<(String, String, Option<String>)> {
    if value.len() > 4096 || !value.starts_with("/account/device-return?") {
        return None;
    }
    let url = url::Url::parse(&format!("https://account.invalid{value}")).ok()?;
    if url.path() != "/account/device-return" || url.fragment().is_some() {
        return None;
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if pairs
        .iter()
        .any(|(key, _)| !matches!(key.as_str(), "app" | "next" | "holding"))
    {
        return None;
    }
    let count = |name: &str| pairs.iter().filter(|(key, _)| key == name).count();
    let one = |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    if count("app") != 1 || count("next") > 1 || count("holding") > 1 {
        return None;
    }
    let app = one("app")?;
    if !DEVICE_RETURN_APPS.contains(&app.as_str()) {
        return None;
    }
    let holding = one("holding");
    if let Some(slug) = &holding
        && !DEVICE_RETURN_HOLDINGS
            .iter()
            .any(|(known, _)| known == slug)
    {
        return None;
    }
    let next = SsoReturnPath::sanitize(one("next").as_deref())
        .as_str()
        .to_owned();
    Some((app, next, holding))
}

fn device_return_query(app: &str, next: &str, holding: Option<&str>) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("app", app);
    query.append_pair("next", next);
    if let Some(slug) = holding {
        query.append_pair("holding", slug);
    }
    query.finish()
}

fn device_return_holding_origin(policy: &AccountPolicy, slug: &str) -> Option<String> {
    let id = DEVICE_RETURN_HOLDINGS
        .iter()
        .find(|(known, _)| *known == slug)
        .map(|(_, id)| *id)?;
    policy
        .holdings
        .iter()
        .find(|holding| {
            let parts: Vec<&str> = holding.audience.splitn(4, ':').collect();
            parts.len() == 4
                && parts[0] == "holding"
                && parts[1] == policy.environment
                && parts[2] == id
                && parts[3] == holding.host
        })
        .map(|holding| holding.origin.clone())
}

fn device_return_response(status: StatusCode, body: &'static str) -> Response {
    if body.is_empty() {
        private(status.into_response(), None)
    } else {
        private((status, body).into_response(), None)
    }
}

fn device_return_redirect(origin: &str, path: &str, pairs: &[(&str, &str)]) -> Option<Response> {
    let mut url = url::Url::parse(origin).ok()?;
    url.set_path(path);
    url.query_pairs_mut()
        .clear()
        .extend_pairs(pairs.iter().copied());
    let mut response = StatusCode::SEE_OTHER.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_str(url.as_str()).ok()?);
    Some(private(response, None))
}

#[cfg_attr(feature="contracts",utoipa::path(get,path="/account/device-return",params(("app"=String,Query,description="Closed product key"),("next"=Option<String>,Query,description="Cleaned product-relative return"),("holding"=Option<String>,Query,description="Configured Holding slug")),responses((status=303,description="Account login or exact product/Holding SSO start redirect"),(status=400,description="Invalid account return"),(status=404))))]
async fn device_return(
    State(service): State<Arc<AccountAuthentication>>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    let host = one_header(&parts.headers, "host").ok().flatten();
    if host.as_deref() != Some(service.policy.account_host.as_str()) {
        return device_return_response(StatusCode::NOT_FOUND, "");
    }
    let Some(target) = parts
        .uri
        .path_and_query()
        .and_then(|value| device_return_target(value.as_str()))
    else {
        return device_return_response(StatusCode::BAD_REQUEST, "Invalid account return");
    };
    let (app, next, holding) = target;
    let signed_in = match presented(&parts.headers, &RequestAudience::Account) {
        Ok(proof) => match service.session(&proof, RequestAudience::Account).await {
            Ok(session) => session.is_some(),
            Err(error) => return failure(error),
        },
        Err(_) => false,
    };
    if !signed_in {
        let target = format!(
            "/account/device-return?{}",
            device_return_query(&app, &next, holding.as_deref())
        );
        return device_return_redirect(
            &service.policy.account_origin,
            "/login",
            &[("next", &target)],
        )
        .unwrap_or_else(|| device_return_response(StatusCode::NOT_FOUND, ""));
    }
    let continuing = format!(
        "/account/continue?{}",
        device_return_query(&app, &next, None)
    );
    let origin = match holding.as_deref() {
        Some(slug) => device_return_holding_origin(&service.policy, slug),
        None => service
            .policy
            .products
            .iter()
            .find(|product| product.audience == app)
            .map(|product| product.origin.clone()),
    };
    let Some(origin) = origin else {
        return device_return_response(StatusCode::NOT_FOUND, "");
    };
    device_return_redirect(&origin, "/sso/start", &[("next", &continuing)])
        .unwrap_or_else(|| device_return_response(StatusCode::NOT_FOUND, ""))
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
        paths(devices, initialize, select, remove, device_sign_in, device_return),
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
            AccountPolicy, AccountSession, AccountUser, DeviceAccount, DeviceAccounts,
            HoldingOrigin, Password, PasswordHash, ProductOrigin,
        },
    };
    use axum::{
        body::{Body, to_bytes},
        http::{HeaderMap, Request},
    };
    use erpx_platform_shared_server::public::{Clock, HoldingId, TimestampMillis};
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
        session: Option<AccountSession>,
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
            let session = self.session.clone();
            Box::pin(async move { Ok(session) })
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
        router_with(repository, Vec::new())
    }

    fn router_with(repository: ParityRepository, products: Vec<ProductOrigin>) -> Router {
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
                products,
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
            session: None,
        })
    }

    fn signed_session() -> AccountSession {
        AccountSession {
            id: "session-1".into(),
            user: AccountUser {
                id: "user-1".into(),
                name: "Alice Example".into(),
                email: "a@example.test".into(),
                email_verified: true,
                image: None,
            },
            authenticated_at: 1_700_000_000_000,
            expires_at: 1_800_000_000_000,
        }
    }

    fn return_router(session: Option<AccountSession>, products: Vec<ProductOrigin>) -> Router {
        router_with(
            ParityRepository {
                listed: DeviceAccounts::empty(),
                initialized: ParityRepository::listed(),
                removed: ParityRepository::empty(true, 2),
                session,
            },
            products,
        )
    }

    fn finance_product() -> ProductOrigin {
        ProductOrigin {
            origin: "https://finance.example.test".into(),
            host: "finance.example.test".into(),
            audience: "finance".into(),
            holding_id: HoldingId::new("h001").unwrap(),
        }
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
            session: None,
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
            session: None,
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
            session: None,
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
            session: None,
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

    const RETURN_NEXT: &str = "%2Fholdings%2Facme%2Ffinance%2Fdocuments%3Fcode%3Dprivate%26token%3Dprivate%26queue%3Dopen";
    const RETURN_DOUBLE: &str =
        "%252Fholdings%252Facme%252Ffinance%252Fdocuments%253Fqueue%253Dopen";

    #[tokio::test]
    async fn account_device_return_anonymous_redirects_to_login_exact() {
        let router = return_router(None, vec![finance_product()]);
        let (status, body, headers) = send(
            &router,
            request(
                "GET",
                &format!("/account/device-return?app=finance&next={RETURN_NEXT}"),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(body, "");
        assert_eq!(
            headers[header::LOCATION],
            format!(
                "{ACCOUNT_ORIGIN}/login?next=%2Faccount%2Fdevice-return%3Fapp%3Dfinance%26next%3D{RETURN_DOUBLE}"
            )
        );
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert!(!headers.contains_key(header::SET_COOKIE));
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }

    #[tokio::test]
    async fn account_device_return_signed_in_product_sso_exact() {
        let router = return_router(Some(signed_session()), vec![finance_product()]);
        let (status, body, headers) = send(
            &router,
            request(
                "GET",
                &format!("/account/device-return?app=finance&next={RETURN_NEXT}"),
            )
            .header(
                "cookie",
                format!("__Secure-erpx-account.session_token={TOKEN}"),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(body, "");
        assert_eq!(
            headers[header::LOCATION],
            format!(
                "https://finance.example.test/sso/start?next=%2Faccount%2Fcontinue%3Fapp%3Dfinance%26next%3D{RETURN_DOUBLE}"
            )
        );
        assert!(!headers.contains_key(header::SET_COOKIE));
    }

    #[tokio::test]
    async fn account_device_return_signed_in_holding_sso_exact() {
        let router = return_router(Some(signed_session()), vec![finance_product()]);
        let (status, _, headers) = send(
            &router,
            request(
                "GET",
                &format!("/account/device-return?app=finance&next={RETURN_NEXT}&holding=acme"),
            )
            .header(
                "cookie",
                format!("__Secure-erpx-account.session_token={TOKEN}"),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers[header::LOCATION],
            format!(
                "{ACME_ORIGIN}/sso/start?next=%2Faccount%2Fcontinue%3Fapp%3Dfinance%26next%3D{RETURN_DOUBLE}"
            )
        );
        assert!(!headers.contains_key(header::SET_COOKIE));
    }

    #[test]
    fn device_return_holding_origin_resolves_port_host_audience() {
        let policy = AccountPolicy {
            account_origin: "https://account.erpx.localhost:3443".into(),
            account_host: "account.erpx.localhost:3443".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.erpx.localhost:3443".into(),
                host: "acme.erpx.localhost:3443".into(),
                audience: "holding:development:h001:acme.erpx.localhost:3443".into(),
            }],
            products: Vec::new(),
        };
        assert_eq!(
            device_return_holding_origin(&policy, "acme").as_deref(),
            Some("https://acme.erpx.localhost:3443")
        );
        assert_eq!(device_return_holding_origin(&policy, "ezze"), None);
    }

    #[tokio::test]
    async fn account_device_return_explicit_unconfigured_holding_is_not_found() {
        let router = return_router(Some(signed_session()), vec![finance_product()]);
        let (status, body, headers) = send(
            &router,
            request(
                "GET",
                "/account/device-return?app=finance&next=%2F&holding=ezze",
            )
            .header(
                "cookie",
                format!("__Secure-erpx-account.session_token={TOKEN}"),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "");
        assert!(!headers.contains_key(header::LOCATION));
        assert!(!headers.contains_key(header::SET_COOKIE));
    }

    #[tokio::test]
    async fn account_device_return_rejects_exact_wire_contract() {
        let anonymous = return_router(None, vec![finance_product()]);
        let signed = return_router(Some(signed_session()), vec![finance_product()]);
        for path in [
            "/account/device-return",
            "/account/device-return?app=portal&next=%2F",
            "/account/device-return?app=finance&app=people&next=%2F",
            "/account/device-return?app=finance&next=%2F&next=%2Fprivate",
            "/account/device-return?app=finance&code=private",
            "/account/device-return?app=finance&holding=unknown",
            "/account/device-return?next=%2F",
        ] {
            let (status, body, headers) = send(
                &anonymous,
                request("GET", path).body(Body::empty()).unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
            assert_eq!(body, "Invalid account return", "{path}");
            assert!(!headers.contains_key(header::LOCATION), "{path}");
            assert!(!headers.contains_key(header::SET_COOKIE), "{path}");
        }
        let (status, body, headers) = send(
            &anonymous,
            Request::builder()
                .method("GET")
                .uri("/account/device-return?app=finance&next=%2F")
                .header("host", ACME_ORIGIN.strip_prefix("https://").unwrap())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "");
        assert!(!headers.contains_key(header::LOCATION));
        let (status, body, headers) = send(
            &signed,
            request("GET", "/account/device-return?app=people&next=%2F")
                .header(
                    "cookie",
                    format!("__Secure-erpx-account.session_token={TOKEN}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "");
        assert!(!headers.contains_key(header::LOCATION));
        assert!(!headers.contains_key(header::SET_COOKIE));
    }
}
