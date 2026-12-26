//! Owner-local HTTP ingress for the native Finance
//! billing-correction and billing-revision commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/business-bills/{id}/corrections` (201),
//! `POST finance/billing-corrections/{id}/post|reject` (200) and
//! `POST finance/business-bills/{id}/revisions` (201).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the
//! settle-existing purchase decisions, Company scope and the
//! serializable owner unit remain composition responsibilities
//! supplied through the backend trait; the router never mints a
//! session, actor, Company scope or permission.
use super::finance_billing_correction_command::{
    BillingCorrectionDecisionInput, BillingCorrectionInput, BillingRevisionInput,
    DecidedBillingCorrectionRejectResult, PostedBillingCorrectionResult,
    PreparedBillingCorrectionResult, PreparedBusinessBillRevisionResult,
    validate_correction_decision_input, validate_correction_input, validate_revision_input,
};
use super::finance_book_workspace_http::FinanceBookWorkspaceOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 1024 * 1024;

pub type FinanceBillingCorrectionCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceBillingCorrectionCommandResponse<T> {
    pub data: T,
}

pub struct FinanceBillingCorrectionPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub bill_id: &'a str,
    pub input: BillingCorrectionInput,
}

pub struct FinanceBillingCorrectionDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub correction_id: &'a str,
    /// Validated literal: `post` or `reject`.
    pub action: &'static str,
    pub input: BillingCorrectionDecisionInput,
}

pub struct FinanceBillingRevisionPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub bill_id: &'a str,
    pub input: BillingRevisionInput,
}

/// Decide outcome union (post returns the posted correction,
/// reject the rejected stub), mirroring the TS overloads.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum FinanceBillingCorrectionDecideResult {
    Posted(PostedBillingCorrectionResult),
    Rejected(DecidedBillingCorrectionRejectResult),
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceBillingCorrectionCommandHttpBackend: Send + Sync {
    fn prepare_correction<'a>(
        &'a self,
        request: FinanceBillingCorrectionPrepareRequest<'a>,
    ) -> FinanceBillingCorrectionCommandHttpFuture<'a, PreparedBillingCorrectionResult>;
    fn decide_correction<'a>(
        &'a self,
        request: FinanceBillingCorrectionDecideRequest<'a>,
    ) -> FinanceBillingCorrectionCommandHttpFuture<'a, FinanceBillingCorrectionDecideResult>;
    fn prepare_revision<'a>(
        &'a self,
        request: FinanceBillingRevisionPrepareRequest<'a>,
    ) -> FinanceBillingCorrectionCommandHttpFuture<'a, PreparedBusinessBillRevisionResult>;
}

pub struct FinanceBillingCorrectionCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceBillingCorrectionCommandHttpBackend>,
}

pub struct FinanceBillingCorrectionCommandHttpState {
    targets: BTreeMap<(String, String), FinanceBillingCorrectionCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceBillingCorrectionCommandHttpTarget,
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

fn invalid_correction() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the billing correction details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the billing correction decision.",
    )
}

fn invalid_revision() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the billing revision details.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceBookWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceBookWorkspaceOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps
    // to 413, so this exact code pins the status (collection parity).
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

fn bounded<T: Serialize>(body: &FinanceBillingCorrectionCommandResponse<T>, status: StatusCode) -> Response {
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

fn require_fields(
    object: &serde_json::Map<String, serde_json::Value>,
    fields: &[&str],
    error: BusinessError,
) -> Result<(), BusinessError> {
    if fields.iter().all(|key| object.contains_key(*key)) {
        Ok(())
    } else {
        Err(error)
    }
}

impl FinanceBillingCorrectionCommandHttpState {
    pub fn new(
        targets: Vec<FinanceBillingCorrectionCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceBookWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceBillingCorrectionCommandHttpTarget>,
        policy: FinanceBookWorkspaceOriginPolicy,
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
                    "FINANCE_BILLING_CORRECTION_COMMAND_HTTP_CONFIGURATION_INVALID",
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
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller billing correction request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact correction-prepare handler (Router + owner tests).
    pub async fn prepare_correction(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        bill_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_correction)?;
            require_fields(
                object,
                &[
                    "expectedVersion",
                    "invoiceExpectedVersion",
                    "billing",
                    "reason",
                    "number",
                    "periodId",
                    "entryDate",
                ],
                invalid_correction(),
            )?;
            let input: BillingCorrectionInput =
                serde_json::from_value(value).map_err(|_| invalid_correction())?;
            validate_correction_input(&input).map_err(|_| invalid_correction())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    bill_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceBillingCorrectionCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact correction-decide handler (Router + owner tests).
    pub async fn decide_correction(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        correction_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let action = match action {
                "post" => "post",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decision)?;
            require_fields(object, &["expectedVersion", "reason"], invalid_decision())?;
            let input: BillingCorrectionDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_correction_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_correction(FinanceBillingCorrectionDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    correction_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceBillingCorrectionCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact revision-prepare handler (Router + owner tests).
    pub async fn prepare_revision(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        bill_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_revision)?;
            require_fields(
                object,
                &["expectedVersion", "billing", "reason"],
                invalid_revision(),
            )?;
            let input: BillingRevisionInput =
                serde_json::from_value(value).map_err(|_| invalid_revision())?;
            validate_revision_input(&input).map_err(|_| invalid_revision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_revision(FinanceBillingRevisionPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    bill_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceBillingCorrectionCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_correction_handler(
    State(state): State<Arc<FinanceBillingCorrectionCommandHttpState>>,
    Path((slug, bill_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_correction(&headers, &slug, &bill_id, request).await
}

async fn decide_correction_handler(
    State(state): State<Arc<FinanceBillingCorrectionCommandHttpState>>,
    Path((slug, correction_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_correction(&headers, &slug, &correction_id, &action, request)
        .await
}

async fn prepare_revision_handler(
    State(state): State<Arc<FinanceBillingCorrectionCommandHttpState>>,
    Path((slug, bill_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_revision(&headers, &slug, &bill_id, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_billing_correction_command_http_router(
    targets: Vec<FinanceBillingCorrectionCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_billing_correction_command_http_router_with_origin_policy(
        targets,
        FinanceBookWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_billing_correction_command_http_router_with_origin_policy(
    targets: Vec<FinanceBillingCorrectionCommandHttpTarget>,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceBillingCorrectionCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/business-bills/{bill_id}/corrections",
            post(prepare_correction_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/billing-corrections/{correction_id}/{action}",
            post(decide_correction_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/business-bills/{bill_id}/revisions",
            post(prepare_revision_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "billing-correction-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/business-bills/bill-1/corrections";
    const DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/billing-corrections/correction-1/post";
    const REVISION_ROUTE: &str = "/api/v1/holdings/acme/finance/business-bills/bill-1/revisions";
    const VALID_PREPARE: &[u8] = br#"{"expectedVersion":2,"invoiceExpectedVersion":2,"billing":{"invoiceDate":"2026-09-05","dueDate":"2026-09-30"},"reason":"Reviewed correction of agreed price","number":"CREDIT-1","periodId":"period-1","entryDate":"2026-09-05"}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Independent credit review done"}"#;
    const VALID_REVISION: &[u8] = br#"{"expectedVersion":1,"invoiceExpectedVersion":1,"billing":{"invoiceDate":"2026-09-06","dueDate":"2026-09-30"},"reason":"Correct the draft billing"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Mutex<Option<(FailureKind, &'static str, &'static str)>>,
    }

    fn fake_error(fake: &Fake) -> Option<BusinessError> {
        fake.error
            .lock()
            .unwrap()
            .map(|(kind, code, message)| BusinessError::new(kind, code, message))
    }

    impl FinanceBillingCorrectionCommandHttpBackend for Fake {
        fn prepare_correction<'a>(
            &'a self,
            request: FinanceBillingCorrectionPrepareRequest<'a>,
        ) -> FinanceBillingCorrectionCommandHttpFuture<'a, PreparedBillingCorrectionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.bill_id,
                    request.input.number,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(PreparedBillingCorrectionResult {
                    id: "billing-correction-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    result: super::super::finance_business_contract_command::BillingCalculationResult {
                        service_from: "2026-09-01".to_owned(),
                        service_to: "2026-09-30".to_owned(),
                        billing_key: "once-2026-09".to_owned(),
                        subtotal: "80.00".to_owned(),
                        tax: "0.00".to_owned(),
                        total: "80.00".to_owned(),
                        allocations: vec![],
                        items: vec![],
                    },
                    credit_total: "100.00".to_owned(),
                    source_hash: "hash-1".to_owned(),
                })
            })
        }

        fn decide_correction<'a>(
            &'a self,
            request: FinanceBillingCorrectionDecideRequest<'a>,
        ) -> FinanceBillingCorrectionCommandHttpFuture<'a, FinanceBillingCorrectionDecideResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.correction_id,
                    request.action,
                    request.input.expected_version,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(FinanceBillingCorrectionDecideResult::Posted(
                    PostedBillingCorrectionResult {
                        id: request.correction_id.to_owned(),
                        status: "posted".to_owned(),
                        version: (request.input.expected_version + 1) as i64,
                        credit_journal_id: "journal-credit".to_owned(),
                        replacement_bill_id: "business-bill-replacement".to_owned(),
                        credited_minor: 6000,
                        refund_minor: 4000,
                        refund_id: Some("refund-correction-1".to_owned()),
                    },
                ))
            })
        }

        fn prepare_revision<'a>(
            &'a self,
            request: FinanceBillingRevisionPrepareRequest<'a>,
        ) -> FinanceBillingCorrectionCommandHttpFuture<'a, PreparedBusinessBillRevisionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "revision|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.bill_id,
                    request.input.expected_version,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(PreparedBusinessBillRevisionResult {
                    id: "business-bill-1".to_owned(),
                    invoice_id: Some("invoice-1".to_owned()),
                    source_hash: "hash-2".to_owned(),
                    result: super::super::finance_business_contract_command::BillingCalculationResult {
                        service_from: "2026-09-01".to_owned(),
                        service_to: "2026-09-30".to_owned(),
                        billing_key: "once-2026-09".to_owned(),
                        subtotal: "90.00".to_owned(),
                        tax: "0.00".to_owned(),
                        total: "90.00".to_owned(),
                        allocations: vec![],
                        items: vec![],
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
        let router = finance_billing_correction_command_http_router(vec![
            FinanceBillingCorrectionCommandHttpTarget {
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
        fn target() -> FinanceBillingCorrectionCommandHttpTarget {
            FinanceBillingCorrectionCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_billing_correction_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_billing_correction_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_BILLING_CORRECTION_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn correction_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, head, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"billing-correction-1","status":"draft","version":1,"result":{"serviceFrom":"2026-09-01","serviceTo":"2026-09-30","billingKey":"once-2026-09","subtotal":"80.00","tax":"0.00","total":"80.00","allocations":[],"items":[]},"creditTotal":"100.00","sourceHash":"hash-1"}}"#
        );
        let (status, head, body) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"correction-1","status":"posted","version":2,"creditJournalId":"journal-credit","replacementBillId":"business-bill-replacement","creditedMinor":6000,"refundMinor":4000,"refundId":"refund-correction-1"}}"#
        );
        let (status, _head, _body) = http_raw(
            addr,
            &request(REVISION_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_REVISION),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "prepare|acme.example.com|acme|billing-correction-1|bill-1|CREDIT-1",
                "decide|acme.example.com|billing-correction-1|correction-1|post|1",
                "revision|acme.example.com|billing-correction-1|bill-1|1",
            ]
        );
    }

    #[tokio::test]
    async fn correction_router_transport_errors_pin_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let not_found = exact_error("NOT_FOUND", "Not found.");
        let action_not_found = exact_error("NOT_FOUND", "Finance resource not found.");
        let origin_forbidden = exact_error("ORIGIN_FORBIDDEN", "Use the application origin.");
        let key_required = exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
        let key_invalid = exact_error(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        );
        let invalid_correction =
            exact_error("VALIDATION_FAILED", "Review the billing correction details.");
        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_PREPARE),
                422,
                key_required.clone(),
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some("bad key!"),
                    VALID_PREPARE,
                ),
                422,
                key_invalid.clone(),
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some("https://evil.example.com"),
                    Some(KEY),
                    VALID_PREPARE,
                ),
                403,
                origin_forbidden.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/other/finance/business-bills/bill-1/corrections",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_PREPARE,
                ),
                404,
                not_found.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/acme/finance/billing-corrections/correction-1/bogus",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                404,
                action_not_found.clone(),
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"expectedVersion":2,"billing":{"invoiceDate":"2026-09-05","dueDate":"2026-09-30"},"reason":"x"}"#,
                ),
                422,
                invalid_correction.clone(),
            ),
        ];
        for (raw, want_status, want_body) in cases {
            let (status, _head, body) = http_raw(addr, &raw).await;
            assert_eq!(status, want_status, "{}", String::from_utf8_lossy(&body));
            assert_eq!(body, want_body.as_bytes());
        }
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}
