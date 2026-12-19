//! Owner-local HTTP ingress for the native Finance chart accounts read.
//!
//! Transport facts only: registered Host/Holding target, exact origin, the
//! `{chart_id}` path selector and an empty exact query (the TS
//! `charts/{chartId}/accounts` route takes no query selector; the Company
//! scope comes from the WorkContext). The `?view=setup` setup-workspace
//! variant is a different read and is not served here. The Account
//! session, `finance.read` permission, Company scope and the serializable
//! owner unit (including `lock_finance_setup_sources` and
//! `read_chart_accounts` in `finance_setup`) remain composition
//! responsibilities supplied through the backend trait; the router never
//! mints a session, actor, Company scope or permission. The `data`
//! envelope is the full `FinanceChartAccounts` object (chart, accounts,
//! periods), as the TS route returns it.
//!
//! The same path also accepts POST account creation: one bounded
//! Idempotency-Key and a bounded `CreateAccountInput` body. The path
//! chart wins: any body `chartId` is overwritten with the path chart
//! (retained TS + composition parity), and the composition backend runs
//! `create_account` on its serializable owner unit. The reply `data`
//! envelope is the created `AccountResult`, with 201 Created as the
//! retained native handler returns it.
use crate::adapters::finance_setup::{AccountResult, CreateAccountInput, FinanceChartAccounts};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceChartAccountsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

const BODY_LIMIT: usize = 64 * 1024;

pub struct FinanceChartAccountsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub chart_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceChartAccountsCreateHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub chart_id: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: CreateAccountInput,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and the
/// Company scope), locks the setup sources, and runs `read_chart_accounts`
/// on that unit.
pub trait FinanceChartAccountsHttpBackend: Send + Sync {
    fn chart_accounts<'a>(
        &'a self,
        request: FinanceChartAccountsHttpRequest<'a>,
    ) -> FinanceChartAccountsHttpFuture<'a, FinanceChartAccounts>;

    /// Composition runs `create_account` on its serializable owner unit
    /// under the supplied Idempotency-Key; the router has already
    /// overwritten `input.chart_id` with the path chart.
    fn create_account<'a>(
        &'a self,
        request: FinanceChartAccountsCreateHttpRequest<'a>,
    ) -> FinanceChartAccountsHttpFuture<'a, AccountResult>;
}

pub struct FinanceChartAccountsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceChartAccountsHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceChartAccountsOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceChartAccountsHttpState {
    targets: BTreeMap<(String, String), FinanceChartAccountsHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceChartAccountsHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn create_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_CHART_ACCOUNT_CREATE_INVALID",
        "Use an account code, name, category and control kind in the path chart.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn valid_chart_id(chart_id: &str) -> bool {
    !chart_id.is_empty()
        && chart_id.chars().count() <= 200
        && !chart_id.chars().any(char::is_control)
}

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_CHART_ACCOUNTS_QUERY_INVALID",
        "The chart accounts read uses the chart in the path without a query selector.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceChartAccountsOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceChartAccountsOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(status: StatusCode, body: impl serde::Serialize) -> Response {
    let mut response = (status, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

impl FinanceChartAccountsHttpState {
    pub fn new(targets: Vec<FinanceChartAccountsHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceChartAccountsOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceChartAccountsHttpTarget>,
        policy: FinanceChartAccountsOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "FINANCE_CHART_ACCOUNTS_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn chart_accounts(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        chart_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .chart_accounts_inner(headers, holding_slug, chart_id, query_raw)
            .await
        {
            Ok(data) => bounded(StatusCode::OK, serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn chart_accounts_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        chart_id: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceChartAccounts, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        if !valid_chart_id(chart_id) {
            return Err(missing());
        }
        target
            .target
            .backend
            .chart_accounts(FinanceChartAccountsHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                chart_id,
                headers,
            })
            .await
    }
}

async fn create_account_handler(
    State(state): State<Arc<FinanceChartAccountsHttpState>>,
    Path((slug, chart_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let (backend, host, holding_slug) = {
            let target = state.target(request.headers(), &slug)?;
            (
                target.target.backend.clone(),
                target.target.host.clone(),
                target.target.holding_slug.clone(),
            )
        };
        parse_query(request.uri().query())?;
        let key = unique_header(request.headers(), "idempotency-key")
            .map_err(|_| key_required())?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)
            .and_then(|value| CommandKey::new(value).map_err(|_| key_required()))?;
        if !valid_chart_id(&chart_id) {
            return Err(missing());
        }
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller account request.")
            })?;
        let mut input: CreateAccountInput =
            serde_json::from_slice(&body).map_err(|_| create_invalid())?;
        input.chart_id.clone_from(&chart_id);
        backend
            .create_account(FinanceChartAccountsCreateHttpRequest {
                host: &host,
                holding_slug: &holding_slug,
                chart_id: &chart_id,
                headers: &headers,
                key: &key,
                input,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(StatusCode::CREATED, serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn chart_accounts_handler(
    State(state): State<Arc<FinanceChartAccountsHttpState>>,
    Path((slug, chart_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .chart_accounts(&parts.headers, &slug, &chart_id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_chart_accounts_http_router(
    targets: Vec<FinanceChartAccountsHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_chart_accounts_http_router_with_origin_policy(
        targets,
        FinanceChartAccountsOriginPolicy::Production,
    )
}

pub fn finance_chart_accounts_http_router_with_origin_policy(
    targets: Vec<FinanceChartAccountsHttpTarget>,
    policy: FinanceChartAccountsOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceChartAccountsHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/charts/{chart_id}/accounts",
            get(chart_accounts_handler).post(create_account_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_accounts() -> FinanceChartAccounts {
        FinanceChartAccounts {
            chart: serde_json::json!({"id": "chart-1", "name": "Main"}),
            accounts: vec![serde_json::json!({"id": "account-1", "code": "1000"})],
            periods: vec![serde_json::json!({"id": "period-1"})],
        }
    }

    #[test]
    fn parse_query_accepts_only_the_empty_query() {
        assert!(parse_query(None).is_ok());
        assert!(parse_query(Some("")).is_ok());
        for raw in ["view=setup", "chartId=chart-1", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_CHART_ACCOUNTS_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn sample_accounts_serialize_chart_accounts_and_periods() {
        let value = serde_json::to_value(sample_accounts()).unwrap();
        assert_eq!(value["chart"]["id"], "chart-1");
        assert_eq!(value["accounts"][0]["code"], "1000");
        assert_eq!(value["periods"][0]["id"], "period-1");
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceChartAccountsHttpBackend for Backend {
            fn chart_accounts<'a>(
                &'a self,
                _request: FinanceChartAccountsHttpRequest<'a>,
            ) -> FinanceChartAccountsHttpFuture<'a, FinanceChartAccounts> {
                Box::pin(async { Ok(sample_accounts()) })
            }

            fn create_account<'a>(
                &'a self,
                _request: FinanceChartAccountsCreateHttpRequest<'a>,
            ) -> FinanceChartAccountsHttpFuture<'a, AccountResult> {
                Box::pin(async { unreachable!("configuration test") })
            }
        }
        let target = || FinanceChartAccountsHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceChartAccountsHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceChartAccountsHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_CHART_ACCOUNTS_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceChartAccountsHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_CHART_ACCOUNTS_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[derive(Clone, Copy, PartialEq)]
    enum FakeMode {
        Ok,
        ChartNotFound,
        CodeExists,
    }

    struct FakeBackend {
        mode: FakeMode,
        created: std::sync::Mutex<Vec<(String, String, String, String)>>,
    }

    fn sample_account() -> AccountResult {
        AccountResult {
            id: "acct-key-0001".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1000".to_owned(),
            name: "Cash".to_owned(),
            category: "asset".to_owned(),
            currency: "THB".to_owned(),
            is_control: false,
            control_kind: "none".to_owned(),
            company_id: "company-1".to_owned(),
            version: 1,
        }
    }

    impl FinanceChartAccountsHttpBackend for FakeBackend {
        fn chart_accounts<'a>(
            &'a self,
            _request: FinanceChartAccountsHttpRequest<'a>,
        ) -> FinanceChartAccountsHttpFuture<'a, FinanceChartAccounts> {
            Box::pin(async move {
                match self.mode {
                    FakeMode::ChartNotFound => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "CHART_NOT_FOUND",
                        "Ledger not found in this Company.",
                    )),
                    _ => Ok(sample_accounts()),
                }
            })
        }

        fn create_account<'a>(
            &'a self,
            request: FinanceChartAccountsCreateHttpRequest<'a>,
        ) -> FinanceChartAccountsHttpFuture<'a, AccountResult> {
            self.created.lock().unwrap().push((
                request.chart_id.to_owned(),
                request.input.chart_id.clone(),
                request.key.as_str().to_owned(),
                request.input.code.clone(),
            ));
            Box::pin(async move {
                match self.mode {
                    FakeMode::ChartNotFound => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "CHART_NOT_FOUND",
                        "Ledger not found in this Company.",
                    )),
                    FakeMode::CodeExists => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ACCOUNT_CODE_EXISTS",
                        "This account code already exists in the chart.",
                    )),
                    FakeMode::Ok => Ok(sample_account()),
                }
            })
        }
    }

    fn fake_state(mode: FakeMode) -> (Arc<FakeBackend>, Arc<FinanceChartAccountsHttpState>) {
        let backend = Arc::new(FakeBackend {
            mode,
            created: std::sync::Mutex::new(Vec::new()),
        });
        let state = Arc::new(
            FinanceChartAccountsHttpState::new(vec![FinanceChartAccountsHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: backend.clone(),
            }])
            .unwrap(),
        );
        (backend, state)
    }

    fn get_request(origin: Option<&str>, uri: &str) -> Request {
        let mut builder = Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "acme.jesadakorn.com");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder
            .body(erpx_platform_runtime_server::public::http_support::body::Body::empty())
            .unwrap()
    }

    fn post_request(origin: Option<&str>, key: Option<&str>, uri: &str, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", "acme.jesadakorn.com")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder
            .body(
                erpx_platform_runtime_server::public::http_support::body::Body::from(
                    body.to_owned(),
                ),
            )
            .unwrap()
    }

    async fn payload(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    const GOOD_ORIGIN: Option<&str> = Some("https://acme.jesadakorn.com");
    const GOOD_KEY: Option<&str> = Some("acct-key-0001");
    const GOOD_URI: &str = "/api/v1/holdings/acme/finance/charts/chart-1/accounts";
    const GOOD_BODY: &str =
        r#"{"chartId":"chart-1","code":"1000","name":"Cash","category":"asset"}"#;

    #[test]
    fn valid_chart_id_pins_empty_long_and_control_ids() {
        assert!(valid_chart_id("chart-1"));
        assert!(!valid_chart_id(""));
        assert!(!valid_chart_id(&"x".repeat(201)));
        assert!(!valid_chart_id("chart\u{7}1"));
    }

    #[tokio::test]
    async fn get_success_returns_envelope_and_no_store_headers() {
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = chart_accounts_handler(
            State(state),
            Path(("acme".to_owned(), "chart-1".to_owned())),
            get_request(GOOD_ORIGIN, GOOD_URI),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["chart"]["id"], "chart-1");
        assert_eq!(value["data"]["accounts"][0]["code"], "1000");
        assert_eq!(value["data"]["periods"][0]["id"], "period-1");
    }

    #[tokio::test]
    async fn get_error_paths_pin_status_and_code() {
        let cases: Vec<(
            FakeMode,
            Option<&str>,
            &str,
            (String, String),
            StatusCode,
            &str,
        )> = vec![
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_URI,
                ("other".to_owned(), "chart-1".to_owned()),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                FakeMode::Ok,
                Some("https://evil.example.com"),
                GOOD_URI,
                ("acme".to_owned(), "chart-1".to_owned()),
                StatusCode::FORBIDDEN,
                "ORIGIN_FORBIDDEN",
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                "/api/v1/holdings/acme/finance/charts/chart-1/accounts?view=setup",
                ("acme".to_owned(), "chart-1".to_owned()),
                StatusCode::UNPROCESSABLE_ENTITY,
                "FINANCE_CHART_ACCOUNTS_QUERY_INVALID",
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_URI,
                ("acme".to_owned(), String::new()),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                FakeMode::ChartNotFound,
                GOOD_ORIGIN,
                GOOD_URI,
                ("acme".to_owned(), "chart-404".to_owned()),
                StatusCode::NOT_FOUND,
                "CHART_NOT_FOUND",
            ),
        ];
        for (mode, origin, uri, path, status, code) in cases {
            let (_backend, state) = fake_state(mode);
            let response =
                chart_accounts_handler(State(state), Path(path), get_request(origin, uri)).await;
            let (actual, value) = payload(response).await;
            assert_eq!(actual, status, "{code}");
            assert_eq!(value["error"]["code"], code);
        }
    }

    #[tokio::test]
    async fn post_success_forwards_path_chart_and_idempotency_key() {
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = create_account_handler(
            State(state),
            Path(("acme".to_owned(), "chart-1".to_owned())),
            post_request(GOOD_ORIGIN, GOOD_KEY, GOOD_URI, GOOD_BODY),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["code"], "1000");
        assert_eq!(value["data"]["chartId"], "chart-1");
        assert_eq!(value["data"]["version"], 1);
        assert_eq!(
            backend.created.lock().unwrap().as_slice(),
            [(
                "chart-1".to_owned(),
                "chart-1".to_owned(),
                "acct-key-0001".to_owned(),
                "1000".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn post_requires_one_valid_idempotency_key() {
        for key in [None, Some("short"), Some("bad key!")] {
            let (backend, state) = fake_state(FakeMode::Ok);
            let response = create_account_handler(
                State(state),
                Path(("acme".to_owned(), "chart-1".to_owned())),
                post_request(GOOD_ORIGIN, key, GOOD_URI, GOOD_BODY),
            )
            .await;
            let (status, value) = payload(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{key:?}");
            assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
            assert!(backend.created.lock().unwrap().is_empty());
        }
        let (backend, state) = fake_state(FakeMode::Ok);
        let mut request = post_request(GOOD_ORIGIN, GOOD_KEY, GOOD_URI, GOOD_BODY);
        request
            .headers_mut()
            .append("idempotency-key", HeaderValue::from_static("acct-key-0002"));
        let response = create_account_handler(
            State(state),
            Path(("acme".to_owned(), "chart-1".to_owned())),
            request,
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
        assert!(backend.created.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_error_paths_never_reach_the_backend() {
        let cases: Vec<(Option<&str>, &str, &str, StatusCode, &str)> = vec![
            (
                Some("https://evil.example.com"),
                GOOD_URI,
                GOOD_BODY,
                StatusCode::FORBIDDEN,
                "ORIGIN_FORBIDDEN",
            ),
            (
                GOOD_ORIGIN,
                "/api/v1/holdings/acme/finance/charts/chart-1/accounts?view=setup",
                GOOD_BODY,
                StatusCode::UNPROCESSABLE_ENTITY,
                "FINANCE_CHART_ACCOUNTS_QUERY_INVALID",
            ),
            (
                GOOD_ORIGIN,
                GOOD_URI,
                "{not json",
                StatusCode::UNPROCESSABLE_ENTITY,
                "FINANCE_CHART_ACCOUNT_CREATE_INVALID",
            ),
            (
                GOOD_ORIGIN,
                GOOD_URI,
                r#"{"chartId":"chart-1","code":"1000","name":"Cash","category":"asset","bogus":1}"#,
                StatusCode::UNPROCESSABLE_ENTITY,
                "FINANCE_CHART_ACCOUNT_CREATE_INVALID",
            ),
            (
                GOOD_ORIGIN,
                GOOD_URI,
                r#"{"code":"1000","name":"Cash","category":"asset"}"#,
                StatusCode::UNPROCESSABLE_ENTITY,
                "FINANCE_CHART_ACCOUNT_CREATE_INVALID",
            ),
        ];
        for (origin, uri, body, status, code) in cases {
            let (backend, state) = fake_state(FakeMode::Ok);
            let response = create_account_handler(
                State(state),
                Path(("acme".to_owned(), "chart-1".to_owned())),
                post_request(origin, GOOD_KEY, uri, body),
            )
            .await;
            let (actual, value) = payload(response).await;
            assert_eq!(actual, status, "{code}");
            assert_eq!(value["error"]["code"], code);
            assert!(backend.created.lock().unwrap().is_empty(), "{code}");
        }
    }

    #[tokio::test]
    async fn post_backend_errors_map_to_status_and_code() {
        for (mode, status, code) in [
            (
                FakeMode::CodeExists,
                StatusCode::CONFLICT,
                "ACCOUNT_CODE_EXISTS",
            ),
            (
                FakeMode::ChartNotFound,
                StatusCode::NOT_FOUND,
                "CHART_NOT_FOUND",
            ),
        ] {
            let (_backend, state) = fake_state(mode);
            let response = create_account_handler(
                State(state),
                Path(("acme".to_owned(), "chart-1".to_owned())),
                post_request(GOOD_ORIGIN, GOOD_KEY, GOOD_URI, GOOD_BODY),
            )
            .await;
            let (actual, value) = payload(response).await;
            assert_eq!(actual, status, "{code}");
            assert_eq!(value["error"]["code"], code);
        }
    }

    #[tokio::test]
    async fn get_and_post_success_exact_bodies() {
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = chart_accounts_handler(
            State(state.clone()),
            Path(("acme".to_owned(), "chart-1".to_owned())),
            get_request(GOOD_ORIGIN, GOOD_URI),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({"data": {"chart": {"id": "chart-1", "name": "Main"}, "accounts": [{"id": "account-1", "code": "1000"}], "periods": [{"id": "period-1"}]}})
        );
        let response = create_account_handler(
            State(state),
            Path(("acme".to_owned(), "chart-1".to_owned())),
            post_request(GOOD_ORIGIN, GOOD_KEY, GOOD_URI, GOOD_BODY),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            value,
            serde_json::json!({"data": {"id": "acct-key-0001", "chartId": "chart-1", "code": "1000", "name": "Cash", "category": "asset", "currency": "THB", "isControl": false, "controlKind": "none", "companyId": "company-1", "version": 1}})
        );
    }

    #[tokio::test]
    async fn post_path_chart_wins_over_body_chart_id() {
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = create_account_handler(
            State(state),
            Path(("acme".to_owned(), "chart-1".to_owned())),
            post_request(
                GOOD_ORIGIN,
                GOOD_KEY,
                GOOD_URI,
                r#"{"chartId":"chart-2","code":"1000","name":"Cash","category":"asset"}"#,
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(value["data"]["chartId"], "chart-1");
        assert_eq!(
            backend.created.lock().unwrap().as_slice(),
            [(
                "chart-1".to_owned(),
                "chart-1".to_owned(),
                "acct-key-0001".to_owned(),
                "1000".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn error_responses_pin_exact_code_and_message() {
        const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
        const ORIGIN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
        const QUERY: (&str, &str) = (
            "FINANCE_CHART_ACCOUNTS_QUERY_INVALID",
            "The chart accounts read uses the chart in the path without a query selector.",
        );
        const CHART_GONE: (&str, &str) = ("CHART_NOT_FOUND", "Ledger not found in this Company.");
        const KEY: (&str, &str) = ("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
        const CREATE_INVALID: (&str, &str) = (
            "FINANCE_CHART_ACCOUNT_CREATE_INVALID",
            "Use an account code, name, category and control kind in the path chart.",
        );
        let get_cases: Vec<(
            FakeMode,
            Option<&str>,
            &str,
            (String, String),
            StatusCode,
            (&str, &str),
        )> = vec![
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_URI,
                ("other".to_owned(), "chart-1".to_owned()),
                StatusCode::NOT_FOUND,
                NOT_FOUND,
            ),
            (
                FakeMode::Ok,
                Some("https://evil.example.com"),
                GOOD_URI,
                ("acme".to_owned(), "chart-1".to_owned()),
                StatusCode::FORBIDDEN,
                ORIGIN,
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                "/api/v1/holdings/acme/finance/charts/chart-1/accounts?view=setup",
                ("acme".to_owned(), "chart-1".to_owned()),
                StatusCode::UNPROCESSABLE_ENTITY,
                QUERY,
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_URI,
                ("acme".to_owned(), String::new()),
                StatusCode::NOT_FOUND,
                NOT_FOUND,
            ),
            (
                FakeMode::ChartNotFound,
                GOOD_ORIGIN,
                GOOD_URI,
                ("acme".to_owned(), "chart-404".to_owned()),
                StatusCode::NOT_FOUND,
                CHART_GONE,
            ),
        ];
        for (mode, origin, uri, path, status, (code, message)) in get_cases {
            let (_backend, state) = fake_state(mode);
            let response =
                chart_accounts_handler(State(state), Path(path), get_request(origin, uri)).await;
            let (actual, value) = payload(response).await;
            assert_eq!(actual, status, "{code}");
            assert_eq!(
                value,
                serde_json::json!({"error": {"code": code, "message": message}}),
                "{code}"
            );
        }
        let post_cases: Vec<(
            FakeMode,
            Option<&str>,
            Option<&str>,
            &str,
            &str,
            StatusCode,
            (&str, &str),
        )> = vec![
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                None,
                GOOD_URI,
                GOOD_BODY,
                StatusCode::UNPROCESSABLE_ENTITY,
                KEY,
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_KEY,
                GOOD_URI,
                "{not json",
                StatusCode::UNPROCESSABLE_ENTITY,
                CREATE_INVALID,
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_KEY,
                GOOD_URI,
                r#"{"chartId":"chart-1","code":"1000","name":"Cash","category":"asset","bogus":1}"#,
                StatusCode::UNPROCESSABLE_ENTITY,
                CREATE_INVALID,
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_KEY,
                GOOD_URI,
                r#"{"code":"1000","name":"Cash","category":"asset"}"#,
                StatusCode::UNPROCESSABLE_ENTITY,
                CREATE_INVALID,
            ),
            (
                FakeMode::Ok,
                Some("https://evil.example.com"),
                GOOD_KEY,
                GOOD_URI,
                GOOD_BODY,
                StatusCode::FORBIDDEN,
                ORIGIN,
            ),
            (
                FakeMode::Ok,
                GOOD_ORIGIN,
                GOOD_KEY,
                "/api/v1/holdings/acme/finance/charts/chart-1/accounts?view=setup",
                GOOD_BODY,
                StatusCode::UNPROCESSABLE_ENTITY,
                QUERY,
            ),
            (
                FakeMode::CodeExists,
                GOOD_ORIGIN,
                GOOD_KEY,
                GOOD_URI,
                GOOD_BODY,
                StatusCode::CONFLICT,
                (
                    "ACCOUNT_CODE_EXISTS",
                    "This account code already exists in the chart.",
                ),
            ),
            (
                FakeMode::ChartNotFound,
                GOOD_ORIGIN,
                GOOD_KEY,
                GOOD_URI,
                GOOD_BODY,
                StatusCode::NOT_FOUND,
                CHART_GONE,
            ),
        ];
        for (mode, origin, key, uri, body, status, (code, message)) in post_cases {
            let (_backend, state) = fake_state(mode);
            let response = create_account_handler(
                State(state),
                Path(("acme".to_owned(), "chart-1".to_owned())),
                post_request(origin, key, uri, body),
            )
            .await;
            let (actual, value) = payload(response).await;
            assert_eq!(actual, status, "{code}");
            assert_eq!(
                value,
                serde_json::json!({"error": {"code": code, "message": message}}),
                "{code}"
            );
        }
    }

    #[test]
    fn router_constructs_for_valid_target_and_rejects_misorigined() {
        let (backend, _state) = fake_state(FakeMode::Ok);
        let target = || FinanceChartAccountsHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: backend.clone(),
        };
        assert!(finance_chart_accounts_http_router(vec![target()]).is_ok());
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        match finance_chart_accounts_http_router(vec![misorigined]) {
            Ok(_) => panic!("misorigined router target accepted"),
            Err(error) => assert_eq!(
                error.code,
                "FINANCE_CHART_ACCOUNTS_HTTP_CONFIGURATION_INVALID"
            ),
        }
    }

    #[test]
    fn chart_id_bound_counts_unicode_scalars() {
        assert!(valid_chart_id(&"\u{1F600}".repeat(200)));
        assert!(!valid_chart_id(&"\u{1F600}".repeat(201)));
    }
}
