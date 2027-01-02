//! Owner-local HTTP ingress for the native Finance
//! revenue-recognition run commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/recognition-plans` (201),
//! `POST finance/recognition-plans/{id}/post|reject` (200) and
//! `POST finance/recognition-plans/{id}/reverse` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the
//! settle-existing purchase decisions, Company scope and the
//! serializable owner unit remain composition responsibilities
//! supplied through the backend trait.
use super::finance_business_contract_command::BusinessContractDecisionInput;
use super::finance_book_workspace_http::FinanceBookWorkspaceOriginPolicy;
use super::finance_recognition_command::{
    DecidedRecognitionResult, PreparedRecognitionResult, RecognitionPrepareInput,
    RecognitionReversalInput, ReversedRecognitionResult, validate_recognition_decision_input,
    validate_recognition_prepare_input, validate_recognition_reversal_input,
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

pub type FinanceRecognitionCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceRecognitionCommandResponse<T> {
    pub data: T,
}

pub struct FinanceRecognitionPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: RecognitionPrepareInput,
}

pub struct FinanceRecognitionDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub recognition_id: &'a str,
    /// Validated literal: `post` or `reject`.
    pub action: &'static str,
    pub input: BusinessContractDecisionInput,
}

pub struct FinanceRecognitionReverseRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub recognition_id: &'a str,
    pub input: RecognitionReversalInput,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceRecognitionCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceRecognitionPrepareRequest<'a>,
    ) -> FinanceRecognitionCommandHttpFuture<'a, PreparedRecognitionResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceRecognitionDecideRequest<'a>,
    ) -> FinanceRecognitionCommandHttpFuture<'a, DecidedRecognitionResult>;
    fn reverse<'a>(
        &'a self,
        request: FinanceRecognitionReverseRequest<'a>,
    ) -> FinanceRecognitionCommandHttpFuture<'a, ReversedRecognitionResult>;
}

pub struct FinanceRecognitionCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceRecognitionCommandHttpBackend>,
}

pub struct FinanceRecognitionCommandHttpState {
    targets: BTreeMap<(String, String), FinanceRecognitionCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceRecognitionCommandHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Review the recognition details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the recognition decision.")
}

fn invalid_reversal() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the recognition reversal details.",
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

fn bounded<T: Serialize>(body: &FinanceRecognitionCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceRecognitionCommandHttpState {
    pub fn new(targets: Vec<FinanceRecognitionCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceBookWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceRecognitionCommandHttpTarget>,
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
                    "FINANCE_RECOGNITION_COMMAND_HTTP_CONFIGURATION_INVALID",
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
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_value(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller recognition request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact prepare handler (Router + owner tests).
    pub async fn prepare(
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
                &["billingRunId", "itemKey", "periodId", "entryDate", "reason"],
                invalid_prepare(),
            )?;
            let input: RecognitionPrepareInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_recognition_prepare_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceRecognitionPrepareRequest {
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
                &FinanceRecognitionCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler (Router + owner tests).
    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        recognition_id: &str,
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
            let input: BusinessContractDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_recognition_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceRecognitionDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    recognition_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceRecognitionCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact reverse handler (Router + owner tests).
    pub async fn reverse(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        recognition_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_reversal)?;
            require_fields(
                object,
                &["expectedVersion", "reason", "periodId", "entryDate"],
                invalid_reversal(),
            )?;
            let input: RecognitionReversalInput =
                serde_json::from_value(value).map_err(|_| invalid_reversal())?;
            validate_recognition_reversal_input(&input).map_err(|_| invalid_reversal())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .reverse(FinanceRecognitionReverseRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    recognition_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceRecognitionCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceRecognitionCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceRecognitionCommandHttpState>>,
    Path((slug, recognition_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &recognition_id, &action, request)
        .await
}

async fn reverse_handler(
    State(state): State<Arc<FinanceRecognitionCommandHttpState>>,
    Path((slug, recognition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.reverse(&headers, &slug, &recognition_id, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_recognition_command_http_router(
    targets: Vec<FinanceRecognitionCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_recognition_command_http_router_with_origin_policy(
        targets,
        FinanceBookWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_recognition_command_http_router_with_origin_policy(
    targets: Vec<FinanceRecognitionCommandHttpTarget>,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceRecognitionCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/recognition-plans",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/recognition-plans/{recognition_id}/{action}",
            post(decide_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/recognition-plans/{recognition_id}/reverse",
            post(reverse_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "recognition-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/recognition-plans";
    const DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/recognition-plans/recognition-1/post";
    const REVERSE_ROUTE: &str = "/api/v1/holdings/acme/finance/recognition-plans/recognition-1/reverse";
    const VALID_PREPARE: &[u8] = br#"{"billingRunId":"bill-1","itemKey":"service","periodId":"period-1","entryDate":"2026-09-15","reason":"Recognize September service"}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Reviewed recognition evidence"}"#;
    const VALID_REVERSE: &[u8] = br#"{"expectedVersion":2,"reason":"Reverse posted recognition","periodId":"period-1","entryDate":"2026-09-20"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceRecognitionCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceRecognitionPrepareRequest<'a>,
        ) -> FinanceRecognitionCommandHttpFuture<'a, PreparedRecognitionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.input.billing_run_id,
                    request.input.item_key,
                ));
                Ok(PreparedRecognitionResult {
                    id: "recognition-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    amount: "80.00".to_owned(),
                    source_hash: "hash-1".to_owned(),
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceRecognitionDecideRequest<'a>,
        ) -> FinanceRecognitionCommandHttpFuture<'a, DecidedRecognitionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.recognition_id,
                    request.action,
                ));
                Ok(DecidedRecognitionResult {
                    id: request.recognition_id.to_owned(),
                    status: "posted".to_owned(),
                    version: (request.input.expected_version + 1) as i64,
                    journal_id: Some("journal-1".to_owned()),
                })
            })
        }

        fn reverse<'a>(
            &'a self,
            request: FinanceRecognitionReverseRequest<'a>,
        ) -> FinanceRecognitionCommandHttpFuture<'a, ReversedRecognitionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "reverse|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.recognition_id,
                    request.input.entry_date,
                ));
                Ok(ReversedRecognitionResult {
                    id: request.recognition_id.to_owned(),
                    status: "reversed".to_owned(),
                    version: (request.input.expected_version + 1) as i64,
                    reversal_journal_id: "owned-reversal-1".to_owned(),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_recognition_command_http_router(vec![
            FinanceRecognitionCommandHttpTarget {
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
    async fn recognition_router_success_pins_status_bytes_and_headers() {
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
            br#"{"data":{"id":"recognition-1","status":"draft","version":1,"amount":"80.00","sourceHash":"hash-1"}}"#
        );
        let (status, _head, body) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"recognition-1","status":"posted","version":2,"journalId":"journal-1"}}"#
        );
        let (status, _head, body) = http_raw(
            addr,
            &request(REVERSE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_REVERSE),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"recognition-1","status":"reversed","version":3,"reversalJournalId":"owned-reversal-1"}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "prepare|acme.example.com|recognition-1|bill-1|service",
                "decide|acme.example.com|recognition-1|recognition-1|post",
                "reverse|acme.example.com|recognition-1|recognition-1|2026-09-20",
            ]
        );
    }

    #[tokio::test]
    async fn recognition_router_transport_errors_pin_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let action_not_found = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Finance resource not found.\"}}";
        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/recognition-plans/recognition-1/bogus",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, action_not_found.as_bytes());
        let (status, _head, _body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 422);
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}
