//! Owner-local HTTP ingress for the native Finance accounting-profile commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/accounting-profiles` (201) and
//! `POST finance/accounting-profiles/{id}/approve|reject` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, `finance.write`/`finance.approve` permissions, the
//! shared-configuration purchase decision, Company scope and the
//! serializable owner unit (including
//! `lock_accounting_profile_command_sources` and the command service in
//! `accounting_profiles_command`) remain composition responsibilities
//! supplied through the backend trait; the router never mints a session,
//! actor, Company scope or permission.
use super::accounting_profiles_command::{
    AccountingProfileCommandResult, AccountingProfileDecisionInput, AccountingProfileInput,
    validate_decision_input, validate_prepare_input,
};
use super::accounting_profiles_list_http::FinanceAccountingProfilesOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceAccountingProfilesCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceAccountingProfilesCommandResponse {
    pub data: AccountingProfileCommandResult,
}

pub struct FinanceAccountingProfilesPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: AccountingProfileInput,
}

pub struct FinanceAccountingProfilesDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub profile_id: &'a str,
    /// Validated literal: `approve` or `reject`.
    pub action: &'static str,
    pub input: AccountingProfileDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including the write /
/// approve grants, the configuration purchase decision and the Company
/// scope), locks the profile sources, and runs the matching command
/// service on that unit.
pub trait FinanceAccountingProfilesCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceAccountingProfilesPrepareRequest<'a>,
    ) -> FinanceAccountingProfilesCommandHttpFuture<'a, AccountingProfileCommandResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceAccountingProfilesDecideRequest<'a>,
    ) -> FinanceAccountingProfilesCommandHttpFuture<'a, AccountingProfileCommandResult>;
}

pub struct FinanceAccountingProfilesCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceAccountingProfilesCommandHttpBackend>,
}

pub struct FinanceAccountingProfilesCommandHttpState {
    targets: BTreeMap<(String, String), FinanceAccountingProfilesCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAccountingProfilesCommandHttpTarget,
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
        "Review the statutory accounting profile details.",
    )
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the accounting profile decision.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAccountingProfilesOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAccountingProfilesOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to 413,
    // so this exact code pins the status (revenue-recognition parity).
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

fn bounded(body: &FinanceAccountingProfilesCommandResponse, status: StatusCode) -> Response {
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

impl FinanceAccountingProfilesCommandHttpState {
    pub fn new(
        targets: Vec<FinanceAccountingProfilesCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccountingProfilesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAccountingProfilesCommandHttpTarget>,
        policy: FinanceAccountingProfilesOriginPolicy,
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
                    "FINANCE_ACCOUNTING_PROFILES_HTTP_CONFIGURATION_INVALID",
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

    async fn read_input(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller profile request.")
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
            let value = self.read_input(request).await?;
            let input: AccountingProfileInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_prepare_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceAccountingProfilesPrepareRequest {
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
                &FinanceAccountingProfilesCommandResponse { data },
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
        profile_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let action = match action {
                "approve" => "approve",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let input: AccountingProfileDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_decision_input(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceAccountingProfilesDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    profile_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceAccountingProfilesCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceAccountingProfilesCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceAccountingProfilesCommandHttpState>>,
    Path((slug, profile_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &profile_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_accounting_profiles_command_http_router(
    targets: Vec<FinanceAccountingProfilesCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_accounting_profiles_command_http_router_with_origin_policy(
        targets,
        FinanceAccountingProfilesOriginPolicy::Production,
    )
}

pub fn finance_accounting_profiles_command_http_router_with_origin_policy(
    targets: Vec<FinanceAccountingProfilesCommandHttpTarget>,
    policy: FinanceAccountingProfilesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAccountingProfilesCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accounting-profiles",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accounting-profiles/{profile_id}/{action}",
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
    const KEY: &str = "profile-command-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/accounting-profiles";
    const DECIDE_ROUTE: &str =
        "/api/v1/holdings/acme/finance/accounting-profiles/profile-1/approve";
    const VALID_PREPARE: &[u8] = br#"{"statutoryChartId":"chart-1","standard":"TFRS for NPAEs","fiscalStartMonth":1,"effectiveDate":"2026-01-01","eligibilityEvidence":"Thai NPAEs eligibility confirmed","policyEvidence":"Company accounting policies approved.","taxBasis":"current_tax","inventoryPolicy":"moving_average","depreciationPolicy":"straight_line"}"#;
    const VALID_DECIDE: &[u8] =
        br#"{"expectedVersion":1,"reason":"Reviewed eligibility evidence."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Mutex<Option<(FailureKind, &'static str, &'static str)>>,
    }

    impl FinanceAccountingProfilesCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceAccountingProfilesPrepareRequest<'a>,
        ) -> FinanceAccountingProfilesCommandHttpFuture<'a, AccountingProfileCommandResult>
        {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.statutory_chart_id,
                    request.input.standard,
                ));
                if let Some((kind, code, message)) = *self.error.lock().unwrap() {
                    return Err(BusinessError::new(kind, code, message));
                }
                Ok(AccountingProfileCommandResult {
                    id: format!("accounting-profile-{}", request.key.as_str()),
                    status: "draft".to_owned(),
                    version: 1,
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceAccountingProfilesDecideRequest<'a>,
        ) -> FinanceAccountingProfilesCommandHttpFuture<'a, AccountingProfileCommandResult>
        {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.profile_id,
                    request.action,
                    request.input.expected_version,
                    request.input.reason,
                ));
                if let Some((kind, code, message)) = *self.error.lock().unwrap() {
                    return Err(BusinessError::new(kind, code, message));
                }
                Ok(AccountingProfileCommandResult {
                    id: request.profile_id.to_owned(),
                    status: if request.action == "approve" {
                        "approved"
                    } else {
                        "rejected"
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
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
        let router = finance_accounting_profiles_command_http_router(vec![
            FinanceAccountingProfilesCommandHttpTarget {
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
    async fn command_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                PREPARE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"accounting-profile-profile-command-1","status":"draft","version":1}}"#
        );

        let (status, head, body) = http_raw(
            addr,
            &request(
                DECIDE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"profile-1","status":"approved","version":2}}"#
        );

        // Absent Origin is admitted (only a mismatched Origin fails).
        let (status, _head, _body) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), None, Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "prepare|acme.example.com|acme|profile-command-1|chart-1|TFRS for NPAEs",
                "decide|acme.example.com|acme|profile-command-1|profile-1|approve|1|Reviewed eligibility evidence.",
                "decide|acme.example.com|acme|profile-command-1|profile-1|approve|1|Reviewed eligibility evidence.",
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
        let invalid_json = exact_error("INVALID_JSON", "Request body must be valid JSON.");
        let invalid_prepare = exact_error(
            "VALIDATION_FAILED",
            "Review the statutory accounting profile details.",
        );
        let invalid_decide = exact_error(
            "VALIDATION_FAILED",
            "Review the accounting profile decision.",
        );
        let oversize = exact_error("BODY_TOO_LARGE", "Use a smaller profile request.");

        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(
                    "/api/v1/holdings/other/finance/accounting-profiles",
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
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some("https://evil.example"),
                    Some(KEY),
                    VALID_PREPARE,
                ),
                403,
                origin_forbidden,
            ),
            (
                request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_PREPARE),
                422,
                key_required,
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some("k1"),
                    VALID_PREPARE,
                ),
                422,
                exact_error(
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                ),
            ),
            // Retained order: schema validation precedes the key gate.
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    None,
                    br#"{"standard":"IFRS"}"#,
                ),
                422,
                invalid_prepare.clone(),
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"standard":"IFRS"}"#,
                ),
                422,
                invalid_prepare,
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    b"not-json",
                ),
                422,
                invalid_json.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/acme/finance/accounting-profiles/profile-1/post",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                404,
                action_not_found,
            ),
            (
                request(
                    DECIDE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"expectedVersion":0,"reason":"short"}"#,
                ),
                422,
                invalid_decide,
            ),
            (
                request(
                    PREPARE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    &vec![b' '; BODY_LIMIT + 1],
                ),
                413,
                oversize,
            ),
        ];
        for (raw, expected_status, expected_body) in cases {
            let (status, _head, body) = http_raw(addr, &raw).await;
            assert_eq!(
                status,
                expected_status,
                "body: {}",
                String::from_utf8_lossy(&body)
            );
            assert_eq!(body, expected_body.as_bytes());
        }

        // Backend business errors pass through with their kind mapping.
        *fake.error.lock().unwrap() = Some((
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "Refresh the profile before reviewing it.",
        ));
        let (status, _head, body) = http_raw(
            addr,
            &request(
                DECIDE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            exact_error(
                "VERSION_CONFLICT",
                "Refresh the profile before reviewing it."
            )
            .as_bytes()
        );
        let _ = invalid_json;
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceAccountingProfilesCommandHttpBackend for Backend {
            fn prepare<'a>(
                &'a self,
                _request: FinanceAccountingProfilesPrepareRequest<'a>,
            ) -> FinanceAccountingProfilesCommandHttpFuture<'a, AccountingProfileCommandResult>
            {
                Box::pin(async { Err(missing()) })
            }
            fn decide<'a>(
                &'a self,
                _request: FinanceAccountingProfilesDecideRequest<'a>,
            ) -> FinanceAccountingProfilesCommandHttpFuture<'a, AccountingProfileCommandResult>
            {
                Box::pin(async { Err(missing()) })
            }
        }
        let target = |host: &str, origin: &str| FinanceAccountingProfilesCommandHttpTarget {
            host: host.to_owned(),
            holding_slug: "acme".to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(
            finance_accounting_profiles_command_http_router(vec![
                target(HOST, ORIGIN),
                target(HOST, ORIGIN),
            ])
            .is_err()
        );
        assert!(
            finance_accounting_profiles_command_http_router(vec![target(
                HOST,
                "https://other.example.com",
            )])
            .is_err()
        );
        assert!(
            finance_accounting_profiles_command_http_router(vec![target(HOST, ORIGIN)]).is_ok()
        );
    }
}
