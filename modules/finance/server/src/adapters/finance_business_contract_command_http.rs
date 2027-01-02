//! Owner-local HTTP ingress for the native Finance
//! business-contract commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/business-contracts` (201),
//! `POST finance/business-contracts/{id}/approve|reject|cancel`
//! (200) and `POST finance/business-contracts/{id}/bill` (201).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.advanced` purchase decisions, Company scope and
//! the serializable owner unit (including
//! `lock_finance_business_contract_command_sources` and the
//! command services in `finance_business_contract_command`)
//! remain composition responsibilities supplied through the
//! backend trait; the router never mints a session, actor,
//! Company scope or permission.
use super::finance_business_contract_command::{
    BusinessBillingInput, BusinessContractDecisionInput, BusinessContractInput,
    DecidedBusinessContractResult, PreparedBusinessBillingResult,
    PreparedBusinessContractResult, validate_billing_input, validate_contract_input,
    validate_decision_input,
};
use super::finance_business_contract_workspace_http::FinanceBusinessContractWorkspaceOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 1024 * 1024;

pub type FinanceBusinessContractCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceBusinessContractCommandResponse<T> {
    pub data: T,
}

pub struct FinanceBusinessContractPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BusinessContractInput,
}

pub struct FinanceBusinessContractDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub contract_id: &'a str,
    /// Validated literal: `approve`, `reject` or `cancel`.
    pub action: &'static str,
    pub input: BusinessContractDecisionInput,
}

pub struct FinanceBusinessContractBillRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub contract_id: &'a str,
    pub input: BusinessBillingInput,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The backend resolves the full selected WorkContext (including
/// the write/approve grants, the advanced purchase decisions and
/// the Company scope), locks the business-contract sources, and
/// runs the matching command service on that unit.
pub trait FinanceBusinessContractCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceBusinessContractPrepareRequest<'a>,
    ) -> FinanceBusinessContractCommandHttpFuture<'a, PreparedBusinessContractResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceBusinessContractDecideRequest<'a>,
    ) -> FinanceBusinessContractCommandHttpFuture<'a, DecidedBusinessContractResult>;
    fn bill<'a>(
        &'a self,
        request: FinanceBusinessContractBillRequest<'a>,
    ) -> FinanceBusinessContractCommandHttpFuture<'a, PreparedBusinessBillingResult>;
}

pub struct FinanceBusinessContractCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceBusinessContractCommandHttpBackend>,
}

pub struct FinanceBusinessContractCommandHttpState {
    targets: BTreeMap<(String, String), FinanceBusinessContractCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceBusinessContractCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Finance resource not found.",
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

fn invalid_prepare() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the business contract details.",
    )
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the business contract decision.",
    )
}

fn invalid_bill() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the billing details.")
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
    policy: FinanceBusinessContractWorkspaceOriginPolicy,
) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceBusinessContractWorkspaceOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to
    // 413, so this exact code pins the status (collection parity).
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

fn bounded<T: Serialize>(
    body: &FinanceBusinessContractCommandResponse<T>,
    status: StatusCode,
) -> Response {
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

impl FinanceBusinessContractCommandHttpState {
    pub fn new(
        targets: Vec<FinanceBusinessContractCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceBusinessContractWorkspaceOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceBusinessContractCommandHttpTarget>,
        policy: FinanceBusinessContractWorkspaceOriginPolicy,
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
                    "FINANCE_BUSINESS_CONTRACT_COMMAND_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self { targets: configured })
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
        // Present-but-malformed keys keep the retained commit error.
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_value(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT).await.map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller contract request.")
        })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact prepare handler used by both the Router and owner tests.
    pub async fn prepare(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            // Every schema field without a Zod default is required,
            // so a missing key must not default silently (Zod
            // rejects the absent field). `taxBps` defaults to 0 and
            // `dimensions` to {} in the schema.
            let object = value.as_object().ok_or_else(invalid_prepare)?;
            if ![
                "chartId",
                "partyId",
                "number",
                "name",
                "currency",
                "startDate",
                "endDate",
                "reason",
                "cycle",
                "pricing",
                "receivableAccountId",
                "deferredAccountId",
                "obligations",
            ]
            .iter()
            .all(|key| object.contains_key(*key))
            {
                return Err(invalid_prepare());
            }
            let input: BusinessContractInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_contract_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceBusinessContractPrepareRequest {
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
            Ok(data) => bounded(
                &FinanceBusinessContractCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler used by both the Router and owner tests.
    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        contract_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let action = match action {
                "approve" => "approve",
                "reject" => "reject",
                "cancel" => "cancel",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decide)?;
            if !["expectedVersion", "reason"]
                .iter()
                .all(|key| object.contains_key(*key))
            {
                return Err(invalid_decide());
            }
            let input: BusinessContractDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_decision_input(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceBusinessContractDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    contract_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceBusinessContractCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact billing handler used by both the Router and owner tests.
    pub async fn bill(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        contract_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_bill)?;
            // `month` is schema-optional (required later by the
            // billing calculation for non-once cycles);
            // `usageUnits`/`usageEvidence` default in the schema.
            if !["expectedVersion", "invoiceDate", "dueDate"]
                .iter()
                .all(|key| object.contains_key(*key))
            {
                return Err(invalid_bill());
            }
            let input: BusinessBillingInput =
                serde_json::from_value(value).map_err(|_| invalid_bill())?;
            validate_billing_input(&input).map_err(|_| invalid_bill())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .bill(FinanceBusinessContractBillRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    contract_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceBusinessContractCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceBusinessContractCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceBusinessContractCommandHttpState>>,
    Path((slug, contract_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &contract_id, &action, request)
        .await
}

async fn bill_handler(
    State(state): State<Arc<FinanceBusinessContractCommandHttpState>>,
    Path((slug, contract_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.bill(&headers, &slug, &contract_id, request).await
}

/// Owner-local router; composition mounts it on the private native
/// API. The static `bill` segment wins over the `{action}` decide
/// segment, mirroring the retained classifier order.
pub fn finance_business_contract_command_http_router(
    targets: Vec<FinanceBusinessContractCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_business_contract_command_http_router_with_origin_policy(
        targets,
        FinanceBusinessContractWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_business_contract_command_http_router_with_origin_policy(
    targets: Vec<FinanceBusinessContractCommandHttpTarget>,
    policy: FinanceBusinessContractWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceBusinessContractCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/business-contracts",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/business-contracts/{contract_id}/{action}",
            post(decide_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/business-contracts/{contract_id}/bill",
            post(bill_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::finance_business_contract_command::{
        BillingAllocationResult, BillingCalculationResult, RecognitionItemResult,
    };
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "business-contract-command-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/business-contracts";
    const DECIDE_ROUTE: &str =
        "/api/v1/holdings/acme/finance/business-contracts/contract-1/approve";
    const CANCEL_ROUTE: &str =
        "/api/v1/holdings/acme/finance/business-contracts/contract-1/cancel";
    const BILL_ROUTE: &str = "/api/v1/holdings/acme/finance/business-contracts/contract-1/bill";
    const UNKNOWN_ROUTE: &str =
        "/api/v1/holdings/acme/finance/business-contracts/contract-1/bogus";
    const VALID_PREPARE: &[u8] = br#"{"chartId":"chart","partyId":"customer","number":"SERVICE-1","name":"Signed monthly service","currency":"THB","startDate":"2026-09-16","endDate":"2026-10-31","reason":"Signed independent service evidence","cycle":"monthly","pricing":{"kind":"flat","amount":"100.01"},"receivableAccountId":"ar","deferredAccountId":"def","obligations":[{"key":"support","name":"Support","standalonePrice":"3.00","revenueAccountId":"rev","mode":"monthly"},{"key":"delivery","name":"Delivery","standalonePrice":"1.00","revenueAccountId":"rev","mode":"point"}]}"#;
    const VALID_DECIDE: &[u8] =
        br#"{"expectedVersion":1,"reason":"Independent current source approval"}"#;
    const VALID_BILL: &[u8] = br#"{"expectedVersion":2,"month":"2026-09","invoiceDate":"2026-09-16","dueDate":"2026-09-30"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceBusinessContractCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceBusinessContractPrepareRequest<'a>,
        ) -> FinanceBusinessContractCommandHttpFuture<'a, PreparedBusinessContractResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.number,
                    request.input.chart_id,
                ));
                Ok(PreparedBusinessContractResult {
                    id: "business-contract-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    edition: 1,
                    source_hash: "hash".to_owned(),
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceBusinessContractDecideRequest<'a>,
        ) -> FinanceBusinessContractCommandHttpFuture<'a, DecidedBusinessContractResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}",
                    request.key.as_str(),
                    request.contract_id,
                    request.action,
                    request.input.expected_version,
                ));
                Ok(DecidedBusinessContractResult {
                    id: request.contract_id.to_owned(),
                    status: "active".to_owned(),
                    version: i64::try_from(request.input.expected_version + 1).unwrap_or(i64::MAX),
                })
            })
        }

        fn bill<'a>(
            &'a self,
            request: FinanceBusinessContractBillRequest<'a>,
        ) -> FinanceBusinessContractCommandHttpFuture<'a, PreparedBusinessBillingResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "bill|{}|{}|{}",
                    request.key.as_str(),
                    request.contract_id,
                    request.input.invoice_date,
                ));
                Ok(PreparedBusinessBillingResult {
                    id: "business-bill-1".to_owned(),
                    invoice_id: Some("invoice-1".to_owned()),
                    source_hash: "hash".to_owned(),
                    result: BillingCalculationResult {
                        service_from: "2026-09-16".to_owned(),
                        service_to: "2026-09-30".to_owned(),
                        billing_key: "2026-09".to_owned(),
                        subtotal: "50.01".to_owned(),
                        tax: "0.00".to_owned(),
                        total: "50.01".to_owned(),
                        allocations: vec![BillingAllocationResult {
                            key: "support".to_owned(),
                            amount: "37.51".to_owned(),
                        }],
                        items: vec![RecognitionItemResult {
                            key: "support:2026-09-30".to_owned(),
                            obligation_key: "support".to_owned(),
                            name: "Support".to_owned(),
                            date: "2026-09-30".to_owned(),
                            account_id: "rev".to_owned(),
                            amount: "37.51".to_owned(),
                        }],
                    },
                    status: "draft".to_owned(),
                })
            })
        }
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_business_contract_command_http_router(vec![
                FinanceBusinessContractCommandHttpTarget {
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

    fn assert_secured(head: &str) {
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    }

    fn request(
        route: &str,
        host: Option<&str>,
        origin: Option<&str>,
        key: Option<&str>,
        body: &[u8],
    ) -> Vec<u8> {
        let host = host.map_or_else(String::new, |value| format!("Host: {value}\r\n"));
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\n{host}{origin}{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[test]
    fn router_constructs_and_rejects_bad_targets() {
        fn target() -> FinanceBusinessContractCommandHttpTarget {
            FinanceBusinessContractCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_business_contract_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_business_contract_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_BUSINESS_CONTRACT_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn prepare_decide_and_bill_routes_serve_typed_results() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, head, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            String::from_utf8_lossy(&body),
            r#"{"data":{"id":"business-contract-1","status":"draft","version":1,"edition":1,"sourceHash":"hash"}}"#
        );
        let (status, head, body) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            String::from_utf8_lossy(&body),
            r#"{"data":{"id":"contract-1","status":"active","version":2}}"#
        );
        let (status, _, body) = http_raw(
            addr,
            &request(CANCEL_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert!(String::from_utf8_lossy(&body).contains("\"id\":\"contract-1\""));
        let (status, head, body) = http_raw(
            addr,
            &request(BILL_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_BILL),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert!(String::from_utf8_lossy(&body).contains("\"subtotal\":\"50.01\""));
        let seen = fake.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 4);
        assert!(seen[0].starts_with("prepare|acme.example.com|acme|"));
        assert!(seen[1].starts_with("decide|"));
        assert!(seen[1].contains("|approve|"));
        assert!(seen[2].contains("|cancel|"));
        assert!(seen[3].starts_with("bill|"));
    }

    #[tokio::test]
    async fn transport_gates_match_retained_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, _, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        );
        let (status, _, body) = http_raw(
            addr,
            &request(
                PREPARE_ROUTE,
                Some(HOST),
                Some("https://evil.example.com"),
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("ORIGIN_FORBIDDEN", "Use the application origin.")
        );
        let (status, _, body) = http_raw(
            addr,
            &request(UNKNOWN_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("NOT_FOUND", "Finance resource not found.")
        );
        let (status, _, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), br#"{"chartId":"chart"}"#),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("VALIDATION_FAILED", "Review the business contract details.")
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}
