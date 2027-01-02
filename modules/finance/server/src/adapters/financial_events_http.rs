//! Owner-local HTTP ingress for the native Finance financial-events read.
//!
//! Canonical public successor of the TS catch-all `GET finance/financial-events`
//! arm. Transport facts only: registered Host/Holding target, exact origin
//! and the bounded `chartId`/`startDate`/`endDate` query (the TS arm reads
//! the same selectors and validates them with `financialEventsSchema`;
//! a missing date stays `None` and binds as the plan's open-ended NULL).
//! The TS arm accepted any depth under `financial-events`; this router is
//! exact-path only, a deliberate tightening in line with the
//! payments/charts canonical routers. The Account session, `finance.read`
//! permission, the `finance.accounting` purchase gate, Company scope and
//! the serializable owner unit (including `lock_financial_events_sources`
//! and `read_financial_events` in `accounting_profiles_list`) remain
//! composition responsibilities supplied through the backend trait; the
//! router never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner read on the Holding unit and returns
//! its rows.
use crate::adapters::native_lane_2::domain::valid_calendar_date;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceFinancialEventsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceFinancialEventsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Validated ledger selector (`chartId`, required non-empty).
    pub chart_id: &'a str,
    /// Validated `YYYY-MM-DD` window start, when present.
    pub start_date: Option<&'a str>,
    /// Validated `YYYY-MM-DD` window end, when present.
    pub end_date: Option<&'a str>,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and
/// the Company scope), locks the financial-events sources, and runs
/// `read_financial_events` on that unit. Rows are the route's bare `data`
/// array, ordered by effective date.
pub trait FinanceFinancialEventsHttpBackend: Send + Sync {
    fn financial_events<'a>(
        &'a self,
        request: FinanceFinancialEventsHttpRequest<'a>,
    ) -> FinanceFinancialEventsHttpFuture<'a, Vec<Value>>;
}

pub struct FinanceFinancialEventsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceFinancialEventsHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceFinancialEventsOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceFinancialEventsHttpState {
    targets: BTreeMap<(String, String), FinanceFinancialEventsHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceFinancialEventsHttpTarget,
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
        "FINANCE_FINANCIAL_EVENTS_QUERY_INVALID",
        "Use a valid ledger and report date range.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceFinancialEventsOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceFinancialEventsOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

/// Validated financial-events selectors owned by the router for one request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedFinancialEventsQuery {
    pub chart_id: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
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

/// Parse the exact financial-events query: one `chartId`, at most one
/// `startDate` and one `endDate`, nothing else. Mirrors the TS
/// `financialEventsSchema` (required non-empty `chartId`, calendar dates
/// when present, start not after end); present-but-empty dates are
/// rejected, matching the schema's `.date()` failure on `""`.
fn parse_query(raw: Option<&str>) -> Result<ParsedFinancialEventsQuery, BusinessError> {
    let raw = raw
        .filter(|value| !value.is_empty())
        .ok_or_else(query_invalid)?;
    let mut chart_id: Option<String> = None;
    let mut start_date: Option<String> = None;
    let mut end_date: Option<String> = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        let slot = match key {
            "chartId" => &mut chart_id,
            "startDate" => &mut start_date,
            "endDate" => &mut end_date,
            _ => return Err(query_invalid()),
        };
        if slot.is_some() {
            return Err(query_invalid());
        }
        *slot = Some(decode_component(value)?);
    }
    let chart_id = chart_id
        .filter(|value| !value.is_empty())
        .ok_or_else(query_invalid)?;
    if let Some(value) = &start_date
        && !valid_calendar_date(value) {
            return Err(query_invalid());
        }
    if let Some(value) = &end_date
        && !valid_calendar_date(value) {
            return Err(query_invalid());
        }
    if let (Some(start), Some(end)) = (&start_date, &end_date)
        && start > end {
            return Err(query_invalid());
        }
    Ok(ParsedFinancialEventsQuery {
        chart_id,
        start_date,
        end_date,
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

impl FinanceFinancialEventsHttpState {
    pub fn new(targets: Vec<FinanceFinancialEventsHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceFinancialEventsOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceFinancialEventsHttpTarget>,
        policy: FinanceFinancialEventsOriginPolicy,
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
                    "FINANCE_FINANCIAL_EVENTS_HTTP_CONFIGURATION_INVALID",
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
    pub async fn financial_events(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .financial_events_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn financial_events_inner(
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
            .financial_events(FinanceFinancialEventsHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                chart_id: &query.chart_id,
                start_date: query.start_date.as_deref(),
                end_date: query.end_date.as_deref(),
            })
            .await
    }
}

async fn financial_events_handler(
    State(state): State<Arc<FinanceFinancialEventsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .financial_events(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_financial_events_http_router(
    targets: Vec<FinanceFinancialEventsHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_financial_events_http_router_with_origin_policy(
        targets,
        FinanceFinancialEventsOriginPolicy::Production,
    )
}

pub fn finance_financial_events_http_router_with_origin_policy(
    targets: Vec<FinanceFinancialEventsHttpTarget>,
    policy: FinanceFinancialEventsOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceFinancialEventsHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/financial-events",
            get(financial_events_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;
    use std::sync::Mutex;

    #[test]
    fn parse_query_accepts_valid_event_selectors() {
        assert_eq!(
            parse_query(Some("chartId=chart-1")).unwrap(),
            ParsedFinancialEventsQuery {
                chart_id: "chart-1".to_owned(),
                start_date: None,
                end_date: None,
            }
        );
        assert_eq!(
            parse_query(Some(
                "chartId=chart-1&startDate=2024-02-29&endDate=2026-01-31"
            ))
            .unwrap(),
            ParsedFinancialEventsQuery {
                chart_id: "chart-1".to_owned(),
                start_date: Some("2024-02-29".to_owned()),
                end_date: Some("2026-01-31".to_owned()),
            }
        );
        // Equal window bounds are accepted, and percent-encoded selector
        // bytes decode before validation.
        assert_eq!(
            parse_query(Some(
                "chartId=chart%2D1&startDate=2026-01-01&endDate=2026-01-01"
            ))
            .unwrap()
            .chart_id,
            "chart-1"
        );
    }

    #[test]
    fn parse_query_rejects_invalid_event_selectors() {
        for raw in [
            None,
            Some(""),
            Some("startDate=2026-01-01"),
            Some("chartId="),
            Some("chartId=chart-1&chartId=chart-2"),
            Some("chartId=chart-1&kind=receivable"),
            Some("chartId=chart-1&startDate=2026-02-29"),
            Some("chartId=chart-1&endDate=2026-13-01"),
            Some("chartId=chart-1&startDate=2026-02-01&endDate=2026-01-01"),
            Some("chartId=chart-1&startDate="),
            Some("chartId=chart-1&endDate="),
            Some("chartId=chart-1&bogus"),
            Some("chartId=chart-1&startDate=%zz"),
            Some("chartId=chart-1&"),
        ] {
            let error = parse_query(raw).unwrap_err();
            assert_eq!(
                error.code, "FINANCE_FINANCIAL_EVENTS_QUERY_INVALID",
                "{raw:?}"
            );
            assert_eq!(error.kind, FailureKind::InvalidInput, "{raw:?}");
        }
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceFinancialEventsHttpBackend for Backend {
            fn financial_events<'a>(
                &'a self,
                _request: FinanceFinancialEventsHttpRequest<'a>,
            ) -> FinanceFinancialEventsHttpFuture<'a, Vec<Value>> {
                Box::pin(async { Ok(Vec::new()) })
            }
        }
        let target = || FinanceFinancialEventsHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceFinancialEventsHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceFinancialEventsHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_FINANCIAL_EVENTS_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceFinancialEventsHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_FINANCIAL_EVENTS_HTTP_CONFIGURATION_INVALID"
        );
    }

    struct FakeBackend {
        rows: Vec<Value>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceFinancialEventsHttpBackend for FakeBackend {
        fn financial_events<'a>(
            &'a self,
            _request: FinanceFinancialEventsHttpRequest<'a>,
        ) -> FinanceFinancialEventsHttpFuture<'a, Vec<Value>> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.rows.clone()) }),
            }
        }
    }

    struct CapturingBackend {
        seen: Arc<Mutex<Option<(String, Option<String>, Option<String>)>>>,
    }

    impl FinanceFinancialEventsHttpBackend for CapturingBackend {
        fn financial_events<'a>(
            &'a self,
            request: FinanceFinancialEventsHttpRequest<'a>,
        ) -> FinanceFinancialEventsHttpFuture<'a, Vec<Value>> {
            *self.seen.lock().unwrap() = Some((
                request.chart_id.to_owned(),
                request.start_date.map(str::to_owned),
                request.end_date.map(str::to_owned),
            ));
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    fn fake_target(backend: FakeBackend) -> FinanceFinancialEventsHttpTarget {
        FinanceFinancialEventsHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceFinancialEventsHttpState {
        FinanceFinancialEventsHttpState::new(vec![fake_target(backend)]).unwrap()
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
    const GOOD_QUERY: Option<&str> =
        Some("chartId=chart-1&startDate=2026-01-01&endDate=2026-01-31");

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let target = || {
            fake_target(FakeBackend {
                rows: Vec::new(),
                error: None,
            })
        };
        assert!(finance_financial_events_http_router(vec![target()]).is_ok());
        let duplicate = match finance_financial_events_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_FINANCIAL_EVENTS_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn validated_selectors_reach_the_backend() {
        let seen = Arc::new(Mutex::new(None));
        let state = FinanceFinancialEventsHttpState::new(vec![FinanceFinancialEventsHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(CapturingBackend {
                seen: Arc::clone(&seen),
            }),
        }])
        .unwrap();
        let (status, _headers, body) = body_text(
            state
                .financial_events(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", GOOD_QUERY)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            *seen.lock().unwrap(),
            Some((
                "chart-1".to_owned(),
                Some("2026-01-01".to_owned()),
                Some("2026-01-31".to_owned()),
            ))
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            rows: vec![serde_json::json!({
                "id": "event-1",
                "chart_id": "chart-1",
                "effective_date": "2026-01-15"
            })],
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .financial_events(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", GOOD_QUERY)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":[{"chart_id":"chart-1","effective_date":"2026-01-15","id":"event-1"}]}"#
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
                .financial_events(&headers(GOOD_HOST, None), "acme", Some("chartId=chart-1"))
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
        let query_invalid_body = r#"{"error":{"code":"FINANCE_FINANCIAL_EVENTS_QUERY_INVALID","message":"Use a valid ledger and report date range."}}"#;
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                GOOD_QUERY,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(None, GOOD_ORIGIN),
                "acme",
                GOOD_QUERY,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(Some("other.jesadakorn.com"), GOOD_ORIGIN),
                "acme",
                GOOD_QUERY,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                GOOD_QUERY,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("startDate=2026-01-01"),
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid_body,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid_body,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.financial_events(&request_headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        let mut duplicate = headers(GOOD_HOST, GOOD_ORIGIN);
        duplicate.append("host", HeaderValue::from_static("acme.jesadakorn.com"));
        let (status, _headers, body) =
            body_text(state.financial_events(&duplicate, "acme", GOOD_QUERY).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, query_invalid_body);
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
                    "FINANCE_PERMISSION_REQUIRED",
                    "Finance read permission is required.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
            (
                (
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "An accounting product or included foundation is required.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"PACKAGE_REQUIRED","message":"An accounting product or included foundation is required."}}"#,
            ),
            (
                (
                    FailureKind::NotFound,
                    "CHART_NOT_FOUND",
                    "Ledger not found in this Company.",
                ),
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"CHART_NOT_FOUND","message":"Ledger not found in this Company."}}"#,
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
                    "FINANCE_FINANCIAL_EVENTS_UNAVAILABLE",
                    "The financial events are unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_FINANCIAL_EVENTS_UNAVAILABLE","message":"The financial events are unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                rows: Vec::new(),
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .financial_events(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", GOOD_QUERY)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
