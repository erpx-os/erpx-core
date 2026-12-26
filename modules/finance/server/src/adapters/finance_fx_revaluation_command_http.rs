//! Owner-local HTTP ingress for the native Finance period-end
//! FX revaluation commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/fx-revaluations` (201) and
//! `POST finance/fx-revaluations/{id}/approve|reject` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.close` settle-existing purchase decisions,
//! Company scope and the serializable owner unit remain
//! composition responsibilities supplied through the backend
//! trait; the router never mints a session, actor, Company
//! scope or permission.
use super::finance_book_workspace_http::FinanceBookWorkspaceOriginPolicy;
use super::finance_fx_revaluation_command::{
    FxRevaluationDecisionInput, FxRevaluationPrepareInput, PostedFxRevaluationResult,
    PreparedFxRevaluationResult, RejectedFxRevaluationResult, validate_decision_input,
    validate_prepare_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 1024 * 1024;

pub type FinanceFxRevaluationCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceFxRevaluationCommandResponse<T> {
    pub data: T,
}

pub struct FinanceFxRevaluationPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: FxRevaluationPrepareInput,
}

pub struct FinanceFxRevaluationDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    /// Validated literal: `approve` or `reject`.
    pub action: &'static str,
    pub input: FxRevaluationDecisionInput,
}

/// Decide outcome union (approve returns the posted run,
/// reject the rejected stub), mirroring the TS overloads.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum FinanceFxRevaluationDecideResult {
    Posted(PostedFxRevaluationResult),
    Rejected(RejectedFxRevaluationResult),
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceFxRevaluationCommandHttpBackend: Send + Sync {
    fn prepare_fx<'a>(
        &'a self,
        request: FinanceFxRevaluationPrepareRequest<'a>,
    ) -> FinanceFxRevaluationCommandHttpFuture<'a, PreparedFxRevaluationResult>;
    fn decide_fx<'a>(
        &'a self,
        request: FinanceFxRevaluationDecideRequest<'a>,
    ) -> FinanceFxRevaluationCommandHttpFuture<'a, FinanceFxRevaluationDecideResult>;
}

pub struct FinanceFxRevaluationCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceFxRevaluationCommandHttpBackend>,
}

pub struct FinanceFxRevaluationCommandHttpState {
    targets: BTreeMap<(String, String), FinanceFxRevaluationCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceFxRevaluationCommandHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Review the fx revaluation details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the fx revaluation decision.",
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

fn bounded<T: Serialize>(body: &FinanceFxRevaluationCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceFxRevaluationCommandHttpState {
    pub fn new(
        targets: Vec<FinanceFxRevaluationCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceBookWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceFxRevaluationCommandHttpTarget>,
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
                    "FINANCE_FX_REVALUATION_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller fx revaluation request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact prepare handler (Router + owner tests).
    pub async fn prepare_fx(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_prepare)?;
            require_fields(
                object,
                &[
                    "chartId",
                    "periodId",
                    "entryDate",
                    "rates",
                    "gainAccountId",
                    "lossAccountId",
                    "proof",
                ],
                invalid_prepare(),
            )?;
            let input: FxRevaluationPrepareInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_prepare_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_fx(FinanceFxRevaluationPrepareRequest {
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
                &FinanceFxRevaluationCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler (Router + owner tests).
    pub async fn decide_fx(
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
            let action = match action {
                "approve" => "approve",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decision)?;
            require_fields(object, &["expectedVersion", "proof"], invalid_decision())?;
            let input: FxRevaluationDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_fx(FinanceFxRevaluationDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    run_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceFxRevaluationCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_fx_handler(
    State(state): State<Arc<FinanceFxRevaluationCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_fx(&headers, &slug, request).await
}

async fn decide_fx_handler(
    State(state): State<Arc<FinanceFxRevaluationCommandHttpState>>,
    Path((slug, run_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_fx(&headers, &slug, &run_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_fx_revaluation_command_http_router(
    targets: Vec<FinanceFxRevaluationCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_fx_revaluation_command_http_router_with_origin_policy(
        targets,
        FinanceBookWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_fx_revaluation_command_http_router_with_origin_policy(
    targets: Vec<FinanceFxRevaluationCommandHttpTarget>,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceFxRevaluationCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/fx-revaluations",
            post(prepare_fx_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/fx-revaluations/{run_id}/{action}",
            post(decide_fx_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "fx-revaluation-key-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/fx-revaluations";
    const APPROVE_ROUTE: &str = "/api/v1/holdings/acme/finance/fx-revaluations/run-1/approve";
    const REJECT_ROUTE: &str = "/api/v1/holdings/acme/finance/fx-revaluations/run-1/reject";
    const VALID_PREPARE: &[u8] = br#"{"chartId":"chart-1","periodId":"period-1","entryDate":"2026-09-30","rates":[{"currency":"USD","rate":"0.031"}],"gainAccountId":"gain-1","lossAccountId":"loss-1","proof":"Reviewed closing rates"}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"proof":"Independent review done"}"#;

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

    impl FinanceFxRevaluationCommandHttpBackend for Fake {
        fn prepare_fx<'a>(
            &'a self,
            request: FinanceFxRevaluationPrepareRequest<'a>,
        ) -> FinanceFxRevaluationCommandHttpFuture<'a, PreparedFxRevaluationResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.chart_id,
                    request.input.rates.len(),
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(PreparedFxRevaluationResult {
                    id: "fx-revaluation-1".to_owned(),
                    status: "prepared".to_owned(),
                    version: 1,
                    source_hash: "hash-1".to_owned(),
                    lines: 2,
                    net_adjustment: "2.50".to_owned(),
                })
            })
        }

        fn decide_fx<'a>(
            &'a self,
            request: FinanceFxRevaluationDecideRequest<'a>,
        ) -> FinanceFxRevaluationCommandHttpFuture<'a, FinanceFxRevaluationDecideResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.run_id,
                    request.action,
                    request.input.expected_version,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                if request.action == "reject" {
                    return Ok(FinanceFxRevaluationDecideResult::Rejected(
                        RejectedFxRevaluationResult {
                            id: request.run_id.to_owned(),
                            status: "rejected".to_owned(),
                            version: 2,
                        },
                    ));
                }
                Ok(FinanceFxRevaluationDecideResult::Posted(
                    PostedFxRevaluationResult {
                        id: request.run_id.to_owned(),
                        status: "posted".to_owned(),
                        version: 2,
                        journal_id: Some("journal-1".to_owned()),
                        gain: "2.50".to_owned(),
                        loss: "0".to_owned(),
                    },
                ))
            })
        }
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_fx_revaluation_command_http_router(vec![
            FinanceFxRevaluationCommandHttpTarget {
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
        fn target() -> FinanceFxRevaluationCommandHttpTarget {
            FinanceFxRevaluationCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_fx_revaluation_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_fx_revaluation_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_FX_REVALUATION_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn fx_router_success_pins_status_bytes_and_headers() {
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
            br#"{"data":{"id":"fx-revaluation-1","status":"prepared","version":1,"sourceHash":"hash-1","lines":2,"netAdjustment":"2.50"}}"#
        );
        let (status, head, body) = http_raw(
            addr,
            &request(APPROVE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"run-1","status":"posted","version":2,"journalId":"journal-1","gain":"2.50","loss":"0"}}"#
        );
        let (status, _head, body) = http_raw(
            addr,
            &request(REJECT_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"run-1","status":"rejected","version":2}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "prepare|acme.example.com|acme|fx-revaluation-key-1|chart-1|1",
                "decide|acme.example.com|fx-revaluation-key-1|run-1|approve|1",
                "decide|acme.example.com|fx-revaluation-key-1|run-1|reject|1",
            ]
        );
    }

    #[tokio::test]
    async fn fx_router_transport_errors_pin_bytes_codes_and_order() {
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
        let invalid_prepare =
            exact_error("VALIDATION_FAILED", "Review the fx revaluation details.");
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
                    "/api/v1/holdings/other/finance/fx-revaluations",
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
                    "/api/v1/holdings/acme/finance/fx-revaluations/run-1/bogus",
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
                    br#"{"chartId":"chart-1","periodId":"period-1"}"#,
                ),
                422,
                invalid_prepare.clone(),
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
