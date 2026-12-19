//! Owner-local HTTP ingress for the native Finance aging read.
//!
//! Canonical public successor of the TS catch-all `GET finance/aging` arm
//! and its internal lane-2 transport (`finance/native-lane-2/aging`).
//! Transport facts only: registered Host/Holding target, exact origin and
//! the bounded `kind`/`asOf`/`chartId` query (the TS arm defaults a
//! missing `asOf` to today; this router passes `None` through and the
//! composition backend applies its clock default). The Account session,
//! `finance.read` permission and Company scope remain composition
//! responsibilities supplied through the backend trait; the router never
//! mints a session, actor, Company scope or permission. The composition
//! backend runs the lane-2 historical aging read (`load_aging` over
//! `PgInvoiceReadQuery`) on the Holding unit and returns its rows.
use crate::adapters::native_lane_2::domain::valid_calendar_date;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceAgingHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceAgingHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Validated `receivable` or `payable` aging kind.
    pub kind: &'a str,
    /// Validated `YYYY-MM-DD` cutoff, or `None` for the backend default.
    pub as_of: Option<&'a str>,
    /// Bounded ledger selector, when present.
    pub chart_id: Option<&'a str>,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and
/// the Company scope), defaults a missing `as_of` from its clock, and runs
/// the lane-2 historical aging read on that unit. Rows are the route's
/// bare `data` array.
pub trait FinanceAgingHttpBackend: Send + Sync {
    fn aging<'a>(
        &'a self,
        request: FinanceAgingHttpRequest<'a>,
    ) -> FinanceAgingHttpFuture<'a, Vec<Value>>;
}

pub struct FinanceAgingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceAgingHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceAgingOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceAgingHttpState {
    targets: BTreeMap<(String, String), FinanceAgingHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAgingHttpTarget,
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

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_AGING_QUERY_INVALID",
        "Use a valid aging kind, cutoff date and ledger.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceAgingOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAgingOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

/// Validated aging selectors owned by the router for one request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedAgingQuery {
    pub kind: String,
    pub as_of: Option<String>,
    pub chart_id: Option<String>,
}

fn decode_component(value: &str) -> Result<String, BusinessError> {
    fn hex(byte: u8) -> Result<u8, BusinessError> {
        match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            b'A'..=b'F' => Ok(byte - b'A' + 10),
            _ => Err(query_invalid()),
        }
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(query_invalid());
                }
                decoded.push(hex(bytes[index + 1])? * 16 + hex(bytes[index + 2])?);
                index += 3;
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| query_invalid())
}

/// Parse the exact aging query: one `kind`, at most one `asOf` and one
/// `chartId`, nothing else. Mirrors the TS arm's kind/date validation
/// (a missing `asOf` stays `None` for the backend clock default).
fn parse_query(raw: Option<&str>) -> Result<ParsedAgingQuery, BusinessError> {
    let raw = raw
        .filter(|value| !value.is_empty())
        .ok_or_else(query_invalid)?;
    let mut kind: Option<String> = None;
    let mut as_of: Option<String> = None;
    let mut chart_id: Option<String> = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        let slot = match key {
            "kind" => &mut kind,
            "asOf" => &mut as_of,
            "chartId" => &mut chart_id,
            _ => return Err(query_invalid()),
        };
        if slot.is_some() {
            return Err(query_invalid());
        }
        *slot = Some(decode_component(value)?);
    }
    let kind = kind.ok_or_else(query_invalid)?;
    if !matches!(kind.as_str(), "payable" | "receivable") {
        return Err(query_invalid());
    }
    if let Some(value) = &as_of
        && !valid_calendar_date(value) {
            return Err(query_invalid());
        }
    if let Some(value) = &chart_id
        && (value.is_empty() || value.chars().count() > 200) {
            return Err(query_invalid());
        }
    Ok(ParsedAgingQuery {
        kind,
        as_of,
        chart_id,
    })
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
    (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: impl serde::Serialize) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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

impl FinanceAgingHttpState {
    pub fn new(targets: Vec<FinanceAgingHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAgingOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAgingHttpTarget>,
        policy: FinanceAgingOriginPolicy,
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
                    "FINANCE_AGING_HTTP_CONFIGURATION_INVALID",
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
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn aging(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.aging_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn aging_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Vec<Value>, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_query(query_raw)?;
        target
            .target
            .backend
            .aging(FinanceAgingHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                kind: &query.kind,
                as_of: query.as_of.as_deref(),
                chart_id: query.chart_id.as_deref(),
            })
            .await
    }
}

async fn aging_handler(
    State(state): State<Arc<FinanceAgingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state.aging(&parts.headers, &slug, parts.uri.query()).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_aging_http_router(
    targets: Vec<FinanceAgingHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_aging_http_router_with_origin_policy(targets, FinanceAgingOriginPolicy::Production)
}

pub fn finance_aging_http_router_with_origin_policy(
    targets: Vec<FinanceAgingHttpTarget>,
    policy: FinanceAgingOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAgingHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/aging",
            get(aging_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    #[test]
    fn parse_query_accepts_valid_aging_selectors() {
        assert_eq!(
            parse_query(Some("kind=receivable")).unwrap(),
            ParsedAgingQuery {
                kind: "receivable".to_owned(),
                as_of: None,
                chart_id: None,
            }
        );
        assert_eq!(
            parse_query(Some("kind=payable&asOf=2024-02-29&chartId=chart-1")).unwrap(),
            ParsedAgingQuery {
                kind: "payable".to_owned(),
                as_of: Some("2024-02-29".to_owned()),
                chart_id: Some("chart-1".to_owned()),
            }
        );
        // Percent-encoded selector bytes decode before validation.
        assert_eq!(
            parse_query(Some("kind=receivable&chartId=chart%2D1"))
                .unwrap()
                .chart_id
                .as_deref(),
            Some("chart-1")
        );
    }

    #[test]
    fn parse_query_rejects_invalid_aging_selectors() {
        for raw in [
            None,
            Some(""),
            Some("asOf=2026-02-01"),
            Some("kind=all"),
            Some("kind="),
            Some("kind=receivable&kind=payable"),
            Some("kind=receivable&status=open"),
            Some("kind=receivable&asOf=2026-02-29"),
            Some("kind=receivable&asOf=2026-2-01"),
            Some("kind=receivable&asOf="),
            Some("kind=receivable&chartId="),
            Some("kind=receivable&bogus"),
            Some("kind=receivable&chartId=%zz"),
            Some("kind=receivable&"),
        ] {
            let error = parse_query(raw).unwrap_err();
            assert_eq!(error.code, "FINANCE_AGING_QUERY_INVALID", "{raw:?}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{raw:?}");
        }
        let overlong = format!("kind=receivable&chartId={}", "x".repeat(201));
        assert_eq!(
            parse_query(Some(&overlong)).unwrap_err().code,
            "FINANCE_AGING_QUERY_INVALID"
        );
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceAgingHttpBackend for Backend {
            fn aging<'a>(
                &'a self,
                _request: FinanceAgingHttpRequest<'a>,
            ) -> FinanceAgingHttpFuture<'a, Vec<Value>> {
                Box::pin(async { Ok(Vec::new()) })
            }
        }
        let target = || FinanceAgingHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceAgingHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceAgingHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(duplicate.code, "FINANCE_AGING_HTTP_CONFIGURATION_INVALID");
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceAgingHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "FINANCE_AGING_HTTP_CONFIGURATION_INVALID");
    }

    struct FakeBackend {
        rows: Vec<Value>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceAgingHttpBackend for FakeBackend {
        fn aging<'a>(
            &'a self,
            _request: FinanceAgingHttpRequest<'a>,
        ) -> FinanceAgingHttpFuture<'a, Vec<Value>> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.rows.clone()) }),
            }
        }
    }

    fn fake_target(backend: FakeBackend) -> FinanceAgingHttpTarget {
        FinanceAgingHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceAgingHttpState {
        FinanceAgingHttpState::new(vec![fake_target(backend)]).unwrap()
    }

    fn headers(host: Option<&str>, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert("host", HeaderValue::from_str(host).unwrap());
        }
        if let Some(origin) = origin {
            headers.insert("origin", HeaderValue::from_str(origin).unwrap());
        }
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    const GOOD_HOST: Option<&str> = Some("acme.jesadakorn.com");
    const GOOD_ORIGIN: Option<&str> = Some("https://acme.jesadakorn.com");

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let backend = || FakeBackend {
            rows: Vec::new(),
            error: None,
        };
        assert!(finance_aging_http_router(vec![fake_target(backend())]).is_ok());
        let duplicate =
            match finance_aging_http_router(vec![fake_target(backend()), fake_target(backend())]) {
                Ok(_) => panic!("duplicate target accepted"),
                Err(error) => error,
            };
        assert_eq!(duplicate.code, "FINANCE_AGING_HTTP_CONFIGURATION_INVALID");
    }

    #[tokio::test]
    async fn backend_receives_validated_selectors() {
        struct CapturingBackend {
            seen: Arc<std::sync::Mutex<Option<(String, Option<String>, Option<String>)>>>,
        }
        impl FinanceAgingHttpBackend for CapturingBackend {
            fn aging<'a>(
                &'a self,
                request: FinanceAgingHttpRequest<'a>,
            ) -> FinanceAgingHttpFuture<'a, Vec<Value>> {
                *self.seen.lock().unwrap() = Some((
                    request.kind.to_owned(),
                    request.as_of.map(str::to_owned),
                    request.chart_id.map(str::to_owned),
                ));
                Box::pin(async { Ok(Vec::new()) })
            }
        }
        let seen = Arc::new(std::sync::Mutex::new(None));
        let state = FinanceAgingHttpState::new(vec![FinanceAgingHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(CapturingBackend { seen: seen.clone() }),
        }])
        .unwrap();
        let (status, _headers, body) = body_text(
            state
                .aging(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("kind=payable&chartId=chart%2D1"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"data":[]}"#);
        assert_eq!(
            *seen.lock().unwrap(),
            Some(("payable".to_owned(), None, Some("chart-1".to_owned())))
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            rows: vec![serde_json::json!({
                "id": "inv-1",
                "due_date": "2026-01-15",
                "historical_outstanding_minor": 12500,
                "legacy_date_evidence": false
            })],
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .aging(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("kind=receivable&asOf=2026-02-01"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":[{"due_date":"2026-01-15","historical_outstanding_minor":12500,"id":"inv-1","legacy_date_evidence":false}]}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn success_without_origin_and_empty_rows_pin_exact_body() {
        let state = fake_state(FakeBackend {
            rows: Vec::new(),
            error: None,
        });
        let (status, _headers, body) = body_text(
            state
                .aging(&headers(GOOD_HOST, None), "acme", Some("kind=payable"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"data":[]}"#);
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend {
            rows: Vec::new(),
            error: None,
        });
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let query_invalid = r#"{"error":{"code":"FINANCE_AGING_QUERY_INVALID","message":"Use a valid aging kind, cutoff date and ledger."}}"#;
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(None, GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(Some("other.jesadakorn.com"), GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("status=open"),
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("kind=all"),
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.aging(&request_headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        let mut duplicate = headers(GOOD_HOST, GOOD_ORIGIN);
        duplicate.append("host", HeaderValue::from_static("acme.jesadakorn.com"));
        let (status, _headers, body) = body_text(state.aging(&duplicate, "acme", None).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, query_invalid);
    }

    #[tokio::test]
    async fn backend_errors_pass_through_with_kind_status_mapping() {
        let cases: Vec<((FailureKind, &'static str, &'static str), StatusCode, &str)> = vec![
            (
                (
                    FailureKind::InvalidInput,
                    "BACKEND_INVALID",
                    "Backend invalid.",
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"BACKEND_INVALID","message":"Backend invalid."}}"#,
            ),
            (
                (
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                StatusCode::UNAUTHORIZED,
                r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
            ),
            (
                (
                    FailureKind::Forbidden,
                    "FINANCE_READ_PERMISSION_REQUIRED",
                    "Finance read permission is required.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_READ_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
            (
                (FailureKind::NotFound, "NOT_FOUND", "Backend missing."),
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"NOT_FOUND","message":"Backend missing."}}"#,
            ),
            (
                (
                    FailureKind::Conflict,
                    "BACKEND_CONFLICT",
                    "Backend conflict.",
                ),
                StatusCode::CONFLICT,
                r#"{"error":{"code":"BACKEND_CONFLICT","message":"Backend conflict."}}"#,
            ),
            (
                (
                    FailureKind::Unavailable,
                    "FINANCE_AGING_UNAVAILABLE",
                    "The aging list is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_AGING_UNAVAILABLE","message":"The aging list is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                rows: Vec::new(),
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .aging(
                        &headers(GOOD_HOST, GOOD_ORIGIN),
                        "acme",
                        Some("kind=receivable"),
                    )
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
