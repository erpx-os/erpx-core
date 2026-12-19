//! Owner-local HTTP ingress for the native Finance instrument
//! commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/instruments` (201),
//! `POST finance/instruments/{id}/approve|reject` (200),
//! `POST finance/instruments/{id}/runs` (201),
//! `POST finance/instrument-runs/{id}/post|reject` (200) and
//! `POST finance/instrument-runs/{id}/reverse` (200). Transport
//! facts only, in retained handler order: registered Host/Holding
//! target, exact origin, bounded JSON body, schema-valid input,
//! then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, the `finance.write`/`finance.approve` permissions,
//! the `finance.advanced` purchase decisions, Company scope and
//! the serializable owner unit (including
//! `lock_finance_instrument_command_sources` and the command
//! services in `finance_instrument_command`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission.
use super::finance_instrument_command::{
    DecidedInstrumentResult, InstrumentDecisionInput, InstrumentEditionInput,
    InstrumentReversalInput, InstrumentRunInput, PreparedInstrumentResult,
    PreparedInstrumentRunResult, ReversedInstrumentResult, validate_decision_input,
    validate_edition_input, validate_reversal_input, validate_run_input,
};
use super::finance_instrument_workspace_http::FinanceInstrumentWorkspaceOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 1024 * 1024;

pub type FinanceInstrumentCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceInstrumentCommandResponse<T> {
    pub data: T,
}

pub struct FinanceInstrumentPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: InstrumentEditionInput,
}

pub struct FinanceInstrumentDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub instrument_id: &'a str,
    /// Validated literal: `approve` or `reject`.
    pub action: &'static str,
    pub input: InstrumentDecisionInput,
}

pub struct FinanceInstrumentRunPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub instrument_id: &'a str,
    pub input: InstrumentRunInput,
}

pub struct FinanceInstrumentRunDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    /// Validated literal: `post` or `reject`.
    pub action: &'static str,
    pub input: InstrumentDecisionInput,
}

pub struct FinanceInstrumentReverseRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    pub input: InstrumentReversalInput,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The backend resolves the full selected WorkContext (including
/// the write/approve grants, the advanced purchase decisions and
/// the Company scope), locks the instrument sources, and runs the
/// matching command service on that unit.
pub trait FinanceInstrumentCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceInstrumentPrepareRequest<'a>,
    ) -> FinanceInstrumentCommandHttpFuture<'a, PreparedInstrumentResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceInstrumentDecideRequest<'a>,
    ) -> FinanceInstrumentCommandHttpFuture<'a, DecidedInstrumentResult>;
    fn prepare_run<'a>(
        &'a self,
        request: FinanceInstrumentRunPrepareRequest<'a>,
    ) -> FinanceInstrumentCommandHttpFuture<'a, PreparedInstrumentRunResult>;
    fn decide_run<'a>(
        &'a self,
        request: FinanceInstrumentRunDecideRequest<'a>,
    ) -> FinanceInstrumentCommandHttpFuture<'a, DecidedInstrumentResult>;
    fn reverse_run<'a>(
        &'a self,
        request: FinanceInstrumentReverseRequest<'a>,
    ) -> FinanceInstrumentCommandHttpFuture<'a, ReversedInstrumentResult>;
}

pub struct FinanceInstrumentCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceInstrumentCommandHttpBackend>,
}

pub struct FinanceInstrumentCommandHttpState {
    targets: BTreeMap<(String, String), FinanceInstrumentCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceInstrumentCommandHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Review the financing details.")
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the financing decision.")
}

fn invalid_run() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the payment details.")
}

fn invalid_reverse() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the reversal details.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceInstrumentWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceInstrumentWorkspaceOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(body: &FinanceInstrumentCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceInstrumentCommandHttpState {
    pub fn new(targets: Vec<FinanceInstrumentCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceInstrumentWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceInstrumentCommandHttpTarget>,
        policy: FinanceInstrumentWorkspaceOriginPolicy,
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
                    "FINANCE_INSTRUMENT_COMMAND_HTTP_CONFIGURATION_INVALID",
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
        // Present-but-malformed keys keep the retained commit error.
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_value(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller financing request.")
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
            // rejects the absent field). Unknown keys strip, like
            // Zod; `dimensions` defaults to {} in the schema.
            let object = value.as_object().ok_or_else(invalid_prepare)?;
            if ![
                "kind",
                "number",
                "name",
                "chartId",
                "currency",
                "startDate",
                "months",
                "annualRateBps",
                "payment",
                "bankAccountId",
                "liabilityAccountId",
                "interestAccountId",
                "reason",
                "periodId",
            ]
            .iter()
            .all(|key| object.contains_key(*key))
            {
                return Err(invalid_prepare());
            }
            let input: InstrumentEditionInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_edition_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceInstrumentPrepareRequest {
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
                &FinanceInstrumentCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact edition decide handler used by both the Router and
    /// owner tests.
    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        instrument_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let action = match action {
                "approve" => "approve",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decide)?;
            if !["expectedVersion", "reason"]
                .iter()
                .all(|key| object.contains_key(*key))
            {
                return Err(invalid_decide());
            }
            let input: InstrumentDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_decision_input(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceInstrumentDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    instrument_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceInstrumentCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    /// Exact run-prepare handler used by both the Router and owner
    /// tests.
    pub async fn prepare_run(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        instrument_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_run)?;
            // `kind` defaults to "payment" in the schema, like Zod.
            if ![
                "expectedVersion",
                "periodId",
                "entryDate",
                "bankTransactionId",
                "bankVersion",
                "reason",
            ]
            .iter()
            .all(|key| object.contains_key(*key))
            {
                return Err(invalid_run());
            }
            let input: InstrumentRunInput =
                serde_json::from_value(value).map_err(|_| invalid_run())?;
            validate_run_input(&input).map_err(|_| invalid_run())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_run(FinanceInstrumentRunPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    instrument_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceInstrumentCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact run decide/reverse handler: one path shape carries
    /// `post`/`reject` (decision body) and `reverse` (reversal
    /// body), mirroring the retained TS action dispatch.
    pub async fn decide_run(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        run_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            match action {
                "post" | "reject" => {
                    let object = value.as_object().ok_or_else(invalid_decide)?;
                    if !["expectedVersion", "reason"]
                        .iter()
                        .all(|key| object.contains_key(*key))
                    {
                        return Err(invalid_decide());
                    }
                    let input: InstrumentDecisionInput =
                        serde_json::from_value(value).map_err(|_| invalid_decide())?;
                    validate_decision_input(&input).map_err(|_| invalid_decide())?;
                    let key = self.command_key(headers)?;
                    let action = if action == "post" { "post" } else { "reject" };
                    target
                        .target
                        .backend
                        .decide_run(FinanceInstrumentRunDecideRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            run_id,
                            action,
                            input,
                        })
                        .await
                        .map(|data| FinanceInstrumentCommandResponse {
                            data: serde_json::to_value(data).unwrap_or(serde_json::Value::Null),
                        })
                }
                "reverse" => {
                    let object = value.as_object().ok_or_else(invalid_reverse)?;
                    if !["expectedVersion", "reason", "periodId", "entryDate"]
                        .iter()
                        .all(|key| object.contains_key(*key))
                    {
                        return Err(invalid_reverse());
                    }
                    let input: InstrumentReversalInput =
                        serde_json::from_value(value).map_err(|_| invalid_reverse())?;
                    validate_reversal_input(&input).map_err(|_| invalid_reverse())?;
                    let key = self.command_key(headers)?;
                    target
                        .target
                        .backend
                        .reverse_run(FinanceInstrumentReverseRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            run_id,
                            input,
                        })
                        .await
                        .map(|data| FinanceInstrumentCommandResponse {
                            data: serde_json::to_value(data).unwrap_or(serde_json::Value::Null),
                        })
                }
                _ => Err(action_not_found()),
            }
        }
        .await;
        match outcome {
            Ok(body) => bounded(&body, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceInstrumentCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceInstrumentCommandHttpState>>,
    Path((slug, instrument_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &instrument_id, &action, request)
        .await
}

async fn prepare_run_handler(
    State(state): State<Arc<FinanceInstrumentCommandHttpState>>,
    Path((slug, instrument_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .prepare_run(&headers, &slug, &instrument_id, request)
        .await
}

async fn decide_run_handler(
    State(state): State<Arc<FinanceInstrumentCommandHttpState>>,
    Path((slug, run_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_run(&headers, &slug, &run_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native
/// API. The static `runs` segment wins over the `{action}` decide
/// segment, mirroring the retained classifier order.
pub fn finance_instrument_command_http_router(
    targets: Vec<FinanceInstrumentCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_instrument_command_http_router_with_origin_policy(
        targets,
        FinanceInstrumentWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_instrument_command_http_router_with_origin_policy(
    targets: Vec<FinanceInstrumentCommandHttpTarget>,
    policy: FinanceInstrumentWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceInstrumentCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/instruments",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/instruments/{instrument_id}/{action}",
            post(decide_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/instruments/{instrument_id}/runs",
            post(prepare_run_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/instrument-runs/{run_id}/{action}",
            post(decide_run_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::instruments::InstrumentScheduleRow;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "instrument-command-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/instruments";
    const DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/instruments/instrument-1/approve";
    const RUN_PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/instruments/instrument-1/runs";
    const RUN_DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/instrument-runs/run-1/post";
    const REVERSE_ROUTE: &str = "/api/v1/holdings/acme/finance/instrument-runs/run-1/reverse";
    const VALID_PREPARE: &[u8] = br#"{"kind":"lease","number":"Lease-001","name":"Original lease","chartId":"chart","currency":"THB","startDate":"2026-08-31","months":3,"annualRateBps":1200,"payment":"100.00","bankAccountId":"bank","liabilityAccountId":"liability","interestAccountId":"interest","rightOfUseAccountId":"rou","accumulatedAccountId":"accumulated","depreciationAccountId":"depreciation","reason":"Reviewed original financing terms","periodId":"period"}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Independent financing review"}"#;
    const VALID_RUN: &[u8] = br#"{"expectedVersion":2,"periodId":"period","entryDate":"2026-09-30","bankTransactionId":"movement","bankVersion":1,"reason":"Exact retained imported installment"}"#;
    const VALID_REVERSE: &[u8] = br#"{"expectedVersion":1,"reason":"Reverse the posted payment.","periodId":"period","entryDate":"2026-10-01"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    fn schedule_row() -> InstrumentScheduleRow {
        InstrumentScheduleRow {
            ordinal: 1,
            due_date: "2026-09-30".to_owned(),
            opening: "294.10".to_owned(),
            payment: "100.00".to_owned(),
            interest: "2.94".to_owned(),
            principal: "97.06".to_owned(),
            closing: "197.04".to_owned(),
            depreciation: "98.03".to_owned(),
        }
    }

    impl FinanceInstrumentCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceInstrumentPrepareRequest<'a>,
        ) -> FinanceInstrumentCommandHttpFuture<'a, PreparedInstrumentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.kind,
                    request.input.chart_id,
                ));
                Ok(PreparedInstrumentResult {
                    id: "instrument-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    principal: "294.10".to_owned(),
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceInstrumentDecideRequest<'a>,
        ) -> FinanceInstrumentCommandHttpFuture<'a, DecidedInstrumentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}",
                    request.key.as_str(),
                    request.instrument_id,
                    request.action,
                    request.input.expected_version,
                ));
                Ok(DecidedInstrumentResult {
                    id: request.instrument_id.to_owned(),
                    status: "active".to_owned(),
                    version: request.input.expected_version + 1,
                    journal_id: Some("journal-1".to_owned()),
                })
            })
        }

        fn prepare_run<'a>(
            &'a self,
            request: FinanceInstrumentRunPrepareRequest<'a>,
        ) -> FinanceInstrumentCommandHttpFuture<'a, PreparedInstrumentRunResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare_run|{}|{}|{}",
                    request.key.as_str(),
                    request.instrument_id,
                    request.input.entry_date,
                ));
                Ok(PreparedInstrumentRunResult {
                    id: "instrument-run-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    result: schedule_row(),
                })
            })
        }

        fn decide_run<'a>(
            &'a self,
            request: FinanceInstrumentRunDecideRequest<'a>,
        ) -> FinanceInstrumentCommandHttpFuture<'a, DecidedInstrumentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide_run|{}|{}|{}",
                    request.key.as_str(),
                    request.run_id,
                    request.action,
                ));
                Ok(DecidedInstrumentResult {
                    id: request.run_id.to_owned(),
                    status: "posted".to_owned(),
                    version: request.input.expected_version + 1,
                    journal_id: Some("journal-1".to_owned()),
                })
            })
        }

        fn reverse_run<'a>(
            &'a self,
            request: FinanceInstrumentReverseRequest<'a>,
        ) -> FinanceInstrumentCommandHttpFuture<'a, ReversedInstrumentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "reverse_run|{}|{}|{}",
                    request.key.as_str(),
                    request.run_id,
                    request.input.entry_date,
                ));
                Ok(ReversedInstrumentResult {
                    id: request.run_id.to_owned(),
                    status: "reversed".to_owned(),
                    version: request.input.expected_version + 1,
                    reversal_journal_id: "owned-reversal-1".to_owned(),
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
            finance_instrument_command_http_router(vec![FinanceInstrumentCommandHttpTarget {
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

    #[test]
    fn router_constructs_and_rejects_bad_targets() {
        fn target() -> FinanceInstrumentCommandHttpTarget {
            FinanceInstrumentCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_instrument_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_instrument_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(duplicate.code, "FINANCE_INSTRUMENT_COMMAND_HTTP_CONFIGURATION_INVALID");
    }

    #[tokio::test]
    async fn prepare_decide_and_run_routes_serve_typed_results() {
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
            String::from_utf8(body).unwrap(),
            "{\"data\":{\"id\":\"instrument-1\",\"status\":\"draft\",\"version\":1,\"principal\":\"294.10\"}}"
        );
        let (status, _, body) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            "{\"data\":{\"id\":\"instrument-1\",\"status\":\"active\",\"version\":2,\"journalId\":\"journal-1\"}}"
        );
        let (status, _, _) = http_raw(
            addr,
            &request(RUN_PREPARE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_RUN),
        )
        .await;
        assert_eq!(status, 201);
        let (status, _, _) = http_raw(
            addr,
            &request(RUN_DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        let (status, _, body) = http_raw(
            addr,
            &request(REVERSE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_REVERSE),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            "{\"data\":{\"id\":\"run-1\",\"reversalJournalId\":\"owned-reversal-1\",\"status\":\"reversed\",\"version\":2}}"
        );
        let seen = fake.seen.lock().unwrap();
        assert_eq!(
            seen.as_slice(),
            [
                "prepare|acme.example.com|acme|instrument-command-1|lease|chart",
                "decide|instrument-command-1|instrument-1|approve|1",
                "prepare_run|instrument-command-1|instrument-1|2026-09-30",
                "decide_run|instrument-command-1|run-1|post",
                "reverse_run|instrument-command-1|run-1|2026-10-01",
            ]
        );
    }

    #[tokio::test]
    async fn gates_reject_before_the_backend() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        // Missing Idempotency-Key: 422 before the backend.
        let (status, _, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        );
        // Wrong Origin: 403 before the backend.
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
            String::from_utf8(body).unwrap(),
            exact_error("ORIGIN_FORBIDDEN", "Use the application origin.")
        );
        // Unknown sub-actions: retained 404 on both decide shapes.
        let (status, _, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/instruments/instrument-1/bogus",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            exact_error("NOT_FOUND", "Finance resource not found.")
        );
        let (status, _, _) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/instrument-runs/run-1/approve",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 404);
        // Missing required field: 422 validation, backend untouched.
        let (status, _, body) = http_raw(
            addr,
            &request(
                PREPARE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                br#"{"kind":"lease"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            exact_error("VALIDATION_FAILED", "Review the financing details.")
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}
