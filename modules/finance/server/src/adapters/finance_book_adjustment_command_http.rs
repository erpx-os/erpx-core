//! Owner-local HTTP ingress for the native Finance
//! book-adjustment commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/book-adjustments` (201),
//! `POST finance/book-adjustments/{id}/post|reject` (200) and
//! `POST finance/book-adjustments/{id}/reverse` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.advanced` purchase decisions, Company scope and the
//! serializable owner unit (including
//! `lock_finance_book_adjustment_command_sources` and the
//! command services in `finance_book_adjustment_command`) remain
//! composition responsibilities supplied through the backend
//! trait; the router never mints a session, actor, Company scope
//! or permission.
use super::finance_book_adjustment_command::{
    BookAdjustmentDecisionInput, BookAdjustmentPrepareInput, BookAdjustmentReversalInput,
    DecidedBookAdjustmentResult, PreparedBookAdjustmentResult, ReversedBookAdjustmentResult,
    validate_book_adjustment_decision_input, validate_book_adjustment_input,
    validate_book_adjustment_reversal_input,
};
use super::finance_book_adjustment_workspace_http::FinanceBookAdjustmentWorkspaceOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

// The schema admits 500 journal lines with bounded ids,
// descriptions and dimension entries; 4 MiB covers the
// schema-bound worst case while the retained TS route imposes
// no explicit limit (report D6, probe P5 decides).
const BODY_LIMIT: usize = 4 * 1024 * 1024;

pub type FinanceBookAdjustmentCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceBookAdjustmentCommandResponse<T> {
    pub data: T,
}

pub struct FinanceBookAdjustmentPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BookAdjustmentPrepareInput,
}

pub struct FinanceBookAdjustmentDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub adjustment_id: &'a str,
    /// Validated literal: `post` or `reject`.
    pub action: &'static str,
    pub input: BookAdjustmentDecisionInput,
}

pub struct FinanceBookAdjustmentReverseRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub adjustment_id: &'a str,
    pub input: BookAdjustmentReversalInput,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The backend resolves the full selected WorkContext (including
/// the write/approve grants, the advanced purchase decisions and
/// the Company scope), locks the book-adjustment sources, and
/// runs the matching command service on that unit.
pub trait FinanceBookAdjustmentCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceBookAdjustmentPrepareRequest<'a>,
    ) -> FinanceBookAdjustmentCommandHttpFuture<'a, PreparedBookAdjustmentResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceBookAdjustmentDecideRequest<'a>,
    ) -> FinanceBookAdjustmentCommandHttpFuture<'a, DecidedBookAdjustmentResult>;
    fn reverse<'a>(
        &'a self,
        request: FinanceBookAdjustmentReverseRequest<'a>,
    ) -> FinanceBookAdjustmentCommandHttpFuture<'a, ReversedBookAdjustmentResult>;
}

pub struct FinanceBookAdjustmentCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceBookAdjustmentCommandHttpBackend>,
}

pub struct FinanceBookAdjustmentCommandHttpState {
    targets: BTreeMap<(String, String), FinanceBookAdjustmentCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceBookAdjustmentCommandHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Review the book adjustment details.")
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the book adjustment decision.")
}

fn invalid_reverse() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the book adjustment reversal.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceBookAdjustmentWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceBookAdjustmentWorkspaceOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(body: &FinanceBookAdjustmentCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceBookAdjustmentCommandHttpState {
    pub fn new(targets: Vec<FinanceBookAdjustmentCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceBookAdjustmentWorkspaceOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceBookAdjustmentCommandHttpTarget>,
        policy: FinanceBookAdjustmentWorkspaceOriginPolicy,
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
                    "FINANCE_BOOK_ADJUSTMENT_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller book adjustment request.")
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
            // Every schema field is required (no defaults), so a
            // missing key must not default silently (Zod rejects the
            // absent field). Unknown keys strip, like Zod.
            let object = value.as_object().ok_or_else(invalid_prepare)?;
            if ![
                "chartId",
                "periodId",
                "entryDate",
                "lines",
                "primaryJournalId",
                "reason",
            ]
            .iter()
            .all(|key| object.contains_key(*key))
            {
                return Err(invalid_prepare());
            }
            let input: BookAdjustmentPrepareInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_book_adjustment_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceBookAdjustmentPrepareRequest {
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
                &FinanceBookAdjustmentCommandResponse { data },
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
        adjustment_id: &str,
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
            let object = value.as_object().ok_or_else(invalid_decide)?;
            if !["expectedVersion", "reason"]
                .iter()
                .all(|key| object.contains_key(*key))
            {
                return Err(invalid_decide());
            }
            let input: BookAdjustmentDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_book_adjustment_decision_input(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceBookAdjustmentDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    adjustment_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceBookAdjustmentCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    /// Exact reverse handler used by both the Router and owner tests.
    pub async fn reverse(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        adjustment_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_reverse)?;
            if !["expectedVersion", "reason", "periodId", "entryDate"]
                .iter()
                .all(|key| object.contains_key(*key))
            {
                return Err(invalid_reverse());
            }
            let input: BookAdjustmentReversalInput =
                serde_json::from_value(value).map_err(|_| invalid_reverse())?;
            validate_book_adjustment_reversal_input(&input).map_err(|_| invalid_reverse())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .reverse(FinanceBookAdjustmentReverseRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    adjustment_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceBookAdjustmentCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceBookAdjustmentCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceBookAdjustmentCommandHttpState>>,
    Path((slug, adjustment_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &adjustment_id, &action, request)
        .await
}

async fn reverse_handler(
    State(state): State<Arc<FinanceBookAdjustmentCommandHttpState>>,
    Path((slug, adjustment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .reverse(&headers, &slug, &adjustment_id, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_book_adjustment_command_http_router(
    targets: Vec<FinanceBookAdjustmentCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_book_adjustment_command_http_router_with_origin_policy(
        targets,
        FinanceBookAdjustmentWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_book_adjustment_command_http_router_with_origin_policy(
    targets: Vec<FinanceBookAdjustmentCommandHttpTarget>,
    policy: FinanceBookAdjustmentWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceBookAdjustmentCommandHttpState::new_with_origin_policy(targets, policy)?;
    // The literal `reverse` route is registered before the
    // `{action}` decide route so `/reverse` always reaches the
    // reversal handler (matchit static-segment precedence is
    // verified by the router test at paste time).
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/book-adjustments",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/book-adjustments/{adjustment_id}/reverse",
            post(reverse_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/book-adjustments/{adjustment_id}/{action}",
            post(decide_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "book-adjustment-command-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/book-adjustments";
    const DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/book-adjustments/adj-1/post";
    const REVERSE_ROUTE: &str = "/api/v1/holdings/acme/finance/book-adjustments/adj-1/reverse";
    const VALID_PREPARE: &[u8] = br#"{"chartId":"secondary","periodId":"period-1","entryDate":"2026-02-01","lines":[{"accountId":"cash-s","debit":"125.50","credit":"0.00"},{"accountId":"suspense-s","debit":"0.00","credit":"125.50"}],"primaryJournalId":"primary-journal-1","reason":"Correct the secondary projection."}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Reviewed the projection."}"#;
    const VALID_REVERSE: &[u8] = br#"{"expectedVersion":2,"reason":"Reverse the posted adjustment.","periodId":"period-2","entryDate":"2026-03-01"}"#;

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

    impl FinanceBookAdjustmentCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceBookAdjustmentPrepareRequest<'a>,
        ) -> FinanceBookAdjustmentCommandHttpFuture<'a, PreparedBookAdjustmentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.chart_id,
                    request.input.primary_journal_id,
                    request.input.lines.len(),
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(PreparedBookAdjustmentResult {
                    id: "adj-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    source_hash: "hash-1".to_owned(),
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceBookAdjustmentDecideRequest<'a>,
        ) -> FinanceBookAdjustmentCommandHttpFuture<'a, DecidedBookAdjustmentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.adjustment_id,
                    request.action,
                    request.input.expected_version,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(DecidedBookAdjustmentResult {
                    id: request.adjustment_id.to_owned(),
                    status: "posted".to_owned(),
                    version: request.input.expected_version + 1,
                    journal_id: Some("journal-1".to_owned()),
                })
            })
        }

        fn reverse<'a>(
            &'a self,
            request: FinanceBookAdjustmentReverseRequest<'a>,
        ) -> FinanceBookAdjustmentCommandHttpFuture<'a, ReversedBookAdjustmentResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "reverse|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.adjustment_id,
                    request.input.period_id,
                    request.input.expected_version,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(ReversedBookAdjustmentResult {
                    id: request.adjustment_id.to_owned(),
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
            finance_book_adjustment_command_http_router(vec![FinanceBookAdjustmentCommandHttpTarget {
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
        fn target() -> FinanceBookAdjustmentCommandHttpTarget {
            FinanceBookAdjustmentCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_book_adjustment_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_book_adjustment_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_BOOK_ADJUSTMENT_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match finance_book_adjustment_command_http_router(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_BOOK_ADJUSTMENT_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn command_router_success_pins_status_bytes_and_headers() {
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
            br#"{"data":{"id":"adj-1","status":"draft","version":1,"sourceHash":"hash-1"}}"#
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
            br#"{"data":{"id":"adj-1","status":"posted","version":2,"journalId":"journal-1"}}"#
        );
        // The literal `reverse` segment must reach the reversal
        // handler, not the `{action}` decide route.
        let (status, head, body) = http_raw(
            addr,
            &request(REVERSE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_REVERSE),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"adj-1","status":"reversed","version":3,"reversalJournalId":"owned-reversal-1"}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "prepare|acme.example.com|acme|book-adjustment-command-1|secondary|primary-journal-1|2",
                "decide|acme.example.com|acme|book-adjustment-command-1|adj-1|post|1",
                "reverse|acme.example.com|acme|book-adjustment-command-1|adj-1|period-2|2",
            ]
        );
    }

    #[tokio::test]
    async fn command_router_transport_errors_pin_bytes_codes_and_order() {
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
        let invalid_prepare = exact_error("VALIDATION_FAILED", "Review the book adjustment details.");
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
                    "/api/v1/holdings/other/finance/book-adjustments",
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
                    "/api/v1/holdings/acme/finance/book-adjustments/adj-1/bogus",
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
                    br#"{"chartId":"secondary","periodId":"period-1","entryDate":"2026-02-01","lines":[{"accountId":"cash-s","debit":"125.50","credit":"0.00"},{"accountId":"suspense-s","debit":"0.00","credit":"125.50"}],"primaryJournalId":"primary-journal-1"}"#,
                ),
                422,
                invalid_prepare.clone(),
            ),
            (
                request(
                    REVERSE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"expectedVersion":2,"reason":"Reverse the posted adjustment.","periodId":"period-2"}"#,
                ),
                422,
                exact_error("VALIDATION_FAILED", "Review the book adjustment reversal."),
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
