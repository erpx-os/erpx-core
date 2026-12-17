//! Owner-local HTTP ingress for the native Finance
//! expense-setup mapping (Commerce-owned snapshot/write).
//!
//! Canonical successors of the retained catch-all arms:
//! the GET mapping snapshot bundled into
//! `GET finance/expense-setup` (200, the `mapping` field) and
//! `POST finance/expense-setup/mapping` (201,
//! `initializeExpensePostingSetup`). This module mounts the
//! dedicated `.../finance/expense-setup/mapping` GET (200,
//! `{data: mapping}` — the same `ExpensePostingSetupView`
//! shape the retained GET bundles; TS exposes no standalone
//! GET mapping route, so lead decides whether to pin it or
//! keep the bundle in the R3 prerequisites router) and the
//! POST initialize arm. Transport facts only, in retained
//! handler order: registered Host/Holding target, exact
//! origin, GET query rejection, bounded JSON body, strict
//! schema-validated body, then the `Idempotency-Key` gate
//! (`needCommand`). Composition owns the session,
//! permissions, the Commerce `ExpenseMappingPort` and the
//! serializable owner unit; an unbound port fails closed
//! in the command module (503), never fabricated here.
use super::finance_expense_mapping_command::{
    ExpenseMappingInput, ExpenseMappingResult, ExpenseMappingView, validate_expense_mapping_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceExpenseMappingCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceExpenseMappingCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceExpenseMappingCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceExpenseMappingViewRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceExpenseMappingInitializeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: ExpenseMappingInput,
}

/// Composition-owned session, authority, Commerce port and
/// owner-unit adapter.
pub trait FinanceExpenseMappingCommandHttpBackend: Send + Sync {
    fn mapping_view<'a>(
        &'a self,
        request: FinanceExpenseMappingViewRequest<'a>,
    ) -> FinanceExpenseMappingCommandHttpFuture<'a, ExpenseMappingView>;
    fn mapping_initialize<'a>(
        &'a self,
        request: FinanceExpenseMappingInitializeRequest<'a>,
    ) -> FinanceExpenseMappingCommandHttpFuture<'a, ExpenseMappingResult>;
}

pub struct FinanceExpenseMappingCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceExpenseMappingCommandHttpBackend>,
}

pub struct FinanceExpenseMappingCommandHttpState {
    targets: BTreeMap<(String, String), FinanceExpenseMappingCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceExpenseMappingCommandHttpTarget,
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

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON.")
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn query_rejected() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Expense setup uses the current Company without a query selector.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn key_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Use a valid header."))
        })
        .transpose()
}

fn valid_origin(
    origin: &str,
    host: &str,
    policy: FinanceExpenseMappingCommandOriginPolicy,
) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceExpenseMappingCommandOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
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
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status_code(error.kind)
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded_value(data: serde_json::Value, status: StatusCode) -> Response {
    let mut response = (status, Json(serde_json::json!({"data": data}))).into_response();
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

/// Strict `expensePostingSetupSchema` body (14 required keys
/// plus the optional nullable `expectedSalesDefaults`).
fn parse_mapping_body(value: serde_json::Value) -> Result<ExpenseMappingInput, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("Invalid expense mapping."))?;
    const REQUIRED: [&str; 14] = [
        "expectedVersion",
        "contextKey",
        "chartId",
        "currency",
        "reason",
        "receivableAccountId",
        "payableAccountId",
        "revenueAccountId",
        "inventoryAccountId",
        "clearingAccountId",
        "cogsAccountId",
        "inputTaxAccountId",
        "outputTaxAccountId",
        "cashAccountId",
    ];
    if object.len() < REQUIRED.len()
        || object.len() > REQUIRED.len() + 1
        || REQUIRED.iter().any(|key| !object.contains_key(*key))
        || object
            .keys()
            .any(|key| !REQUIRED.contains(&key.as_str()) && key != "expectedSalesDefaults")
    {
        return Err(invalid("Invalid expense mapping."));
    }
    if matches!(
        object.get("expectedSalesDefaults"),
        Some(serde_json::Value::Object(fields))
            if fields.len() != 2 || !fields.contains_key("id") || !fields.contains_key("version")
    ) {
        return Err(invalid("Invalid expense mapping."));
    }
    let parsed: ExpenseMappingInput =
        serde_json::from_value(value).map_err(|_| invalid("Invalid expense mapping."))?;
    if parsed
        .expected_sales_defaults
        .as_ref()
        .is_some_and(|inner| {
            inner
                .as_ref()
                .is_some_and(|identity| identity.id.trim().is_empty() || identity.version < 1)
        })
    {
        return Err(invalid("Invalid expense mapping."));
    }
    validate_expense_mapping_input(&parsed).map_err(|_| invalid("Invalid expense mapping."))
}

impl FinanceExpenseMappingCommandHttpState {
    pub fn new(
        targets: Vec<FinanceExpenseMappingCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceExpenseMappingCommandOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceExpenseMappingCommandHttpTarget>,
        policy: FinanceExpenseMappingCommandOriginPolicy,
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
                    "FINANCE_EXPENSE_MAPPING_COMMAND_HTTP_CONFIGURATION_INVALID",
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
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn command_key(&self, headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_input(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller expense mapping request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn view(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_present: bool,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            if query_present {
                return Err(query_rejected());
            }
            target
                .target
                .backend
                .mapping_view(FinanceExpenseMappingViewRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                })
                .await
        }
        .await;
        match outcome {
            Ok(view) => match serde_json::to_value(&view) {
                Ok(data) => bounded_value(data, StatusCode::OK),
                Err(_) => error_response(invalid("Invalid expense mapping.")),
            },
            Err(error) => error_response(error),
        }
    }

    pub async fn initialize(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input = parse_mapping_body(value)?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .mapping_initialize(FinanceExpenseMappingInitializeRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(result) => match serde_json::to_value(&result) {
                Ok(data) => bounded_value(data, StatusCode::CREATED),
                Err(_) => error_response(invalid("Invalid expense mapping.")),
            },
            Err(error) => error_response(error),
        }
    }
}

async fn view_handler(
    State(state): State<Arc<FinanceExpenseMappingCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query_present = request.uri().query().is_some_and(|query| !query.is_empty());
    state.view(&headers, &slug, query_present).await
}

async fn initialize_handler(
    State(state): State<Arc<FinanceExpenseMappingCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.initialize(&headers, &slug, request).await
}

/// Owner-local router; composition mounts it on the private
/// native API. Bind only with the Commerce port wired.
pub fn finance_expense_mapping_command_http_router(
    targets: Vec<FinanceExpenseMappingCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_expense_mapping_command_http_router_with_origin_policy(
        targets,
        FinanceExpenseMappingCommandOriginPolicy::Production,
    )
}

pub fn finance_expense_mapping_command_http_router_with_origin_policy(
    targets: Vec<FinanceExpenseMappingCommandHttpTarget>,
    policy: FinanceExpenseMappingCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    use erpx_platform_runtime_server::public::http_support::get;
    let state = FinanceExpenseMappingCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/expense-setup/mapping",
            get(view_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/expense-setup/mapping",
            post(initialize_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "expense-mapping-command-1";
    const VALID_BODY: &[u8] = br#"{"expectedVersion":0,"contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","chartId":"chart-1","currency":"THB","reason":"Initial expense posting setup","receivableAccountId":"acc-receivable","payableAccountId":"acc-payable","revenueAccountId":"acc-revenue","inventoryAccountId":"acc-inventory","clearingAccountId":"acc-clearing","cogsAccountId":"acc-cogs","inputTaxAccountId":"acc-input-tax","outputTaxAccountId":"acc-output-tax","cashAccountId":"acc-cash"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceExpenseMappingCommandHttpBackend for Fake {
        fn mapping_view<'a>(
            &'a self,
            _request: FinanceExpenseMappingViewRequest<'a>,
        ) -> FinanceExpenseMappingCommandHttpFuture<'a, ExpenseMappingView> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("view".to_owned());
                Ok(ExpenseMappingView {
                    company_id: "company-1".to_owned(),
                    available: true,
                    configured: Some(false),
                    version: Some(0),
                    can_configure: true,
                    context_key: Some("ctx".to_owned()),
                    configuration: None,
                    charts: Vec::new(),
                    accounts: Vec::new(),
                    expected_sales_defaults: None,
                    approved_sales_defaults: None,
                    unavailable_reason: None,
                })
            })
        }

        fn mapping_initialize<'a>(
            &'a self,
            request: FinanceExpenseMappingInitializeRequest<'a>,
        ) -> FinanceExpenseMappingCommandHttpFuture<'a, ExpenseMappingResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("initialize|{}", request.key.as_str()));
                Ok(ExpenseMappingResult {
                    id: "company-1".to_owned(),
                    status: "configured".to_owned(),
                    version: 1,
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_expense_mapping_command_http_router(vec![
            FinanceExpenseMappingCommandHttpTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                origin: ORIGIN.into(),
                backend: fake,
            },
        ])
        .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw).await.unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => break,
                Ok(count) => bytes.extend_from_slice(&buf[..count]),
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, body)
    }

    fn request(method: &str, route: &str, key: Option<&str>, body: &[u8]) -> Vec<u8> {
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "{method} {route} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn expense_mapping_router_view_initialize_and_rejections() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let route = "/api/v1/holdings/acme/finance/expense-setup/mapping";

        let (status, body) = http_raw(addr, &request("GET", route, None, b"")).await;
        assert_eq!(status, 200);
        assert!(body.windows(11).any(|w| w == b"\"companyId\""));

        let (status, body) =
            http_raw(addr, &request("GET", &format!("{route}?x=1"), None, b"")).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"VALIDATION_FAILED","message":"Expense setup uses the current Company without a query selector."}}"#
        );

        let (status, body) = http_raw(addr, &request("POST", route, Some(KEY), VALID_BODY)).await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"company-1","status":"configured","version":1}}"#
        );

        let (status, _) = http_raw(addr, &request("POST", route, None, VALID_BODY)).await;
        assert_eq!(status, 422);

        let (status, _) = http_raw(
            addr,
            &request("POST", route, Some(KEY), br#"{"expectedVersion":1}"#),
        )
        .await;
        assert_eq!(status, 422);

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["view", "initialize|expense-mapping-command-1"]
        );
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceExpenseMappingCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_expense_mapping_command_http_router(vec![target(), target()]).is_err());
    }
}
