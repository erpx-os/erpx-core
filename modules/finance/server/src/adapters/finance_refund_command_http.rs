//! Owner-local HTTP ingress for the native Finance refund commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/refunds/{id}/approve` (200),
//! `POST finance/refunds/{id}/instructions` (201),
//! `POST finance/refund-instructions/export` (200),
//! `POST finance/refund-instructions/{id}/bank-evidence` (201),
//! `POST finance/refund-instructions/{id}/confirm` (200) and
//! `POST finance/refund-instructions/{id}/exception` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, permissions, treasury scope, purchase decisions, Company
//! scope, cross-owner ports and the serializable owner unit (including
//! `lock_finance_refund_command_sources` and the command service in
//! `finance_refund_command`) remain composition responsibilities
//! supplied through the backend trait; the router never mints a
//! session, actor, Company scope or permission.
use super::finance_refund_command::{
    RefundApprovalInput, RefundApproveResult, RefundBankEvidenceInput, RefundConfirmResult,
    RefundConfirmationInput, RefundExceptionInput, RefundExceptionResult, RefundExportInput,
    RefundExportResult, RefundInstructionInput, RefundPrepareResult, validate_approval_input,
    validate_bank_evidence_input, validate_confirmation_input, validate_exception_input,
    validate_export_input, validate_instruction_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceRefundCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceRefundCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceRefundCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceRefundApproveRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub obligation_id: &'a str,
    pub input: RefundApprovalInput,
}

pub struct FinanceRefundPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub obligation_id: &'a str,
    pub input: RefundInstructionInput,
}

pub struct FinanceRefundExportRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: RefundExportInput,
}

pub struct FinanceRefundBankEvidenceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub instruction_id: &'a str,
    pub input: RefundBankEvidenceInput,
}

pub struct FinanceRefundConfirmRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub instruction_id: &'a str,
    pub input: RefundConfirmationInput,
}

pub struct FinanceRefundExceptionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub instruction_id: &'a str,
    pub input: RefundExceptionInput,
}

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceRefundCommandHttpBackend: Send + Sync {
    fn approve<'a>(
        &'a self,
        request: FinanceRefundApproveRequest<'a>,
    ) -> FinanceRefundCommandHttpFuture<'a, RefundApproveResult>;
    fn prepare<'a>(
        &'a self,
        request: FinanceRefundPrepareRequest<'a>,
    ) -> FinanceRefundCommandHttpFuture<'a, RefundPrepareResult>;
    fn export<'a>(
        &'a self,
        request: FinanceRefundExportRequest<'a>,
    ) -> FinanceRefundCommandHttpFuture<'a, RefundExportResult>;
    fn bank_evidence<'a>(
        &'a self,
        request: FinanceRefundBankEvidenceRequest<'a>,
    ) -> FinanceRefundCommandHttpFuture<'a, Value>;
    fn confirm<'a>(
        &'a self,
        request: FinanceRefundConfirmRequest<'a>,
    ) -> FinanceRefundCommandHttpFuture<'a, RefundConfirmResult>;
    fn exception<'a>(
        &'a self,
        request: FinanceRefundExceptionRequest<'a>,
    ) -> FinanceRefundCommandHttpFuture<'a, RefundExceptionResult>;
}

pub struct FinanceRefundCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceRefundCommandHttpBackend>,
}

pub struct FinanceRefundCommandHttpState {
    targets: BTreeMap<(String, String), FinanceRefundCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceRefundCommandHttpTarget,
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

fn valid_origin(origin: &str, host: &str, policy: FinanceRefundCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceRefundCommandOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to 413.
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

fn bounded<T: Serialize>(body: &FinanceRefundCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceRefundCommandHttpState {
    pub fn new(targets: Vec<FinanceRefundCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceRefundCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceRefundCommandHttpTarget>,
        policy: FinanceRefundCommandOriginPolicy,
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
                    "FINANCE_REFUND_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller refund request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn approve(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        obligation_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "approve" {
                return Err(action_not_found());
            }
            let input: RefundApprovalInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the refund approval details."))?;
            validate_approval_input(&input)
                .map_err(|_| invalid("Review the refund approval details."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .approve(FinanceRefundApproveRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    obligation_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceRefundCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn prepare(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        obligation_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "instructions" {
                return Err(action_not_found());
            }
            let input: RefundInstructionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the refund instruction details."))?;
            validate_instruction_input(&input)
                .map_err(|_| invalid("Review the refund instruction details."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceRefundPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    obligation_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceRefundCommandResponse { data }, StatusCode::CREATED),
            Err(error) => error_response(error),
        }
    }

    pub async fn export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: RefundExportInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the refund export selection."))?;
            validate_export_input(&input)
                .map_err(|_| invalid("Review the refund export selection."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .export(FinanceRefundExportRequest {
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
            Ok(data) => bounded(&FinanceRefundCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn bank_evidence(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        instruction_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "bank-evidence" {
                return Err(action_not_found());
            }
            let input: RefundBankEvidenceInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the refund bank evidence details."))?;
            validate_bank_evidence_input(&input)
                .map_err(|_| invalid("Review the refund bank evidence details."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .bank_evidence(FinanceRefundBankEvidenceRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    instruction_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceRefundCommandResponse { data }, StatusCode::CREATED),
            Err(error) => error_response(error),
        }
    }

    pub async fn confirm(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        instruction_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "confirm" {
                return Err(action_not_found());
            }
            let input: RefundConfirmationInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the refund confirmation details."))?;
            validate_confirmation_input(&input)
                .map_err(|_| invalid("Review the refund confirmation details."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .confirm(FinanceRefundConfirmRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    instruction_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceRefundCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn exception(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        instruction_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "exception" {
                return Err(action_not_found());
            }
            let input: RefundExceptionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the refund exception details."))?;
            validate_exception_input(&input)
                .map_err(|_| invalid("Review the refund exception details."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .exception(FinanceRefundExceptionRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    instruction_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceRefundCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn refunds_action_handler(
    State(state): State<Arc<FinanceRefundCommandHttpState>>,
    Path((slug, obligation_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match action.as_str() {
        "approve" => {
            state
                .approve(&headers, &slug, &obligation_id, &action, request)
                .await
        }
        "instructions" => {
            state
                .prepare(&headers, &slug, &obligation_id, &action, request)
                .await
        }
        _ => error_response(action_not_found()),
    }
}

async fn export_handler(
    State(state): State<Arc<FinanceRefundCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.export(&headers, &slug, request).await
}

async fn instruction_action_handler(
    State(state): State<Arc<FinanceRefundCommandHttpState>>,
    Path((slug, instruction_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match action.as_str() {
        "bank-evidence" => {
            state
                .bank_evidence(&headers, &slug, &instruction_id, &action, request)
                .await
        }
        "confirm" => {
            state
                .confirm(&headers, &slug, &instruction_id, &action, request)
                .await
        }
        "exception" => {
            state
                .exception(&headers, &slug, &instruction_id, &action, request)
                .await
        }
        _ => error_response(action_not_found()),
    }
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_refund_command_http_router(
    targets: Vec<FinanceRefundCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_refund_command_http_router_with_origin_policy(
        targets,
        FinanceRefundCommandOriginPolicy::Production,
    )
}

pub fn finance_refund_command_http_router_with_origin_policy(
    targets: Vec<FinanceRefundCommandHttpTarget>,
    policy: FinanceRefundCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceRefundCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/refunds/{obligation_id}/{action}",
            post(refunds_action_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/refund-instructions/export",
            post(export_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/refund-instructions/{instruction_id}/{action}",
            post(instruction_action_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "refund-command-1";
    const VALID_APPROVE: &[u8] =
        br#"{"expectedVersion":1,"reason":"Beneficiary confirmed.","beneficiaryName":"Somsri","beneficiaryAccount":"123-456"}"#;
    const VALID_PREPARE: &[u8] =
        br#"{"expectedVersion":2,"amount":"100.00","plannedDate":"2025-01-15","bankAccount":"cash-1","cashAccountId":"cash-1"}"#;
    const VALID_EXPORT: &[u8] = br#"{"instructions":[{"id":"instr-1","expectedVersion":1}]}"#;
    const VALID_CONFIRM: &[u8] =
        br#"{"expectedVersion":2,"bankTransactionId":"txn-1","bankVersion":1,"periodId":"period-1","bankReference":"REF-1","evidence":"Bank matched."}"#;
    const VALID_EXCEPTION: &[u8] =
        br#"{"expectedVersion":2,"outcome":"unknown","evidence":"Bank outcome unknown."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceRefundCommandHttpBackend for Fake {
        fn approve<'a>(
            &'a self,
            request: FinanceRefundApproveRequest<'a>,
        ) -> FinanceRefundCommandHttpFuture<'a, RefundApproveResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "approve|{}|{}",
                    request.obligation_id, request.input.expected_version
                ));
                Ok(RefundApproveResult {
                    id: request.obligation_id.to_owned(),
                    status: "approved".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn prepare<'a>(
            &'a self,
            request: FinanceRefundPrepareRequest<'a>,
        ) -> FinanceRefundCommandHttpFuture<'a, RefundPrepareResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}",
                    request.obligation_id, request.input.amount
                ));
                Ok(RefundPrepareResult {
                    id: format!("refund-instruction-{}", request.key.as_str()),
                    obligation_id: request.obligation_id.to_owned(),
                    status: "prepared".to_owned(),
                    version: 1,
                })
            })
        }

        fn export<'a>(
            &'a self,
            request: FinanceRefundExportRequest<'a>,
        ) -> FinanceRefundCommandHttpFuture<'a, RefundExportResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("export|{}", request.input.instructions.len()));
                Ok(RefundExportResult {
                    id: request.key.as_str().to_owned(),
                    format: "csv".to_owned(),
                    content: "\"instruction_id\"\r\n\"instr-1\"".to_owned(),
                    sha256: "abc".to_owned(),
                    rows: 1,
                    confirmation_required: true,
                })
            })
        }

        fn bank_evidence<'a>(
            &'a self,
            request: FinanceRefundBankEvidenceRequest<'a>,
        ) -> FinanceRefundCommandHttpFuture<'a, Value> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "bank-evidence|{}|{}",
                    request.instruction_id, request.input.statement_number
                ));
                Ok(serde_json::json!({
                    "id": format!("statement-{}", request.key.as_str()),
                    "imported": 1,
                    "status": "imported",
                    "bankTransactionId": format!("bankrow-{}-0", request.key.as_str()),
                }))
            })
        }

        fn confirm<'a>(
            &'a self,
            request: FinanceRefundConfirmRequest<'a>,
        ) -> FinanceRefundCommandHttpFuture<'a, RefundConfirmResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "confirm|{}|{}",
                    request.instruction_id, request.input.bank_transaction_id
                ));
                Ok(RefundConfirmResult {
                    id: request.instruction_id.to_owned(),
                    status: "confirmed".to_owned(),
                    version: request.input.expected_version + 1,
                    payment_id: format!("refund-payment-{}", request.key.as_str()),
                    journal_id: format!("journal-{}", request.key.as_str()),
                    fx_journal_id: None,
                    base_carrying_minor: 10000,
                    cash_base_minor: 10000,
                    realized_fx_minor: 0,
                    bank_transaction_id: request.input.bank_transaction_id.clone(),
                })
            })
        }

        fn exception<'a>(
            &'a self,
            request: FinanceRefundExceptionRequest<'a>,
        ) -> FinanceRefundCommandHttpFuture<'a, RefundExceptionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "exception|{}|{}",
                    request.instruction_id, request.input.outcome
                ));
                Ok(RefundExceptionResult {
                    id: request.instruction_id.to_owned(),
                    status: request.input.outcome.clone(),
                    version: request.input.expected_version + 1,
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_refund_command_http_router(vec![FinanceRefundCommandHttpTarget {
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

    #[tokio::test]
    async fn refund_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refunds/obl-1/approve",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_APPROVE,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"obl-1","status":"approved","version":2}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refunds/obl-1/instructions",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"refund-instruction-refund-command-1","obligationId":"obl-1","status":"prepared","version":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refund-instructions/export",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_EXPORT,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            b"{\"data\":{\"id\":\"refund-command-1\",\"format\":\"csv\",\"content\":\"\\\"instruction_id\\\"\\r\\n\\\"instr-1\\\"\",\"sha256\":\"abc\",\"rows\":1,\"confirmationRequired\":true}}"
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refund-instructions/instr-1/confirm",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_CONFIRM,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"instr-1","status":"confirmed","version":3,"paymentId":"refund-payment-refund-command-1","journalId":"journal-refund-command-1","fxJournalId":null,"baseCarryingMinor":10000,"cashBaseMinor":10000,"realizedFxMinor":0,"bankTransactionId":"txn-1"}}"#
        );

        let (status, _head, _body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refund-instructions/instr-1/exception",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_EXCEPTION,
            ),
        )
        .await;
        assert_eq!(status, 200);

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "approve|obl-1|1",
                "prepare|obl-1|100.00",
                "export|1",
                "confirm|instr-1|txn-1",
                "exception|instr-1|unknown",
            ]
        );
    }

    #[tokio::test]
    async fn refund_router_transport_errors_pin_codes() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refund-instructions/instr-1/reopen",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_CONFIRM,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            br#"{"error":{"code":"NOT_FOUND","message":"Finance resource not found."}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/refunds/obl-1/approve",
                Some(HOST),
                Some(ORIGIN),
                None,
                VALID_APPROVE,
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
        let target = || FinanceRefundCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_refund_command_http_router(vec![target(), target()]).is_err());
    }
}
