//! Owner-local HTTP ingress for the native Finance expense
//! posting prerequisites.
//!
//! Canonical public successors of the TS catch-all arms
//! `GET finance/expense-setup` (200),
//! `POST finance/expense-setup/{charts,accounts,periods,rates}`
//! (201) and `POST finance/expense-setup/confirmations` (200).
//! The `mapping` POST arm and the GET `mapping` snapshot are
//! Commerce-owned (`initializeExpensePostingSetup` /
//! `expensePostingSetup`): the mapping POST is deliberately not
//! mounted here, and the GET mapping value is supplied by
//! composition through the backend trait — never fabricated.
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, GET query rejection,
//! bounded JSON body, schema-valid envelope, then the
//! `Idempotency-Key` gate (`needCommand`). Composition owns
//! the session, permissions, purchase verdicts, cross-owner
//! ports and the serializable owner unit.
use super::finance_expense_setup_command::{
    ExpenseSetupConfirmationResult, ExpenseSetupCreateInput, ExpenseSetupKind, ExpenseSetupView,
    ManualRateInput, validate_manual_rate,
};
use super::finance_setup::{CreateAccountInput, CreateChartInput, CreatePeriodInput};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceExpenseSetupCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceExpenseSetupCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceExpenseSetupCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceExpenseSetupViewRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Prerequisites view plus the composition-supplied Commerce
/// mapping snapshot for the retained GET envelope.
pub struct FinanceExpenseSetupViewBundle {
    pub prerequisites: ExpenseSetupView,
    pub mapping: serde_json::Value,
    pub context: serde_json::Value,
}

pub struct FinanceExpenseSetupCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub kind: ExpenseSetupKind,
    pub context_key: &'a str,
    pub input: ExpenseSetupCreateInput,
}

pub struct FinanceExpenseSetupConfirmationRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub kind: ExpenseSetupKind,
    pub context_key: &'a str,
    pub input: ExpenseSetupCreateInput,
}

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceExpenseSetupCommandHttpBackend: Send + Sync {
    fn view<'a>(
        &'a self,
        request: FinanceExpenseSetupViewRequest<'a>,
    ) -> FinanceExpenseSetupCommandHttpFuture<'a, FinanceExpenseSetupViewBundle>;
    fn create<'a>(
        &'a self,
        request: FinanceExpenseSetupCreateRequest<'a>,
    ) -> FinanceExpenseSetupCommandHttpFuture<'a, serde_json::Value>;
    fn confirm<'a>(
        &'a self,
        request: FinanceExpenseSetupConfirmationRequest<'a>,
    ) -> FinanceExpenseSetupCommandHttpFuture<'a, ExpenseSetupConfirmationResult>;
}

pub struct FinanceExpenseSetupCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceExpenseSetupCommandHttpBackend>,
}

pub struct FinanceExpenseSetupCommandHttpState {
    targets: BTreeMap<(String, String), FinanceExpenseSetupCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceExpenseSetupCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Expense setup resource not found.",
    )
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

fn valid_origin(origin: &str, host: &str, policy: FinanceExpenseSetupCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceExpenseSetupCommandOriginPolicy::NonProduction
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
    bounded_envelope(serde_json::json!({"data": data}), status)
}

fn bounded_envelope(value: serde_json::Value, status: StatusCode) -> Response {
    let mut response = (status, Json(value)).into_response();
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_EXPENSE_SETUP_CONTEXT_INVALID",
        "The expense setup context is unavailable.",
    )
}

fn authorized_context(
    context: &serde_json::Value,
    company_id: &str,
) -> Result<(), BusinessError> {
    let context = context.as_object().ok_or_else(context_invalid)?;
    let permissions = context
        .get("permissions")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(context_invalid)?;
    if permissions
        .iter()
        .any(|permission| permission.as_str().is_none_or(|value| value.is_empty()))
    {
        return Err(context_invalid());
    }
    if !permissions
        .iter()
        .any(|permission| permission.as_str() == Some("finance.read"))
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    for key in ["companyId", "role", "userId"] {
        if context
            .get(key)
            .and_then(serde_json::Value::as_str)
            .is_none_or(|value| value.is_empty())
        {
            return Err(context_invalid());
        }
    }
    if context
        .get("companyId")
        .and_then(serde_json::Value::as_str)
        != Some(company_id)
    {
        return Err(context_invalid());
    }
    Ok(())
}

fn limited_context(context: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "companyId": context.get("companyId").cloned().unwrap_or(serde_json::Value::Null),
        "permissions": context.get("permissions").cloned().unwrap_or(serde_json::Value::Null),
        "role": context.get("role").cloned().unwrap_or(serde_json::Value::Null),
        "userId": context.get("userId").cloned().unwrap_or(serde_json::Value::Null),
    })
}

fn valid_context_key(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
}

fn parse_envelope(
    value: serde_json::Value,
    kind: ExpenseSetupKind,
    message: &'static str,
) -> Result<(String, ExpenseSetupCreateInput), BusinessError> {
    let object = value.as_object().ok_or_else(|| invalid(message))?;
    if object.len() != 3
        || object
            .get("expectedVersion")
            .and_then(serde_json::Value::as_i64)
            != Some(0)
    {
        return Err(invalid(message));
    }
    let context_key = object
        .get("contextKey")
        .and_then(serde_json::Value::as_str)
        .filter(|text| valid_context_key(text))
        .ok_or_else(|| invalid(message))?
        .to_owned();
    let inner = object
        .get("input")
        .cloned()
        .ok_or_else(|| invalid(message))?;
    let input = match kind {
        ExpenseSetupKind::Chart => {
            let parsed: CreateChartInput =
                serde_json::from_value(inner).map_err(|_| invalid(message))?;
            if parsed.name.trim().is_empty() || parsed.base_currency.trim().chars().count() != 3 {
                return Err(invalid(message));
            }
            ExpenseSetupCreateInput::Chart(parsed)
        }
        ExpenseSetupKind::Account => {
            let parsed: CreateAccountInput =
                serde_json::from_value(inner).map_err(|_| invalid(message))?;
            let category_ok =
                ["asset", "liability", "revenue", "expense"].contains(&parsed.category.as_str());
            let control_ok = parsed.control_kind == "none"
                || (parsed.control_kind == "payable" && parsed.category == "liability")
                || (["receivable", "bank"].contains(&parsed.control_kind.as_str())
                    && parsed.category == "asset");
            if !category_ok || !control_ok || (parsed.control_kind == "none" && parsed.is_control) {
                return Err(invalid(message));
            }
            ExpenseSetupCreateInput::Account(parsed)
        }
        ExpenseSetupKind::Period => {
            let parsed: CreatePeriodInput =
                serde_json::from_value(inner).map_err(|_| invalid(message))?;
            if parsed.name.trim().is_empty()
                || !valid_date(&parsed.start_date)
                || !valid_date(&parsed.end_date)
                || parsed.start_date > parsed.end_date
            {
                return Err(invalid(message));
            }
            ExpenseSetupCreateInput::Period(parsed)
        }
        ExpenseSetupKind::Rate => {
            let parsed: ManualRateInput =
                serde_json::from_value(inner).map_err(|_| invalid(message))?;
            let parsed = validate_manual_rate(&parsed).map_err(|_| invalid(message))?;
            ExpenseSetupCreateInput::Rate(parsed)
        }
    };
    Ok((context_key, input))
}

impl FinanceExpenseSetupCommandHttpState {
    pub fn new(targets: Vec<FinanceExpenseSetupCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceExpenseSetupCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceExpenseSetupCommandHttpTarget>,
        policy: FinanceExpenseSetupCommandOriginPolicy,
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
                    "FINANCE_EXPENSE_SETUP_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller expense setup request.")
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
                .view(FinanceExpenseSetupViewRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                })
                .await
        }
        .await;
        match outcome {
            Ok(bundle) => match serde_json::to_value(&bundle.prerequisites) {
                Ok(prerequisites) => match authorized_context(
                    &bundle.context,
                    &bundle.prerequisites.company_id,
                ) {
                    Ok(()) => bounded_envelope(
                        serde_json::json!({
                            "data": {"prerequisites": prerequisites, "mapping": bundle.mapping},
                            "context": limited_context(&bundle.context),
                        }),
                        StatusCode::OK,
                    ),
                    Err(error) => error_response(error),
                },
                Err(_) => error_response(invalid("Invalid expense setup view.")),
            },
            Err(error) => error_response(error),
        }
    }

    pub async fn create(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let kind = match action {
                "charts" => ExpenseSetupKind::Chart,
                "accounts" => ExpenseSetupKind::Account,
                "periods" => ExpenseSetupKind::Period,
                "rates" => ExpenseSetupKind::Rate,
                _ => return Err(action_not_found()),
            };
            let message = match kind {
                ExpenseSetupKind::Chart => "Invalid expense chart.",
                ExpenseSetupKind::Account => "Invalid expense account.",
                ExpenseSetupKind::Period => "Invalid expense period.",
                ExpenseSetupKind::Rate => "Invalid expense rate.",
            };
            let (context_key, input) = parse_envelope(value, kind, message)?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create(FinanceExpenseSetupCreateRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    kind,
                    context_key: &context_key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded_value(data, StatusCode::CREATED),
            Err(error) => error_response(error),
        }
    }

    pub async fn confirm(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let kind_text = value
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let kind = match kind_text.as_str() {
                "chart" => ExpenseSetupKind::Chart,
                "account" => ExpenseSetupKind::Account,
                "period" => ExpenseSetupKind::Period,
                "rate" => ExpenseSetupKind::Rate,
                _ => return Err(invalid("Invalid expense confirmation.")),
            };
            let inner = value
                .get("request")
                .cloned()
                .ok_or_else(|| invalid("Invalid expense confirmation."))?;
            let (context_key, input) =
                parse_envelope(inner, kind, "Invalid expense confirmation.")?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .confirm(FinanceExpenseSetupConfirmationRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    kind,
                    context_key: &context_key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded_value(
                serde_json::to_value(&data).unwrap_or(serde_json::Value::Null),
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn view_handler(
    State(state): State<Arc<FinanceExpenseSetupCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query_present = request.uri().query().is_some_and(|query| !query.is_empty());
    state.view(&headers, &slug, query_present).await
}

async fn create_handler(
    State(state): State<Arc<FinanceExpenseSetupCommandHttpState>>,
    Path((slug, action)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    if action == "confirmations" {
        return state.confirm(&headers, &slug, request).await;
    }
    state.create(&headers, &slug, &action, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_expense_setup_command_http_router(
    targets: Vec<FinanceExpenseSetupCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_expense_setup_command_http_router_with_origin_policy(
        targets,
        FinanceExpenseSetupCommandOriginPolicy::Production,
    )
}

pub fn finance_expense_setup_command_http_router_with_origin_policy(
    targets: Vec<FinanceExpenseSetupCommandHttpTarget>,
    policy: FinanceExpenseSetupCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    use erpx_platform_runtime_server::public::http_support::get;
    let state = FinanceExpenseSetupCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/expense-setup",
            get(view_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/expense-setup/{action}",
            post(create_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "expense-setup-command-1";
    const VALID_CHART: &[u8] = br#"{"expectedVersion":0,"contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","input":{"name":"Main THB Chart","baseCurrency":"THB","accountingBasis":"TFRS"}}"#;

    fn ctx() -> serde_json::Value {
        serde_json::json!({
            "companyId": "company-1",
            "role": "accountant",
            "userId": "user-1",
            "permissions": ["finance.read", "finance.write"],
            "holdingId": "holding-1",
            "branchId": "branch-1",
            "departmentId": "department-1",
            "branchSlug": "main",
            "departmentSlug": "finance",
            "assignmentId": "assignment-1",
            "assignmentVersion": 3,
            "revision": 7,
            "assignmentScopeKind": "holding",
            "modules": ["finance"],
            "expiresAt": 4102444800_i64,
            "sessionId": "session-1"
        })
    }

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        ctx: Mutex<Option<serde_json::Value>>,
    }

    impl FinanceExpenseSetupCommandHttpBackend for Fake {
        fn view<'a>(
            &'a self,
            _request: FinanceExpenseSetupViewRequest<'a>,
        ) -> FinanceExpenseSetupCommandHttpFuture<'a, FinanceExpenseSetupViewBundle> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("view".to_owned());
                let ctx = self.ctx.lock().unwrap().clone().unwrap_or_else(ctx);
                Ok(FinanceExpenseSetupViewBundle {
                    prerequisites: ExpenseSetupView {
                        company_id: "company-1".to_owned(),
                        available: true,
                        configured: Some(false),
                        context_key: Some("ctx".to_owned()),
                        default_currency: Some("THB".to_owned()),
                        currencies: vec!["THB".to_owned()],
                        can_create_chart: true,
                        can_create_account: true,
                        can_create_period: true,
                        can_confirm_rate: false,
                        charts: Vec::new(),
                        accounts: Vec::new(),
                        periods: Vec::new(),
                        rates: Vec::new(),
                        unavailable_reason: None,
                    },
                    mapping: serde_json::json!({"configured": false}),
                    context: ctx,
                })
            })
        }

        fn create<'a>(
            &'a self,
            request: FinanceExpenseSetupCreateRequest<'a>,
        ) -> FinanceExpenseSetupCommandHttpFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("create|{:?}", request.kind));
                Ok(
                    serde_json::json!({"id": format!("chart-{}", request.key.as_str()), "version": 1}),
                )
            })
        }

        fn confirm<'a>(
            &'a self,
            request: FinanceExpenseSetupConfirmationRequest<'a>,
        ) -> FinanceExpenseSetupCommandHttpFuture<'a, ExpenseSetupConfirmationResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("confirm|{:?}", request.kind));
                Ok(ExpenseSetupConfirmationResult {
                    kind: "chart".to_owned(),
                    command_id: request.key.as_str().to_owned(),
                    company_id: "company-1".to_owned(),
                    id: "chart-1".to_owned(),
                    status: "active".to_owned(),
                    version: Some(1),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_expense_setup_command_http_router(vec![FinanceExpenseSetupCommandHttpTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                origin: ORIGIN.into(),
                backend: fake,
            }])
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
    async fn expense_setup_router_view_create_and_rejections() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, body) = http_raw(
            addr,
            &request(
                "GET",
                "/api/v1/holdings/acme/finance/expense-setup",
                None,
                b"",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(body.windows(15).any(|w| w == b"\"prerequisites\""));
        let view: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(view["context"]["companyId"], "company-1");
        assert_eq!(view["context"]["userId"], "user-1");
        assert_eq!(
            view["context"]["permissions"],
            serde_json::json!(["finance.read", "finance.write"])
        );
        assert_eq!(view["context"]["role"], "accountant");
        let mut keys: Vec<&str> = view["context"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["companyId", "permissions", "role", "userId"]);
        for key in [
            "holdingId",
            "branchId",
            "departmentId",
            "branchSlug",
            "departmentSlug",
            "assignmentId",
            "assignmentVersion",
            "revision",
            "assignmentScopeKind",
            "modules",
            "expiresAt",
            "sessionId",
        ] {
            assert!(
                view["context"].get(key).is_none(),
                "{key} must not be exposed"
            );
        }
        assert!(view["data"]["context"].is_null());
        assert!(view["data"]["prerequisites"]["companyId"] == "company-1");

        let (status, body) = http_raw(
            addr,
            &request(
                "GET",
                "/api/v1/holdings/acme/finance/expense-setup?x=1",
                None,
                b"",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"VALIDATION_FAILED","message":"Expense setup uses the current Company without a query selector."}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/expense-setup/charts",
                Some(KEY),
                VALID_CHART,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"chart-expense-setup-command-1","version":1}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/expense-setup/mapping",
                Some(KEY),
                VALID_CHART,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            br#"{"error":{"code":"NOT_FOUND","message":"Expense setup resource not found."}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["view", "create|Chart"]
        );
    }

    #[tokio::test]
    async fn expense_setup_context_forbidden_and_invalid() {
        let mut no_read = ctx();
        no_read["permissions"] = serde_json::json!(["finance.write"]);
        let mut no_user = ctx();
        no_user.as_object_mut().unwrap().remove("userId");
        let mut wrong_co = ctx();
        wrong_co["companyId"] = serde_json::json!("company-2");
        let cases = [
            (
                no_read,
                403,
                &br#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#[..],
            ),
            (
                no_user,
                503,
                &br#"{"error":{"code":"FINANCE_EXPENSE_SETUP_CONTEXT_INVALID","message":"The expense setup context is unavailable."}}"#[..],
            ),
            (
                wrong_co,
                503,
                &br#"{"error":{"code":"FINANCE_EXPENSE_SETUP_CONTEXT_INVALID","message":"The expense setup context is unavailable."}}"#[..],
            ),
        ];
        for (value, want, body) in cases {
            let fake = Arc::new(Fake {
                ctx: Mutex::new(Some(value)),
                ..Fake::default()
            });
            let addr = serve_router(fake).await;
            let (status, got) = http_raw(
                addr,
                &request(
                    "GET",
                    "/api/v1/holdings/acme/finance/expense-setup",
                    None,
                    b"",
                ),
            )
            .await;
            assert_eq!(status, want);
            assert_eq!(got, body);
        }
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceExpenseSetupCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_expense_setup_command_http_router(vec![target(), target()]).is_err());
    }
}
