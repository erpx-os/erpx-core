//! Native HTTP ingress for Finance revenue-obligation recognition.
//!
//! Transport facts only: registered Host/Holding targets, origin, idempotency,
//! bounded JSON and error mapping. Normal Account session resolution, current
//! Company/branch/department scope and the serializable owner unit are supplied
//! by the composition backend, which must implement
//! `RevenueRecognitionHttpBackend`.
use crate::adapters::revenue_recognition::{RevenueRecognitionInput, RevenueRecognitionResult};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, Json, Path, Request, Router, State, StatusCode, header, post, to_bytes,
};
use erpx_platform_runtime_server::public::http_support::{IntoResponse, Response};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type RevenueRecognitionHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct RevenueRecognitionResponse {
    pub data: RevenueRecognitionResult,
}

pub struct RevenueRecognitionHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub obligation_id: &'a str,
    pub key: &'a CommandKey,
    pub input: RevenueRecognitionInput,
}

/// Composition-owned authentication, scope and owner-unit adapter. The owner
/// router never mints an actor or a Company.
pub trait RevenueRecognitionHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: RevenueRecognitionHttpCommandRequest<'a>,
    ) -> RevenueRecognitionHttpFuture<'a, RevenueRecognitionResponse>;
}

pub struct RevenueRecognitionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn RevenueRecognitionHttpBackend>,
}

struct RevenueRecognitionHttpState {
    targets: BTreeMap<(String, String, String), RevenueRecognitionHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn obligation_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "OBLIGATION_NOT_FOUND",
        "Revenue obligation not found.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Revenue recognition period, date and amount are required.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        if rest.is_empty()
            || rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
        {
            return false;
        }
        if let Some((host, port)) = rest.rsplit_once(':') {
            return host.ends_with(".erpx.localhost") && port == "3443";
        }
        true
    })
}

pub fn revenue_recognition_router(
    targets: Vec<RevenueRecognitionHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.company_id.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company_id.clone(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "FINANCE_REVENUE_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/revenue-obligations/{obligation_id}/recognize",
            post(recognize),
        )
        .with_state(Arc::new(RevenueRecognitionHttpState {
            targets: configured,
        })))
}

fn status(kind: FailureKind) -> StatusCode {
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
    // so this exact code pins the status.
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status(error.kind)
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded<T: Serialize>(body: &T) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response.headers_mut().insert(
            name,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(value),
        );
    }
    response
}

fn target<'a>(
    state: &'a RevenueRecognitionHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RevenueRecognitionHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(
        headers,
        HeaderName::from_static("x-erpx-context-company"),
    )?;
    if let Some(company) = requested {
        if let Some(target) =
            state
                .targets
                .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
        {
            return Ok(target);
        }
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if candidates.next().is_some() {
        return Err(if requested.is_some() {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )
        } else {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )
        });
    }
    Ok(target)
}

async fn recognize(
    State(state): State<Arc<RevenueRecognitionHttpState>>,
    Path((slug, obligation_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        // Retained TS checks the obligation id (empty, `/`, `\`, over the
        // 200 UTF-16-unit bound, or control characters) before the target,
        // origin and key, with the domain's OBLIGATION_NOT_FOUND contract.
        if obligation_id.is_empty()
            || obligation_id.encode_utf16().count() > 200
            || obligation_id
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            return Err(obligation_not_found());
        }
        let target = target(&state, request.headers(), &slug)?;
        if unique_header(request.headers(), header::ORIGIN)?
            .is_some_and(|value| value != target.origin)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(
            request.headers(),
            HeaderName::from_static("idempotency-key"),
        )?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })
        .and_then(|value| {
            CommandKey::new(value).map_err(|_| {
                BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
            })
        })?;
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller recognition request.")
            })?;
        let input: RevenueRecognitionInput =
            serde_json::from_slice(&body).map_err(|_| malformed())?;
        target
            .backend
            .command(RevenueRecognitionHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                obligation_id: &obligation_id,
                key: &key,
                input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(&reply),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // --- Router wire parity (raw HTTP against the composed router) ---
    // Retained TS: modules/finance/ui/src/adapters/server/native-revenue-recognition.ts

    const HOST: &str = "acme.erpx.localhost:3443";
    const ORIGIN: &str = "https://acme.erpx.localhost:3443";
    const KEY: &str = "revenue:recognize:1";
    const ROUTE: &str = "/api/v1/holdings/acme/finance/revenue-obligations/ob-1/recognize";
    const VALID_BODY: &[u8] =
        br#"{"amount":"12.30","periodId":"period-1","entryDate":"2026-01-05"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Mutex<Option<(FailureKind, &'static str, &'static str)>>,
    }

    impl Fake {
        fn set_error(&self, error: Option<(FailureKind, &'static str, &'static str)>) {
            *self.error.lock().unwrap() = error;
        }
    }

    impl RevenueRecognitionHttpBackend for Fake {
        fn command<'a>(
            &'a self,
            request: RevenueRecognitionHttpCommandRequest<'a>,
        ) -> RevenueRecognitionHttpFuture<'a, RevenueRecognitionResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.obligation_id,
                    request.key.as_str(),
                    request.input.amount,
                    request.input.period_id,
                    request.input.entry_date,
                ));
                if let Some((kind, code, message)) = *self.error.lock().unwrap() {
                    return Err(BusinessError::new(kind, code, message));
                }
                Ok(RevenueRecognitionResponse {
                    data: RevenueRecognitionResult {
                        id: request.obligation_id.to_owned(),
                        journal_id: "journal-1".into(),
                        recognized: "12.30".into(),
                    },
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
        let router = revenue_recognition_router(vec![RevenueRecognitionHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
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
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw).await.unwrap();
            // Read until close; a reset after the response (unread request
            // body on early errors) still ends the exchange with its bytes.
            let mut bytes = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                match stream.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(count) => bytes.extend_from_slice(&buf[..count]),
                    Err(_) => break,
                }
            }
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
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

    fn recognize_request(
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
    async fn revenue_recognition_router_success_pins_exact_bytes_codes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(
            body, br#"{"data":{"id":"ob-1","journalId":"journal-1","recognized":"12.30"}}"#,
            "exact success bytes"
        );

        // Absent Origin is admitted (retained TS: only a mismatched Origin fails).
        let (status, _head, body) = http_raw(
            addr,
            &recognize_request(ROUTE, Some(HOST), None, Some(KEY), VALID_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"ob-1","journalId":"journal-1","recognized":"12.30"}}"#
        );

        // A body at exactly the 64 KiB bound (valid JSON, whitespace padded) passes.
        let mut padded = VALID_BODY.to_vec();
        padded.resize(BODY_LIMIT, b' ');
        let (status, _head, _body) = http_raw(
            addr,
            &recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), &padded),
        )
        .await;
        assert_eq!(status, 200);

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "acme.erpx.localhost:3443|acme|ob-1|revenue:recognize:1|12.30|period-1|2026-01-05",
                "acme.erpx.localhost:3443|acme|ob-1|revenue:recognize:1|12.30|period-1|2026-01-05",
                "acme.erpx.localhost:3443|acme|ob-1|revenue:recognize:1|12.30|period-1|2026-01-05",
            ]
        );
    }

    #[tokio::test]
    async fn revenue_recognition_router_transport_errors_pin_exact_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let not_found = exact_error("NOT_FOUND", "Not found.");
        let origin_forbidden = exact_error("ORIGIN_FORBIDDEN", "Use the application origin.");
        let key_required = exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
        let malformed = exact_error(
            "VALIDATION_FAILED",
            "Revenue recognition period, date and amount are required.",
        );
        let oversize = vec![b' '; BODY_LIMIT + 1];

        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            // Unknown holding slug and unknown Host both fail the target lookup.
            (
                recognize_request(
                    "/api/v1/holdings/other/finance/revenue-obligations/ob-1/recognize",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_BODY,
                ),
                404,
                not_found.clone(),
            ),
            (
                recognize_request(
                    ROUTE,
                    Some("other.erpx.localhost:3443"),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_BODY,
                ),
                404,
                not_found.clone(),
            ),
            (
                recognize_request(
                    ROUTE,
                    Some(HOST),
                    Some("https://evil.example"),
                    Some(KEY),
                    VALID_BODY,
                ),
                403,
                origin_forbidden,
            ),
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), None, VALID_BODY),
                422,
                key_required.clone(),
            ),
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some("short"), VALID_BODY),
                422,
                key_required.clone(),
            ),
            (
                recognize_request(
                    ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(&"k".repeat(181)),
                    VALID_BODY,
                ),
                422,
                key_required.clone(),
            ),
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some("bad key!"), VALID_BODY),
                422,
                key_required.clone(),
            ),
            // Retained TS order: the key is checked before the body bound.
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), None, &oversize),
                422,
                key_required,
            ),
            // Retained TS answers 413 BODY_TOO_LARGE for an over-bound body.
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), &oversize),
                413,
                exact_error("BODY_TOO_LARGE", "Use a smaller recognition request."),
            ),
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), b""),
                422,
                malformed.clone(),
            ),
            (
                recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), b"not json"),
                422,
                malformed.clone(),
            ),
            (
                recognize_request(
                    ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"amount":"12.30","periodId":"period-1"}"#,
                ),
                422,
                malformed.clone(),
            ),
            (
                recognize_request(
                    ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"amount":"12.30","periodId":"period-1","entryDate":"2026-01-05","bogus":1}"#,
                ),
                422,
                malformed.clone(),
            ),
            (
                recognize_request(
                    ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"amount":12.30,"periodId":"period-1","entryDate":"2026-01-05"}"#,
                ),
                422,
                malformed,
            ),
        ];
        for (raw, status, expected) in cases {
            let (got, head, body) = http_raw(addr, &raw).await;
            assert_eq!(got, status, "{expected}");
            assert!(head.contains("content-type: application/json"), "{head}");
            assert_eq!(body, expected.as_bytes(), "{expected}");
        }

        // Duplicate Idempotency-Key headers are rejected before the backend.
        let dup = format!(
            "POST {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: {KEY}\r\nIdempotency-Key: revenue:recognize:2\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            VALID_BODY.len()
        );
        let mut raw = dup.into_bytes();
        raw.extend_from_slice(VALID_BODY);
        let (status, _head, body) = http_raw(addr, &raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            exact_error(
                "VALIDATION_FAILED",
                "Use one unambiguous request header value."
            )
            .as_bytes()
        );

        // HTTP/1.0 without a Host header fails the target lookup as NOT_FOUND.
        let mut raw = format!(
            "POST {ROUTE} HTTP/1.0\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: {KEY}\r\nContent-Length: {}\r\n\r\n",
            VALID_BODY.len()
        )
        .into_bytes();
        raw.extend_from_slice(VALID_BODY);
        let (status, _head, body) = http_raw(addr, &raw).await;
        assert_eq!(status, 404);
        assert_eq!(body, not_found.as_bytes());

        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn revenue_recognition_router_obligation_validation_pins_contract_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let obligation_not_found =
            exact_error("OBLIGATION_NOT_FOUND", "Revenue obligation not found.");
        let prefix = "/api/v1/holdings/acme/finance/revenue-obligations/";
        let suffix = "/recognize";

        for segment in [
            "a".repeat(201),
            "ob%5Cx".to_owned(),
            "ob%2Fx".to_owned(),
            "ob%01x".to_owned(),
        ] {
            let route = format!("{prefix}{segment}{suffix}");
            let (status, _head, body) = http_raw(
                addr,
                &recognize_request(&route, Some(HOST), Some(ORIGIN), Some(KEY), VALID_BODY),
            )
            .await;
            assert_eq!(status, 404, "{route}");
            assert_eq!(body, obligation_not_found.as_bytes(), "{route}");
        }

        // The obligation check precedes the target and origin checks.
        let route = format!("{prefix}{}/recognize", "a".repeat(201));
        let other_route = format!(
            "/api/v1/holdings/other/finance/revenue-obligations/{}/recognize",
            "a".repeat(201)
        );
        let (status, _head, body) = http_raw(
            addr,
            &recognize_request(
                &other_route,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_BODY,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, obligation_not_found.as_bytes());

        let (status, _head, body) = http_raw(
            addr,
            &recognize_request(
                &route,
                Some(HOST),
                Some("https://evil.example"),
                Some(KEY),
                VALID_BODY,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, obligation_not_found.as_bytes());

        // 100 astral characters are exactly 200 UTF-16 units and pass through.
        let obligation = "\u{1f600}".repeat(100);
        let segment = "%F0%9F%98%80".repeat(100);
        let route = format!("{prefix}{segment}{suffix}");
        let (status, _head, body) = http_raw(
            addr,
            &recognize_request(&route, Some(HOST), Some(ORIGIN), Some(KEY), VALID_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            format!(
                r#"{{"data":{{"id":"{obligation}","journalId":"journal-1","recognized":"12.30"}}}}"#
            )
            .as_bytes()
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [format!(
                "{HOST}|acme|{obligation}|{KEY}|12.30|period-1|2026-01-05"
            )]
        );
    }

    #[tokio::test]
    async fn revenue_recognition_router_backend_errors_pin_status_and_exact_body() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        for (kind, code, message, status) in [
            (
                FailureKind::InvalidInput,
                "BACKEND_INVALID",
                "Backend invalid.",
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                FailureKind::Unauthenticated,
                "BACKEND_UNAUTHENTICATED",
                "Sign in required.",
                StatusCode::UNAUTHORIZED,
            ),
            (
                FailureKind::Forbidden,
                "BACKEND_FORBIDDEN",
                "Not allowed.",
                StatusCode::FORBIDDEN,
            ),
            (
                FailureKind::NotFound,
                "BACKEND_NOT_FOUND",
                "Missing obligation.",
                StatusCode::NOT_FOUND,
            ),
            (
                FailureKind::Conflict,
                "BACKEND_CONFLICT",
                "Changed conflict.",
                StatusCode::CONFLICT,
            ),
            (
                FailureKind::Unavailable,
                "BACKEND_UNAVAILABLE",
                "Backend unavailable.",
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            fake.set_error(Some((kind, code, message)));
            let (got, _head, body) = http_raw(
                addr,
                &recognize_request(ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_BODY),
            )
            .await;
            assert_eq!(got, status.as_u16(), "{code}");
            assert_eq!(body, exact_error(code, message).as_bytes(), "{code}");
        }
        assert_eq!(fake.seen.lock().unwrap().len(), 6);
    }

    #[tokio::test]
    async fn revenue_recognition_router_method_and_unknown_route_use_axum_defaults() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake).await;

        for raw in [
            format!("GET {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
            format!("DELETE {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
        ] {
            let (status, _head, body) = http_raw(addr, raw.as_bytes()).await;
            assert_eq!(status, 405, "{raw}");
            assert!(body.is_empty(), "{raw}");
        }

        let raw = format!(
            "POST /api/v1/holdings/acme/finance/revenue-obligations/ob-1/unknown HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _head, body) = http_raw(addr, raw.as_bytes()).await;
        assert_eq!(status, 404);
        assert!(body.is_empty());
    }

    #[tokio::test]
    async fn revenue_recognition_router_routes_by_context_company_and_rejects_closed() {
        let alpha = Arc::new(Fake::default());
        let beta = Arc::new(Fake::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = revenue_recognition_router(vec![
            RevenueRecognitionHttpTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                company_id: "acme-co".into(),
                origin: ORIGIN.into(),
                backend: alpha.clone(),
            },
            RevenueRecognitionHttpTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                company_id: "beacon-co".into(),
                origin: ORIGIN.into(),
                backend: beta.clone(),
            },
        ])
        .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let company_request = |company: Option<&str>| {
            let company_header =
                company.map_or_else(String::new, |v| format!("X-Erpx-Context-Company: {v}\r\n"));
            let mut raw = format!(
                "POST {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{company_header}Idempotency-Key: {KEY}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                VALID_BODY.len()
            )
            .into_bytes();
            raw.extend_from_slice(VALID_BODY);
            raw
        };
        let (status, _head, _body) =
            http_raw(addr, &company_request(Some("beacon-co"))).await;
        assert_eq!(status, 200);
        assert_eq!(beta.seen.lock().unwrap().len(), 1);
        assert!(alpha.seen.lock().unwrap().is_empty());
        let (status, _head, _body) =
            http_raw(addr, &company_request(Some("acme-co"))).await;
        assert_eq!(status, 200);
        assert_eq!(alpha.seen.lock().unwrap().len(), 1);
        let (status, _head, body) =
            http_raw(addr, &company_request(Some("other-co"))).await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            exact_error(
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting."
            )
            .as_bytes()
        );
        let (status, _head, body) = http_raw(addr, &company_request(None)).await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            exact_error(
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace."
            )
            .as_bytes()
        );
        assert_eq!(alpha.seen.lock().unwrap().len(), 1);
        assert_eq!(beta.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn revenue_recognition_router_config_rejects_bad_targets() {
        fn target(host: &str, slug: &str, origin: &str) -> RevenueRecognitionHttpTarget {
            RevenueRecognitionHttpTarget {
                host: host.into(),
                holding_slug: slug.into(),
                company_id: "acme-co".into(),
                origin: origin.into(),
                backend: Arc::new(Fake::default()),
            }
        }

        fn target_company(
            host: &str,
            slug: &str,
            company_id: &str,
            origin: &str,
        ) -> RevenueRecognitionHttpTarget {
            RevenueRecognitionHttpTarget {
                host: host.into(),
                holding_slug: slug.into(),
                company_id: company_id.into(),
                origin: origin.into(),
                backend: Arc::new(Fake::default()),
            }
        }

        assert!(revenue_recognition_router(vec![]).is_ok());
        assert!(
            revenue_recognition_router(vec![target(HOST, "acme", "https://acme.example.com")])
                .is_ok()
        );
        assert!(
            revenue_recognition_router(vec![
                target(HOST, "acme", ORIGIN),
                target(
                    "other.erpx.localhost:3443",
                    "other",
                    "https://other.erpx.localhost:3443"
                ),
            ])
            .is_ok()
        );
        assert!(
            revenue_recognition_router(vec![
                target(HOST, "acme", ORIGIN),
                target_company(HOST, "acme", "beacon-co", ORIGIN),
            ])
            .is_ok()
        );

        let invalid: Vec<Vec<RevenueRecognitionHttpTarget>> = vec![
            vec![target(HOST, "acme", ORIGIN), target(HOST, "acme", ORIGIN)],
            vec![target("", "acme", ORIGIN)],
            vec![target(HOST, "", ORIGIN)],
            vec![target_company(HOST, "acme", "", ORIGIN)],
            vec![target(HOST, "acme", "http://acme.erpx.localhost:3443")],
            vec![target(
                HOST,
                "acme",
                "https://acme.erpx.localhost:3443/path",
            )],
            vec![target(HOST, "acme", "https://acme.erpx.localhost:9999")],
            vec![target(HOST, "acme", "https://acme.example.com:3443")],
            vec![target(HOST, "acme", "https://user@acme.example.com")],
            vec![target(HOST, "acme", "https://")],
        ];
        for targets in invalid {
            let error = revenue_recognition_router(targets).err().unwrap();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "FINANCE_REVENUE_CONFIGURATION_INVALID");
            assert_eq!(
                error.message,
                "Use exact distinct registered Holding targets."
            );
        }
    }
}
