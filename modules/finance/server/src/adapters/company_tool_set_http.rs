//! Owner-local HTTP ingress for the native Finance company-tool
//! set command.
//!
//! Canonical public successor of the TS catch-all arm
//! `POST finance/company-tools` (200). Transport facts only, in
//! retained handler order: registered Host/Holding target, exact
//! origin, bounded JSON body, schema-valid input, then the
//! `Idempotency-Key` gate (`needCommand`). The Account session, the
//! `finance.write` permission, the purchase decision, Company scope
//! and the serializable owner unit (including
//! `lock_company_tool_set_sources` and the command service in
//! `company_tool_set`) remain composition responsibilities supplied
//! through the backend trait; the router never mints a session,
//! actor, Company scope or permission.
use super::company_tool_set::{
    CompanyToolSetInput, SetCompanyToolResult, validate_company_tool_input,
};
use super::company_tools_list_http::FinanceCompanyToolsOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceCompanyToolSetHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceCompanyToolSetResponse<T> {
    pub data: T,
}

pub struct FinanceCompanyToolSetHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: CompanyToolSetInput,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including the
/// write grant, the purchase decision and the Company scope), locks
/// the company-tools sources, and runs the set command on that unit.
pub trait FinanceCompanyToolSetHttpBackend: Send + Sync {
    fn set_company_tool<'a>(
        &'a self,
        request: FinanceCompanyToolSetHttpRequest<'a>,
    ) -> FinanceCompanyToolSetHttpFuture<'a, SetCompanyToolResult>;
}

pub struct FinanceCompanyToolSetHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceCompanyToolSetHttpBackend>,
}

pub struct FinanceCompanyToolSetHttpState {
    targets: BTreeMap<(String, String), FinanceCompanyToolSetHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceCompanyToolSetHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

fn invalid_set() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the company tool change.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceCompanyToolsOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceCompanyToolsOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(body: &FinanceCompanyToolSetResponse<T>, status: StatusCode) -> Response {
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

impl FinanceCompanyToolSetHttpState {
    pub fn new(targets: Vec<FinanceCompanyToolSetHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceCompanyToolsOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceCompanyToolSetHttpTarget>,
        policy: FinanceCompanyToolsOriginPolicy,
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
                    "FINANCE_COMPANY_TOOL_SET_HTTP_CONFIGURATION_INVALID",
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

    async fn read_input(&self, request: Request) -> Result<CompanyToolSetInput, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller company tool request.")
            })?;
        let value = serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())?;
        // `expectedVersion: 0` and `enabled: false` are valid values,
        // so a missing required key must not default silently (Zod
        // rejects the absent field). Unknown keys strip, like Zod.
        let object = value.as_object().ok_or_else(invalid_set)?;
        if !["tool", "enabled", "expectedVersion", "reason"]
            .iter()
            .all(|key| object.contains_key(*key))
        {
            return Err(invalid_set());
        }
        let input: CompanyToolSetInput =
            serde_json::from_value(value).map_err(|_| invalid_set())?;
        validate_company_tool_input(&input).map_err(|_| invalid_set())?;
        Ok(input)
    }

    /// Exact set handler used by both the Router and owner tests.
    pub async fn set_company_tool(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let input = self.read_input(request).await?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .set_company_tool(FinanceCompanyToolSetHttpRequest {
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
                &FinanceCompanyToolSetResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }
}

async fn set_company_tool_handler(
    State(state): State<Arc<FinanceCompanyToolSetHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.set_company_tool(&headers, &slug, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_company_tool_set_http_router(
    targets: Vec<FinanceCompanyToolSetHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_company_tool_set_http_router_with_origin_policy(
        targets,
        FinanceCompanyToolsOriginPolicy::Production,
    )
}

pub fn finance_company_tool_set_http_router_with_origin_policy(
    targets: Vec<FinanceCompanyToolSetHttpTarget>,
    policy: FinanceCompanyToolsOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceCompanyToolSetHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/company-tools",
            post(set_company_tool_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "company-tool-set-1";
    const ROUTE: &str = "/api/v1/holdings/acme/finance/company-tools";
    const VALID_BODY: &[u8] =
        br#"{"tool":"planning","enabled":true,"expectedVersion":2,"reason":"Enable planning."}"#;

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

    impl FinanceCompanyToolSetHttpBackend for Fake {
        fn set_company_tool<'a>(
            &'a self,
            request: FinanceCompanyToolSetHttpRequest<'a>,
        ) -> FinanceCompanyToolSetHttpFuture<'a, SetCompanyToolResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "set|{}|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.tool,
                    request.input.enabled,
                    request.input.expected_version,
                    request.input.reason,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(SetCompanyToolResult {
                    id: "company-1:planning".to_owned(),
                    version: request.input.expected_version + 1,
                    enabled: request.input.enabled,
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
            finance_company_tool_set_http_router(vec![FinanceCompanyToolSetHttpTarget {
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
        fn target() -> FinanceCompanyToolSetHttpTarget {
            FinanceCompanyToolSetHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_company_tool_set_http_router(vec![target()]).is_ok());
        let duplicate = match finance_company_tool_set_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_COMPANY_TOOL_SET_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match finance_company_tool_set_http_router(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_COMPANY_TOOL_SET_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn command_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, head, body) = http_raw(
            addr,
            &request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"company-1:planning","version":3,"enabled":true}}"#
        );
        // Absent Origin is admitted (only a mismatched Origin fails).
        let (status, _head, _body) = http_raw(
            addr,
            &request(ROUTE, Some(HOST), None, Some(KEY), VALID_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "set|acme.example.com|acme|company-tool-set-1|planning|true|2|Enable planning.",
                "set|acme.example.com|acme|company-tool-set-1|planning|true|2|Enable planning.",
            ]
        );
    }

    #[tokio::test]
    async fn command_router_transport_errors_pin_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let not_found = exact_error("NOT_FOUND", "Not found.");
        let origin_forbidden = exact_error("ORIGIN_FORBIDDEN", "Use the application origin.");
        let key_required = exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
        let key_invalid = exact_error(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        );
        let invalid_set = exact_error("VALIDATION_FAILED", "Review the company tool change.");
        let too_large = exact_error("BODY_TOO_LARGE", "Use a smaller company tool request.");
        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(ROUTE, Some(HOST), Some(ORIGIN), None, VALID_BODY),
                422,
                key_required.clone(),
            ),
            (
                request(ROUTE, Some(HOST), Some(ORIGIN), Some("bad key!"), VALID_BODY),
                422,
                key_invalid.clone(),
            ),
            (
                request(
                    ROUTE,
                    Some(HOST),
                    Some("https://evil.example.com"),
                    Some(KEY),
                    VALID_BODY,
                ),
                403,
                origin_forbidden.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/other/finance/company-tools",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_BODY,
                ),
                404,
                not_found.clone(),
            ),
            (
                request(
                    ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"tool":"nope","enabled":true,"expectedVersion":2,"reason":"Enable planning."}"#,
                ),
                422,
                invalid_set.clone(),
            ),
            (
                request(
                    ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"tool":"planning","expectedVersion":2,"reason":"Enable planning."}"#,
                ),
                422,
                invalid_set.clone(),
            ),
        ];
        for (raw, want_status, want_body) in cases {
            let (status, _head, body) = http_raw(addr, &raw).await;
            assert_eq!(status, want_status, "{}", String::from_utf8_lossy(&body));
            assert_eq!(body, want_body.as_bytes());
        }
        let long_reason = "x".repeat(70_000);
        let long_body = format!(
            "{{\"tool\":\"planning\",\"enabled\":true,\"expectedVersion\":2,\"reason\":\"{long_reason}\"}}"
        );
        let (status, _head, body) = http_raw(
            addr,
            &request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), long_body.as_bytes()),
        )
        .await;
        assert_eq!(status, 413);
        assert_eq!(body, too_large.as_bytes());
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}
