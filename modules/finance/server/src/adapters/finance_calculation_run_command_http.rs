//! Owner-local HTTP ingress for the native Finance
//! calculation-run commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/calculation-runs` (201) and
//! `POST finance/calculation-runs/{id}/review|approve|reject`
//! (200). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON
//! body, schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.advanced` purchase decisions (new-work prepare,
//! settle-existing decide), Company scope and the serializable
//! owner unit remain composition responsibilities supplied
//! through the backend trait; the router never mints a session,
//! actor, Company scope or permission. The router reuses
//! `FinanceBookWorkspaceOriginPolicy` from
//! `finance_book_workspace_http`.
use super::finance_book_workspace_http::FinanceBookWorkspaceOriginPolicy;
use super::finance_calculation_run_command::{
    CalculationDecisionInput, CalculationRunCreateInput, DecidedCalculationRunResult,
    PreparedCalculationRunResult, validate_calculation_input, validate_decision_input,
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

pub type FinanceCalculationRunCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceCalculationRunCommandResponse<T> {
    pub data: T,
}

pub struct FinanceCalculationRunCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: CalculationRunCreateInput,
}

pub struct FinanceCalculationRunDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    /// Validated literal: `review`, `approve` or `reject`
    pub action: &'static str,
    pub input: CalculationDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceCalculationRunCommandHttpBackend: Send + Sync {
    fn create_calculation_run<'a>(
        &'a self,
        request: FinanceCalculationRunCreateRequest<'a>,
    ) -> FinanceCalculationRunCommandHttpFuture<'a, PreparedCalculationRunResult>;
    fn decide_calculation_run<'a>(
        &'a self,
        request: FinanceCalculationRunDecideRequest<'a>,
    ) -> FinanceCalculationRunCommandHttpFuture<'a, DecidedCalculationRunResult>;
}

pub struct FinanceCalculationRunCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceCalculationRunCommandHttpBackend>,
}

pub struct FinanceCalculationRunCommandHttpState {
    targets: BTreeMap<(String, String), FinanceCalculationRunCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceCalculationRunCommandHttpTarget,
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

fn invalid_create() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the calculation run details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the calculation decision.",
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

fn bounded<T: Serialize>(body: &FinanceCalculationRunCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceCalculationRunCommandHttpState {
    pub fn new(
        targets: Vec<FinanceCalculationRunCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceBookWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceCalculationRunCommandHttpTarget>,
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
                    "FINANCE_CALCULATION_RUN_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller calculation request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact create handler (Router + owner tests).
    pub async fn create_calculation_run(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_create)?;
            require_fields(object, &["currency", "kind", "input"], invalid_create())?;
            let input: CalculationRunCreateInput =
                serde_json::from_value(value).map_err(|_| invalid_create())?;
            validate_calculation_input(&input).map_err(|_| invalid_create())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_calculation_run(FinanceCalculationRunCreateRequest {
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
                &FinanceCalculationRunCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler (Router + owner tests).
    pub async fn decide_calculation_run(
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
                "review" => "review",
                "approve" => "approve",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decision)?;
            require_fields(object, &["expectedVersion", "reason"], invalid_decision())?;
            let input: CalculationDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_calculation_run(FinanceCalculationRunDecideRequest {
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
                &FinanceCalculationRunCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn create_calculation_run_handler(
    State(state): State<Arc<FinanceCalculationRunCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create_calculation_run(&headers, &slug, request).await
}

async fn decide_calculation_run_handler(
    State(state): State<Arc<FinanceCalculationRunCommandHttpState>>,
    Path((slug, run_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_calculation_run(&headers, &slug, &run_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_calculation_run_command_http_router(
    targets: Vec<FinanceCalculationRunCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_calculation_run_command_http_router_with_origin_policy(
        targets,
        FinanceBookWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_calculation_run_command_http_router_with_origin_policy(
    targets: Vec<FinanceCalculationRunCommandHttpTarget>,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceCalculationRunCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/calculation-runs",
            post(create_calculation_run_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/calculation-runs/{run_id}/{action}",
            post(decide_calculation_run_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::calculation_methods::{
        FinanceCalculationResult, ReconciliationAllocation, ReconciliationResult,
    };
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "calculation-run-key-1";
    const CREATE_ROUTE: &str = "/api/v1/holdings/acme/finance/calculation-runs";
    const REVIEW_ROUTE: &str = "/api/v1/holdings/acme/finance/calculation-runs/run-1/review";
    const APPROVE_ROUTE: &str = "/api/v1/holdings/acme/finance/calculation-runs/run-1/approve";
    const REJECT_ROUTE: &str = "/api/v1/holdings/acme/finance/calculation-runs/run-1/reject";
    const VALID_CREATE: &[u8] = br#"{"currency":"THB","kind":"reconciliation","input":{"bankAmount":"10.00","allocations":[{"reference":"r1","amount":"10.00"}]}}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Independent review done"}"#;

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

    impl FinanceCalculationRunCommandHttpBackend for Fake {
        fn create_calculation_run<'a>(
            &'a self,
            request: FinanceCalculationRunCreateRequest<'a>,
        ) -> FinanceCalculationRunCommandHttpFuture<'a, PreparedCalculationRunResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "create|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.currency,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(PreparedCalculationRunResult {
                    id: "calc-calculation-run-key-1".to_owned(),
                    kind: "reconciliation".to_owned(),
                    status: "prepared".to_owned(),
                    version: 1,
                    source_hash: "hash-1".to_owned(),
                    result: serde_json::to_value(FinanceCalculationResult::Reconciliation(ReconciliationResult {
                        bank_amount: "10.00".to_owned(),
                        allocated: "10.00".to_owned(),
                        difference: "0.00".to_owned(),
                        balanced: true,
                        allocations: vec![ReconciliationAllocation {
                            reference: "r1".to_owned(),
                            amount: "10.00".to_owned(),
                        }],
                    })).unwrap(),
                })
            })
        }

        fn decide_calculation_run<'a>(
            &'a self,
            request: FinanceCalculationRunDecideRequest<'a>,
        ) -> FinanceCalculationRunCommandHttpFuture<'a, DecidedCalculationRunResult> {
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
                let status = match request.action {
                    "review" => "reviewed",
                    "reject" => "rejected",
                    _ => "approved",
                };
                Ok(DecidedCalculationRunResult {
                    id: request.run_id.to_owned(),
                    status: status.to_owned(),
                    version: 2,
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
        let router = finance_calculation_run_command_http_router(vec![
            FinanceCalculationRunCommandHttpTarget {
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
        fn target() -> FinanceCalculationRunCommandHttpTarget {
            FinanceCalculationRunCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_calculation_run_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_calculation_run_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_CALCULATION_RUN_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn calculation_run_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, head, body) = http_raw(
            addr,
            &request(CREATE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_CREATE),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        // Pin updated for the current serde_json Map ordering
        // (keys sorted; `result` round-trips through `to_value`).
        // JSON object key order is not semantic for clients.
        assert_eq!(
            body,
            br#"{"data":{"id":"calc-calculation-run-key-1","kind":"reconciliation","status":"prepared","version":1,"sourceHash":"hash-1","result":{"allocated":"10.00","allocations":[{"amount":"10.00","reference":"r1"}],"balanced":true,"bankAmount":"10.00","difference":"0.00"}}}"#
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
            br#"{"data":{"id":"run-1","status":"approved","version":2}}"#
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
        let (status, _head, body) = http_raw(
            addr,
            &request(REVIEW_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"run-1","status":"reviewed","version":2}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "create|acme.example.com|acme|calculation-run-key-1|THB",
                "decide|acme.example.com|calculation-run-key-1|run-1|approve|1",
                "decide|acme.example.com|calculation-run-key-1|run-1|reject|1",
                "decide|acme.example.com|calculation-run-key-1|run-1|review|1",
            ]
        );
    }

    #[tokio::test]
    async fn calculation_run_router_transport_errors_pin_bytes_codes_and_order() {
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
        let invalid_create =
            exact_error("VALIDATION_FAILED", "Review the calculation run details.");
        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(CREATE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_CREATE),
                422,
                key_required.clone(),
            ),
            (
                request(
                    CREATE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some("bad key!"),
                    VALID_CREATE,
                ),
                422,
                key_invalid.clone(),
            ),
            (
                request(
                    CREATE_ROUTE,
                    Some(HOST),
                    Some("https://evil.example.com"),
                    Some(KEY),
                    VALID_CREATE,
                ),
                403,
                origin_forbidden.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/other/finance/calculation-runs",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_CREATE,
                ),
                404,
                not_found.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/acme/finance/calculation-runs/run-1/bogus",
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
                    CREATE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"currency":"THB"}"#,
                ),
                422,
                invalid_create.clone(),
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
