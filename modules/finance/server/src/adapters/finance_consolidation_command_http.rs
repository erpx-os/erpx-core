//! Owner-local HTTP ingress for the native Finance consolidation commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/consolidation-runs` (201),
//! `POST finance/consolidation-runs/{id}/review|approve|publish` (200),
//! `POST finance/consolidation-runs/{id}/eliminations` (201) and
//! `POST finance/consolidation-eliminations/{id}/approve|post` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, permissions, the Holding scope, the purchase decisions,
//! Company scope and the serializable owner unit (including
//! `lock_finance_consolidation_command_sources` and the command service
//! in `finance_consolidation_command`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission.
use super::finance_consolidation_command::{
    ConsolidationDecisionInput, ConsolidationEliminationDecisionResult,
    ConsolidationEliminationInput, ConsolidationEliminationResult, ConsolidationRunDecisionResult,
    ConsolidationRunInput, ConsolidationRunResult, validate_consolidation_decision,
    validate_elimination_input, validate_run_input,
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

pub type FinanceConsolidationCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceConsolidationCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceConsolidationCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceConsolidationCreateRunRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: ConsolidationRunInput,
}

pub struct FinanceConsolidationDecideRunRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    /// Validated literal: `review`, `approve` or `publish`.
    pub action: &'static str,
    pub input: ConsolidationDecisionInput,
}

pub struct FinanceConsolidationCreateEliminationRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    pub input: ConsolidationEliminationInput,
}

pub struct FinanceConsolidationDecideEliminationRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub elimination_id: &'a str,
    /// Validated literal: `approve` or `post`.
    pub action: &'static str,
    pub input: ConsolidationDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceConsolidationCommandHttpBackend: Send + Sync {
    fn create_run<'a>(
        &'a self,
        request: FinanceConsolidationCreateRunRequest<'a>,
    ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationRunResult>;
    fn decide_run<'a>(
        &'a self,
        request: FinanceConsolidationDecideRunRequest<'a>,
    ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationRunDecisionResult>;
    fn create_elimination<'a>(
        &'a self,
        request: FinanceConsolidationCreateEliminationRequest<'a>,
    ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationEliminationResult>;
    fn decide_elimination<'a>(
        &'a self,
        request: FinanceConsolidationDecideEliminationRequest<'a>,
    ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationEliminationDecisionResult>;
}

pub struct FinanceConsolidationCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceConsolidationCommandHttpBackend>,
}

pub struct FinanceConsolidationCommandHttpState {
    targets: BTreeMap<(String, String), FinanceConsolidationCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceConsolidationCommandHttpTarget,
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

fn invalid_run() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Consolidation run details are invalid.",
    )
}

fn invalid_elimination() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Consolidation elimination details are invalid.",
    )
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Consolidation decision evidence is required.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceConsolidationCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceConsolidationCommandOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(
    body: &FinanceConsolidationCommandResponse<T>,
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

impl FinanceConsolidationCommandHttpState {
    pub fn new(targets: Vec<FinanceConsolidationCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceConsolidationCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceConsolidationCommandHttpTarget>,
        policy: FinanceConsolidationCommandOriginPolicy,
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
                    "FINANCE_CONSOLIDATION_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller consolidation request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn create_run(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: ConsolidationRunInput =
                serde_json::from_value(value).map_err(|_| invalid_run())?;
            validate_run_input(&input).map_err(|_| invalid_run())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_run(FinanceConsolidationCreateRunRequest {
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
                &FinanceConsolidationCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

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
            let value = self.read_input(request).await?;
            let action: &'static str = match action {
                "review" => "review",
                "approve" => "approve",
                "publish" => "publish",
                _ => return Err(action_not_found()),
            };
            let input: ConsolidationDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_consolidation_decision(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_run(FinanceConsolidationDecideRunRequest {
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
                &FinanceConsolidationCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn create_elimination(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        run_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: ConsolidationEliminationInput =
                serde_json::from_value(value).map_err(|_| invalid_elimination())?;
            validate_elimination_input(&input).map_err(|_| invalid_elimination())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_elimination(FinanceConsolidationCreateEliminationRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    run_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceConsolidationCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn decide_elimination(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        elimination_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let action: &'static str = match action {
                "approve" => "approve",
                "post" => "post",
                _ => return Err(action_not_found()),
            };
            let input: ConsolidationDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_consolidation_decision(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_elimination(FinanceConsolidationDecideEliminationRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    elimination_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceConsolidationCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn create_run_handler(
    State(state): State<Arc<FinanceConsolidationCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create_run(&headers, &slug, request).await
}

async fn decide_run_handler(
    State(state): State<Arc<FinanceConsolidationCommandHttpState>>,
    Path((slug, run_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_run(&headers, &slug, &run_id, &action, request)
        .await
}

async fn create_elimination_handler(
    State(state): State<Arc<FinanceConsolidationCommandHttpState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .create_elimination(&headers, &slug, &run_id, request)
        .await
}

async fn decide_elimination_handler(
    State(state): State<Arc<FinanceConsolidationCommandHttpState>>,
    Path((slug, elimination_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_elimination(&headers, &slug, &elimination_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_consolidation_command_http_router(
    targets: Vec<FinanceConsolidationCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_consolidation_command_http_router_with_origin_policy(
        targets,
        FinanceConsolidationCommandOriginPolicy::Production,
    )
}

pub fn finance_consolidation_command_http_router_with_origin_policy(
    targets: Vec<FinanceConsolidationCommandHttpTarget>,
    policy: FinanceConsolidationCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceConsolidationCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/consolidation-runs",
            post(create_run_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/consolidation-runs/{run_id}/eliminations",
            post(create_elimination_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/consolidation-runs/{run_id}/{action}",
            post(decide_run_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/consolidation-eliminations/{elimination_id}/{action}",
            post(decide_elimination_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "consolidation-command-1";
    const VALID_RUN: &[u8] =
        br#"{"asOfDate":"2025-12-31","presentationCurrency":"THB","translationRates":[{"currency":"USD","rate":"35.5"}]}"#;
    const VALID_ELIMINATION: &[u8] = br#"{"sourceTransactionId":"tx-1","debitAccountId":"a1","creditAccountId":"a2","amount":"100.00","description":"Offset pair"}"#;
    const VALID_DECISION: &[u8] = br#"{"expectedVersion":1,"reason":"Reviewed the snapshot."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceConsolidationCommandHttpBackend for Fake {
        fn create_run<'a>(
            &'a self,
            request: FinanceConsolidationCreateRunRequest<'a>,
        ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationRunResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "create-run|{}|{}|{}",
                    request.key.as_str(),
                    request.input.presentation_currency,
                    request.input.translation_rates.len()
                ));
                Ok(ConsolidationRunResult {
                    id: format!("consolidation-{}", request.key.as_str()),
                    status: "draft".to_owned(),
                    version: 1,
                    source_hash: "abc123".to_owned(),
                    company_count: 2,
                })
            })
        }

        fn decide_run<'a>(
            &'a self,
            request: FinanceConsolidationDecideRunRequest<'a>,
        ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationRunDecisionResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("decide-run|{}|{}", request.run_id, request.action));
                Ok(ConsolidationRunDecisionResult {
                    id: request.run_id.to_owned(),
                    status: match request.action {
                        "review" => "review",
                        "approve" => "approved",
                        _ => "published",
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn create_elimination<'a>(
            &'a self,
            request: FinanceConsolidationCreateEliminationRequest<'a>,
        ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationEliminationResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "create-elimination|{}|{}",
                    request.run_id, request.input.amount
                ));
                Ok(ConsolidationEliminationResult {
                    id: format!("elimination-{}", request.key.as_str()),
                    run_id: request.run_id.to_owned(),
                    status: "proposed".to_owned(),
                    version: 1,
                    amount_minor: 10000,
                })
            })
        }

        fn decide_elimination<'a>(
            &'a self,
            request: FinanceConsolidationDecideEliminationRequest<'a>,
        ) -> FinanceConsolidationCommandHttpFuture<'a, ConsolidationEliminationDecisionResult>
        {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide-elimination|{}|{}",
                    request.elimination_id, request.action
                ));
                Ok(ConsolidationEliminationDecisionResult {
                    id: request.elimination_id.to_owned(),
                    status: if request.action == "approve" {
                        "approved"
                    } else {
                        "posted"
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
                    journal_id: (request.action == "post")
                        .then(|| "consolidation-journal-run-1".to_owned()),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_consolidation_command_http_router(vec![
            FinanceConsolidationCommandHttpTarget {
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

    #[tokio::test]
    async fn consolidation_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/consolidation-runs",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_RUN,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"consolidation-consolidation-command-1","status":"draft","version":1,"sourceHash":"abc123","companyCount":2}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/consolidation-runs/run-1/eliminations",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_ELIMINATION,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"elimination-consolidation-command-1","runId":"run-1","status":"proposed","version":1,"amountMinor":10000}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/consolidation-eliminations/elim-1/post",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECISION,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"elim-1","status":"posted","version":2,"journalId":"consolidation-journal-run-1"}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/consolidation-eliminations/elim-2/approve",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECISION,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"elim-2","status":"approved","version":2}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "create-run|consolidation-command-1|THB|1",
                "create-elimination|run-1|100.00",
                "decide-elimination|elim-1|post",
                "decide-elimination|elim-2|approve",
            ]
        );
    }

    #[tokio::test]
    async fn consolidation_router_transport_errors_pin_codes() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/consolidation-runs/run-1/reopen",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECISION,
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
                "/api/v1/holdings/acme/finance/consolidation-runs",
                Some(HOST),
                Some(ORIGIN),
                None,
                VALID_RUN,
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
        let target = || FinanceConsolidationCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_consolidation_command_http_router(vec![target(), target()]).is_err());
    }
}
