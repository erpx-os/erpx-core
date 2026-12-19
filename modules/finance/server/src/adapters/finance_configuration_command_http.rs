//! Owner-local HTTP ingress for the native Finance configuration creates.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/parties|tax-codes|budgets|leases|loans|revenue-contracts|revenue-obligations`
//! (all 201). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate. The Account
//! session, permissions, purchase decisions, Company scope and the
//! serializable owner unit (including
//! `lock_finance_configuration_command_sources` and the command
//! services in `finance_configuration_command`) remain composition
//! responsibilities supplied through the backend trait.
use super::finance_configuration_command::{
    BudgetInput, BudgetResult, LeaseInput, LeaseResult, LoanInput, LoanResult, PartyInput,
    PartyResult, RevenueContractInput, RevenueContractResult, RevenueObligationInput,
    RevenueObligationResult, TaxCodeInput, TaxCodeResult, validate_budget_input,
    validate_lease_input, validate_loan_input, validate_party_input,
    validate_revenue_contract_input, validate_revenue_obligation_input, validate_tax_code_input,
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

pub type FinanceConfigurationCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceConfigurationCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceConfigurationCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceConfigurationCreateRequest<'a, T> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: T,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceConfigurationCommandHttpBackend: Send + Sync {
    fn create_party<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, PartyInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, PartyResult>;
    fn create_tax_code<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, TaxCodeInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, TaxCodeResult>;
    fn create_budget<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, BudgetInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, BudgetResult>;
    fn create_lease<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, LeaseInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, LeaseResult>;
    fn create_loan<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, LoanInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, LoanResult>;
    fn create_revenue_contract<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, RevenueContractInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, RevenueContractResult>;
    fn create_revenue_obligation<'a>(
        &'a self,
        request: FinanceConfigurationCreateRequest<'a, RevenueObligationInput>,
    ) -> FinanceConfigurationCommandHttpFuture<'a, RevenueObligationResult>;
}

pub struct FinanceConfigurationCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceConfigurationCommandHttpBackend>,
}

pub struct FinanceConfigurationCommandHttpState {
    targets: BTreeMap<(String, String), FinanceConfigurationCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceConfigurationCommandHttpTarget,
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

fn valid_origin(origin: &str, host: &str, policy: FinanceConfigurationCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceConfigurationCommandOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(body: &FinanceConfigurationCommandResponse<T>) -> Response {
    let mut response = (StatusCode::CREATED, Json(body)).into_response();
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

impl FinanceConfigurationCommandHttpState {
    pub fn new(targets: Vec<FinanceConfigurationCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceConfigurationCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceConfigurationCommandHttpTarget>,
        policy: FinanceConfigurationCommandOriginPolicy,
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
                    "FINANCE_CONFIGURATION_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller configuration request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn create_party(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: PartyInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid party."))?;
            validate_party_input(&input).map_err(|_| invalid("Invalid party."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_party(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_tax_code(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: TaxCodeInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid tax code."))?;
            validate_tax_code_input(&input).map_err(|_| invalid("Invalid tax code."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_tax_code(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_budget(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: BudgetInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid budget."))?;
            validate_budget_input(&input).map_err(|_| invalid("Invalid budget."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_budget(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_lease(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: LeaseInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid lease."))?;
            validate_lease_input(&input).map_err(|_| invalid("Invalid lease."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_lease(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_loan(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: LoanInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid loan."))?;
            validate_loan_input(&input).map_err(|_| invalid("Invalid loan."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_loan(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_revenue_contract(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: RevenueContractInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid revenue contract."))?;
            validate_revenue_contract_input(&input)
                .map_err(|_| invalid("Invalid revenue contract."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_revenue_contract(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_revenue_obligation(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: RevenueObligationInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid revenue obligation."))?;
            validate_revenue_obligation_input(&input)
                .map_err(|_| invalid("Invalid revenue obligation."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_revenue_obligation(FinanceConfigurationCreateRequest {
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
            Ok(data) => bounded(&FinanceConfigurationCommandResponse { data }),
            Err(error) => error_response(error),
        }
    }
}

macro_rules! create_handler {
    ($name:ident, $method:ident) => {
        async fn $name(
            State(state): State<Arc<FinanceConfigurationCommandHttpState>>,
            Path(slug): Path<String>,
            request: Request,
        ) -> Response {
            let headers = request.headers().clone();
            state.$method(&headers, &slug, request).await
        }
    };
}

create_handler!(party_handler, create_party);
create_handler!(tax_code_handler, create_tax_code);
create_handler!(budget_handler, create_budget);
create_handler!(lease_handler, create_lease);
create_handler!(loan_handler, create_loan);
create_handler!(revenue_contract_handler, create_revenue_contract);
create_handler!(revenue_obligation_handler, create_revenue_obligation);

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_configuration_command_http_router(
    targets: Vec<FinanceConfigurationCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_configuration_command_http_router_with_origin_policy(
        targets,
        FinanceConfigurationCommandOriginPolicy::Production,
    )
}

pub fn finance_configuration_command_http_router_with_origin_policy(
    targets: Vec<FinanceConfigurationCommandHttpTarget>,
    policy: FinanceConfigurationCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceConfigurationCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/parties",
            post(party_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-codes",
            post(tax_code_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/budgets",
            post(budget_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/leases",
            post(lease_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/loans",
            post(loan_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/revenue-contracts",
            post(revenue_contract_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/revenue-obligations",
            post(revenue_obligation_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "configuration-command-1";

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceConfigurationCommandHttpBackend for Fake {
        fn create_party<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, PartyInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, PartyResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "party|{}|{}",
                    request.key.as_str(),
                    request.input.code
                ));
                Ok(PartyResult {
                    id: "party-1".to_owned(),
                    kind: request.input.kind.clone(),
                    code: request.input.code.clone(),
                    name: request.input.name.clone(),
                    currency: "THB".to_owned(),
                    tax_registration: None,
                    payment_terms_days: 30,
                    credit_limit: "0".to_owned(),
                    credit_limit_minor: 0,
                })
            })
        }

        fn create_tax_code<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, TaxCodeInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, TaxCodeResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("tax-code|{}", request.input.code));
                Ok(TaxCodeResult {
                    id: "tax-code-1".to_owned(),
                    code: request.input.code.clone(),
                    name: request.input.name.clone(),
                    rate: request.input.rate.clone(),
                    recoverable: "1".to_owned(),
                    effective_from: request.input.effective_from.clone(),
                    effective_to: None,
                    rate_micros: 70_000,
                    recoverable_micros: 1_000_000,
                })
            })
        }

        fn create_budget<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, BudgetInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, BudgetResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("budget|{}", request.input.fiscal_year));
                Ok(BudgetResult {
                    id: "budget-1".to_owned(),
                    name: request.input.name.clone(),
                    fiscal_year: request.input.fiscal_year,
                    currency: "THB".to_owned(),
                    status: "draft".to_owned(),
                })
            })
        }

        fn create_lease<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, LeaseInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, LeaseResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("lease|{}", request.input.lease_number));
                Ok(LeaseResult {
                    id: "lease-1".to_owned(),
                    status: "draft".to_owned(),
                    payment: request.input.payment.clone(),
                })
            })
        }

        fn create_loan<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, LoanInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, LoanResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("loan|{}", request.input.loan_number));
                Ok(LoanResult {
                    id: "loan-1".to_owned(),
                    status: "draft".to_owned(),
                    principal: request.input.principal.clone(),
                })
            })
        }

        fn create_revenue_contract<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, RevenueContractInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, RevenueContractResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("contract|{}", request.input.contract_number));
                Ok(RevenueContractResult {
                    id: "contract-1".to_owned(),
                    status: "draft".to_owned(),
                    transaction_price: request.input.transaction_price.clone(),
                })
            })
        }

        fn create_revenue_obligation<'a>(
            &'a self,
            request: FinanceConfigurationCreateRequest<'a, RevenueObligationInput>,
        ) -> FinanceConfigurationCommandHttpFuture<'a, RevenueObligationResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("obligation|{}", request.input.contract_id));
                Ok(RevenueObligationResult {
                    id: "obligation-1".to_owned(),
                    status: "pending".to_owned(),
                    allocated: request.input.allocated.clone(),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_configuration_command_http_router(vec![
            FinanceConfigurationCommandHttpTarget {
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

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, String, Vec<u8>) {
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
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, head, body)
    }

    fn request(route: &str, key: Option<&str>, body: &[u8]) -> Vec<u8> {
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn configuration_router_success_pins_statuses_and_shapes() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/parties",
                Some(KEY),
                br#"{"kind":"customer","code":"C-1","name":"Acme","currency":"THB"}"#,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert_eq!(
            body,
            br#"{"data":{"id":"party-1","kind":"customer","code":"C-1","name":"Acme","currency":"THB","paymentTermsDays":30,"creditLimit":"0","creditLimitMinor":0}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-codes",
                Some(KEY),
                br#"{"code":"VAT7","name":"VAT 7%","rate":"0.07","effectiveFrom":"2025-01-01"}"#,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"tax-code-1","code":"VAT7","name":"VAT 7%","rate":"0.07","recoverable":"1","effectiveFrom":"2025-01-01","rateMicros":70000,"recoverableMicros":1000000}}"#
        );

        let (status, _head, _body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/budgets",
                Some(KEY),
                br#"{"name":"FY2025","fiscalYear":2025,"currency":"THB"}"#,
            ),
        )
        .await;
        assert_eq!(status, 201);

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "party|configuration-command-1|C-1",
                "tax-code|VAT7",
                "budget|2025",
            ]
        );
    }

    #[tokio::test]
    async fn configuration_router_transport_errors_pin_codes() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/parties",
                None,
                br#"{"kind":"customer","code":"C-1","name":"Acme","currency":"THB"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceConfigurationCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_configuration_command_http_router(vec![target(), target()]).is_err());
    }
}
