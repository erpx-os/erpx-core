//! Owner-local HTTP ingress for the native Finance accrual commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/accrual-schedules` (201),
//! `POST finance/accrual-schedules/{id}/approve|cancel` (200),
//! `POST finance/accrual-schedules/{id}/prepare` (201) and
//! `POST finance/accrual-runs/{id}/post` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, `finance.write`/`finance.approve` permissions, the
//! `finance.accounting` purchase decision, Company scope and the
//! serializable owner unit (including
//! `lock_finance_accrual_command_sources` and the command service in
//! `finance_accrual_command`) remain composition responsibilities
//! supplied through the backend trait; the router never mints a session,
//! actor, Company scope or permission.
use super::finance_accrual_command::{
    AccrualCreateResult, AccrualDecisionInput, AccrualDecisionResult, AccrualPostResult,
    AccrualPrepareResult, AccrualScheduleInput, validate_decision_input, validate_schedule_input,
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

pub type FinanceAccrualCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceAccrualCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceAccrualCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceAccrualCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: AccrualScheduleInput,
}

pub struct FinanceAccrualDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub schedule_id: &'a str,
    /// Validated literal: `approve` or `cancel`.
    pub action: &'static str,
    pub input: AccrualDecisionInput,
}

pub struct FinanceAccrualPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub schedule_id: &'a str,
}

pub struct FinanceAccrualPostRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub run_id: &'a str,
    pub input: AccrualDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinanceAccrualCommandHttpBackend: Send + Sync {
    fn create<'a>(
        &'a self,
        request: FinanceAccrualCreateRequest<'a>,
    ) -> FinanceAccrualCommandHttpFuture<'a, AccrualCreateResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceAccrualDecideRequest<'a>,
    ) -> FinanceAccrualCommandHttpFuture<'a, AccrualDecisionResult>;
    fn prepare<'a>(
        &'a self,
        request: FinanceAccrualPrepareRequest<'a>,
    ) -> FinanceAccrualCommandHttpFuture<'a, AccrualPrepareResult>;
    fn post<'a>(
        &'a self,
        request: FinanceAccrualPostRequest<'a>,
    ) -> FinanceAccrualCommandHttpFuture<'a, AccrualPostResult>;
}

pub struct FinanceAccrualCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceAccrualCommandHttpBackend>,
}

pub struct FinanceAccrualCommandHttpState {
    targets: BTreeMap<(String, String), FinanceAccrualCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAccrualCommandHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Review the accrual schedule details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the accrual decision.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAccrualCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAccrualCommandOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(body: &FinanceAccrualCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceAccrualCommandHttpState {
    pub fn new(targets: Vec<FinanceAccrualCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccrualCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAccrualCommandHttpTarget>,
        policy: FinanceAccrualCommandOriginPolicy,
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
                    "FINANCE_ACCRUAL_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller accrual request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact create handler used by both the Router and owner tests.
    pub async fn create(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: AccrualScheduleInput =
                serde_json::from_value(value).map_err(|_| invalid_create())?;
            validate_schedule_input(&input).map_err(|_| invalid_create())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create(FinanceAccrualCreateRequest {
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
            Ok(data) => bounded(&FinanceAccrualCommandResponse { data }, StatusCode::CREATED),
            Err(error) => error_response(error),
        }
    }

    /// Exact schedule-action handler (`approve`/`cancel`/`prepare`).
    pub async fn schedule_action(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        schedule_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            match action {
                "approve" | "cancel" => {
                    let input: AccrualDecisionInput =
                        serde_json::from_value(value).map_err(|_| invalid_decision())?;
                    validate_decision_input(&input).map_err(|_| invalid_decision())?;
                    let key = self.command_key(headers)?;
                    let action: &'static str = if action == "approve" {
                        "approve"
                    } else {
                        "cancel"
                    };
                    let data = target
                        .target
                        .backend
                        .decide(FinanceAccrualDecideRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            schedule_id,
                            action,
                            input,
                        })
                        .await?;
                    Ok((ScheduleOutcome::Decide(data), StatusCode::OK))
                }
                "prepare" => {
                    let key = self.command_key(headers)?;
                    let data = target
                        .target
                        .backend
                        .prepare(FinanceAccrualPrepareRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            schedule_id,
                        })
                        .await?;
                    Ok((ScheduleOutcome::Prepare(data), StatusCode::CREATED))
                }
                _ => Err(action_not_found()),
            }
        }
        .await;
        match outcome {
            Ok((ScheduleOutcome::Decide(data), _)) => {
                bounded(&FinanceAccrualCommandResponse { data }, StatusCode::OK)
            }
            Ok((ScheduleOutcome::Prepare(data), _)) => {
                bounded(&FinanceAccrualCommandResponse { data }, StatusCode::CREATED)
            }
            Err(error) => error_response(error),
        }
    }

    /// Exact run-post handler used by both the Router and owner tests.
    pub async fn run_action(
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
            if action != "post" {
                return Err(action_not_found());
            }
            let input: AccrualDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .post(FinanceAccrualPostRequest {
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
            Ok(data) => bounded(&FinanceAccrualCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

enum ScheduleOutcome {
    Decide(AccrualDecisionResult),
    Prepare(AccrualPrepareResult),
}

async fn create_handler(
    State(state): State<Arc<FinanceAccrualCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create(&headers, &slug, request).await
}

async fn schedule_action_handler(
    State(state): State<Arc<FinanceAccrualCommandHttpState>>,
    Path((slug, schedule_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .schedule_action(&headers, &slug, &schedule_id, &action, request)
        .await
}

async fn run_action_handler(
    State(state): State<Arc<FinanceAccrualCommandHttpState>>,
    Path((slug, run_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .run_action(&headers, &slug, &run_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_accrual_command_http_router(
    targets: Vec<FinanceAccrualCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_accrual_command_http_router_with_origin_policy(
        targets,
        FinanceAccrualCommandOriginPolicy::Production,
    )
}

pub fn finance_accrual_command_http_router_with_origin_policy(
    targets: Vec<FinanceAccrualCommandHttpTarget>,
    policy: FinanceAccrualCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAccrualCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accrual-schedules",
            post(create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accrual-schedules/{schedule_id}/{action}",
            post(schedule_action_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accrual-runs/{run_id}/{action}",
            post(run_action_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "accrual-command-1";
    const CREATE_ROUTE: &str = "/api/v1/holdings/acme/finance/accrual-schedules";
    const VALID_CREATE: &[u8] = br#"{"description":"Monthly rent accrual","debitAccountId":"acct-debit","creditAccountId":"acct-credit","currency":"THB","total":"1200.50","startDate":"2025-01-01","endDate":"2025-12-01","frequency":"monthly"}"#;
    const VALID_DECISION: &[u8] = br#"{"expectedVersion":1,"reason":"Reviewed the schedule."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceAccrualCommandHttpBackend for Fake {
        fn create<'a>(
            &'a self,
            request: FinanceAccrualCreateRequest<'a>,
        ) -> FinanceAccrualCommandHttpFuture<'a, AccrualCreateResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "create|{}|{}|{}|{}",
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.currency,
                    request.input.total
                ));
                Ok(AccrualCreateResult {
                    id: format!("accrual-{}", request.key.as_str()),
                    description: request.input.description.clone(),
                    status: "draft".to_owned(),
                    version: 1,
                    period_count: 12,
                    total: request.input.total.clone(),
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceAccrualDecideRequest<'a>,
        ) -> FinanceAccrualCommandHttpFuture<'a, AccrualDecisionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}",
                    request.schedule_id, request.action, request.input.expected_version
                ));
                Ok(AccrualDecisionResult {
                    id: request.schedule_id.to_owned(),
                    status: if request.action == "approve" {
                        "active"
                    } else {
                        "cancelled"
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn prepare<'a>(
            &'a self,
            request: FinanceAccrualPrepareRequest<'a>,
        ) -> FinanceAccrualCommandHttpFuture<'a, AccrualPrepareResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}",
                    request.schedule_id,
                    request.key.as_str()
                ));
                Ok(AccrualPrepareResult {
                    id: format!("accrual-run-{}", request.key.as_str()),
                    schedule_id: request.schedule_id.to_owned(),
                    journal_id: format!("journal-accrual-run-{}", request.key.as_str()),
                    period_start: "2025-01-01".to_owned(),
                    period_end: "2025-01-31".to_owned(),
                    amount_minor: 10000,
                    status: "prepared".to_owned(),
                    version: 1,
                })
            })
        }

        fn post<'a>(
            &'a self,
            request: FinanceAccrualPostRequest<'a>,
        ) -> FinanceAccrualCommandHttpFuture<'a, AccrualPostResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "post|{}|{}",
                    request.run_id, request.input.expected_version
                ));
                Ok(AccrualPostResult {
                    id: request.run_id.to_owned(),
                    status: "posted".to_owned(),
                    version: request.input.expected_version + 1,
                    journal_id: "journal-1".to_owned(),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_accrual_command_http_router(vec![FinanceAccrualCommandHttpTarget {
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
    async fn accrual_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                CREATE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_CREATE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"accrual-accrual-command-1","description":"Monthly rent accrual","status":"draft","version":1,"periodCount":12,"total":"1200.50"}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/accrual-schedules/sched-1/approve",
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
            br#"{"data":{"id":"sched-1","status":"active","version":2}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/accrual-schedules/sched-1/prepare",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                b"{}",
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"accrual-run-accrual-command-1","scheduleId":"sched-1","journalId":"journal-accrual-run-accrual-command-1","periodStart":"2025-01-01","periodEnd":"2025-01-31","amountMinor":10000,"status":"prepared","version":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/accrual-runs/run-1/post",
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
            br#"{"data":{"id":"run-1","status":"posted","version":2,"journalId":"journal-1"}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "create|acme|accrual-command-1|THB|1200.50",
                "decide|sched-1|approve|1",
                "prepare|sched-1|accrual-command-1",
                "post|run-1|1",
            ]
        );
    }

    #[tokio::test]
    async fn accrual_router_transport_errors_pin_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(CREATE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_CREATE),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/accrual-schedules/sched-1/reopen",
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
                CREATE_ROUTE,
                Some(HOST),
                Some("https://evil.example.com"),
                Some(KEY),
                VALID_CREATE,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                CREATE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                br#"{"description":"x"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"VALIDATION_FAILED","message":"Review the accrual schedule details."}}"#
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceAccrualCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_accrual_command_http_router(vec![target(), target()]).is_err());
    }
}
