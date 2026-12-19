//! Owner-local HTTP ingress for the native Finance sales-receipts list read.
//!
//! Transport facts only: registered Host/Holding target, exact origin and
//! bounded exact query parsing. The Account session, `finance.read`
//! permission, Company/branch/department authority and the serializable
//! owner unit (including `lock_sales_receipts_list_sources`) remain
//! composition responsibilities supplied through the backend trait; the
//! router never mints a session, actor, Company scope or permission.
use crate::adapters::sales_receipts_list::{
    SalesReceiptsList, SalesReceiptsListQuery,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceSalesReceiptsListHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceSalesReceiptsListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: SalesReceiptsListQuery,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and the
/// Company scope), locks the list sources, and runs `read_sales_receipts_list`
/// on that unit.
pub trait FinanceSalesReceiptsListHttpBackend: Send + Sync {
    fn receipts_list<'a>(
        &'a self,
        request: FinanceSalesReceiptsListHttpRequest<'a>,
    ) -> FinanceSalesReceiptsListHttpFuture<'a, SalesReceiptsList>;
}

pub struct FinanceSalesReceiptsListHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceSalesReceiptsListHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceSalesOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceSalesReceiptsListHttpState {
    targets: BTreeMap<(String, String), FinanceSalesReceiptsListHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceSalesReceiptsListHttpTarget,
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
        "FINANCE_SALES_QUERY_INVALID",
        "Use the sales receipts list filters.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceSalesOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceSalesOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_query(raw: Option<&str>) -> Result<SalesReceiptsListQuery, BusinessError> {
    let mut query = SalesReceiptsListQuery {
        tab: "receipts".to_owned(),
        q: String::new(),
        status: String::new(),
        start_date: None,
        end_date: None,
        cursor: None,
        currency: None,
        queue: None,
    };
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(query);
    };
    let mut seen = BTreeSet::new();
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        let key = percent_decode(key).ok_or_else(query_invalid)?;
        let value = percent_decode(value).ok_or_else(query_invalid)?;
        if value.chars().count() > 2000
            || value.chars().any(char::is_control)
            || key.chars().any(char::is_control)
            || !seen.insert(key.clone())
        {
            return Err(query_invalid());
        }
        match key.as_str() {
            "tab" if !value.is_empty() => query.tab = value,
            "q" => query.q = value,
            "status" => query.status = value,
            "startDate" if !value.is_empty() => query.start_date = Some(value),
            "endDate" if !value.is_empty() => query.end_date = Some(value),
            "cursor" if !value.is_empty() => query.cursor = Some(value),
            "currency" if !value.is_empty() => query.currency = Some(value),
            "queue" if !value.is_empty() => query.queue = Some(value),
            "tab" | "startDate" | "endDate" | "cursor" | "currency" | "queue" => {}
            _ => return Err(query_invalid()),
        }
    }
    Ok(query)
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => decoded.push(b' '),
            b'%' => {
                let hex = bytes.get(index + 1..index + 3)?;
                let digit = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                decoded.push((digit(hex[0])? << 4) | digit(hex[1])?);
                index += 2;
            }
            byte => decoded.push(byte),
        }
        index += 1;
    }
    String::from_utf8(decoded).ok()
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

impl FinanceSalesReceiptsListHttpState {
    pub fn new(targets: Vec<FinanceSalesReceiptsListHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceSalesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceSalesReceiptsListHttpTarget>,
        policy: FinanceSalesOriginPolicy,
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
                    "FINANCE_SALES_RECEIPTS_HTTP_CONFIGURATION_INVALID",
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
    pub async fn receipts_list(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .receipts_list_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn receipts_list_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<SalesReceiptsList, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_query(query_raw)?;
        target
            .target
            .backend
            .receipts_list(FinanceSalesReceiptsListHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                query,
            })
            .await
    }
}

async fn receipts_list_handler(
    State(state): State<Arc<FinanceSalesReceiptsListHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .receipts_list(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_sales_receipts_list_http_router(
    targets: Vec<FinanceSalesReceiptsListHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_sales_receipts_list_http_router_with_origin_policy(
        targets,
        FinanceSalesOriginPolicy::Production,
    )
}

pub fn finance_sales_receipts_list_http_router_with_origin_policy(
    targets: Vec<FinanceSalesReceiptsListHttpTarget>,
    policy: FinanceSalesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceSalesReceiptsListHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales/receipts",
            get(receipts_list_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::sales_receipts_list::SalesReceiptsListPage;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    #[test]
    fn parse_query_defaults_to_receipts_tab() {
        let query = parse_query(None).unwrap();
        assert_eq!(query.tab, "receipts");
        assert_eq!(query.q, "");
        assert_eq!(query.status, "");
        assert!(query.start_date.is_none() && query.queue.is_none());
        let query = parse_query(Some("tab=&q=acme&queue=received")).unwrap();
        assert_eq!(query.tab, "receipts");
        assert_eq!(query.q, "acme");
        assert_eq!(query.queue.as_deref(), Some("received"));
    }

    #[test]
    fn parse_query_decodes_and_passes_tab_to_adapter() {
        let query =
            parse_query(Some("tab=invoices&startDate=2026-01-01&note=a+b%20c")).unwrap_err();
        assert_eq!(query.code, "FINANCE_SALES_QUERY_INVALID");
        let query = parse_query(Some("tab=invoices&startDate=2026-01-01")).unwrap();
        assert_eq!(query.tab, "invoices");
        assert_eq!(query.start_date.as_deref(), Some("2026-01-01"));
        let query = parse_query(Some("q=a+b%20c")).unwrap();
        assert_eq!(query.q, "a b c");
    }

    #[test]
    fn parse_query_rejects_duplicates_unknowns_and_controls() {
        for raw in ["q=a&q=b", "bogus=1", "q=%ZZ", "q=a%01b", "q=a&novalue"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_SALES_QUERY_INVALID", "{raw}");
        }
    }

    use serde_json::Value;

    struct FakeBackend {
        summary: Vec<Value>,
        received: Vec<Value>,
        items: Vec<Value>,
        next_cursor: Option<String>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FakeBackend {
        fn success() -> Self {
            Self {
                summary: vec![serde_json::json!({
                    "awaiting_minor": 2000,
                    "currency": "THB",
                    "overdue_minor": 500
                })],
                received: vec![serde_json::json!({
                    "currency": "THB",
                    "received_minor": 1500
                })],
                items: vec![serde_json::json!({
                    "currency": "THB",
                    "id": "pay-1",
                    "number": "RCP-1",
                    "status": "issued"
                })],
                next_cursor: None,
                error: None,
            }
        }

        fn failing(error: (FailureKind, &'static str, &'static str)) -> Self {
            Self {
                summary: Vec::new(),
                received: Vec::new(),
                items: Vec::new(),
                next_cursor: None,
                error: Some(error),
            }
        }
    }

    impl FinanceSalesReceiptsListHttpBackend for FakeBackend {
        fn receipts_list<'a>(
            &'a self,
            request: FinanceSalesReceiptsListHttpRequest<'a>,
        ) -> FinanceSalesReceiptsListHttpFuture<'a, SalesReceiptsList> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let list = SalesReceiptsList {
                        query: request.query,
                        summary: self.summary.clone(),
                        received: self.received.clone(),
                        page: SalesReceiptsListPage {
                            items: self.items.clone(),
                            next_cursor: self.next_cursor.clone(),
                            previous_cursor: None,
                            has_more: self.next_cursor.is_some(),
                        },
                        permission_required: None,
                    };
                    Box::pin(async move { Ok(list) })
                }
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceSalesReceiptsListHttpState {
        FinanceSalesReceiptsListHttpState::new(vec![FinanceSalesReceiptsListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }])
        .unwrap()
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
    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const QUERY_INVALID_BODY: &str = r#"{"error":{"code":"FINANCE_SALES_QUERY_INVALID","message":"Use the sales receipts list filters."}}"#;

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend::success());
        let (status, headers, body) = body_text(
            state
                .receipts_list(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("q=a+b%20c&queue=received"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"page":{"hasMore":false,"items":[{"currency":"THB","id":"pay-1","number":"RCP-1","status":"issued"}],"nextCursor":null,"previousCursor":null},"permissionRequired":null,"query":{"q":"a b c","queue":"received","status":"","tab":"receipts"},"received":[{"currency":"THB","received_minor":1500}],"summary":[{"awaiting_minor":2000,"currency":"THB","overdue_minor":500}]}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn success_without_origin_defaults_query_and_pins_exact_body() {
        let mut backend = FakeBackend::success();
        backend.summary = Vec::new();
        backend.received = Vec::new();
        backend.items = Vec::new();
        let state = fake_state(backend);
        let (status, _headers, body) = body_text(
            state
                .receipts_list(&headers(GOOD_HOST, None), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"page":{"hasMore":false,"items":[],"nextCursor":null,"previousCursor":null},"permissionRequired":null,"query":{"q":"","status":"","tab":"receipts"},"received":[],"summary":[]}}"#
        );
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend::success());
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            // Unknown Holding slug.
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                None,
                StatusCode::NOT_FOUND,
                NOT_FOUND_BODY,
            ),
            // Missing Host header.
            (
                headers(None, GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                NOT_FOUND_BODY,
            ),
            // Unregistered Host.
            (
                headers(Some("other.jesadakorn.com"), GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                NOT_FOUND_BODY,
            ),
            // Mismatched Origin.
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            // Unknown query key.
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("bogus=1"),
                StatusCode::UNPROCESSABLE_ENTITY,
                QUERY_INVALID_BODY,
            ),
            // Duplicate query key.
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("q=a&q=b"),
                StatusCode::UNPROCESSABLE_ENTITY,
                QUERY_INVALID_BODY,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.receipts_list(&request_headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        // Duplicate Host header is rejected like a bad query.
        let mut duplicate = headers(GOOD_HOST, GOOD_ORIGIN);
        duplicate.append("host", HeaderValue::from_static("acme.jesadakorn.com"));
        let (status, _headers, body) =
            body_text(state.receipts_list(&duplicate, "acme", None).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, QUERY_INVALID_BODY);
    }

    #[tokio::test]
    async fn backend_errors_pass_through_with_kind_status_mapping() {
        let cases: Vec<((FailureKind, &'static str, &'static str), StatusCode, &str)> = vec![
            (
                (
                    FailureKind::InvalidInput,
                    "FINANCE_SALES_TAB_UNSUPPORTED",
                    "The native sales receipts list serves the receipts tab.",
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_SALES_TAB_UNSUPPORTED","message":"The native sales receipts list serves the receipts tab."}}"#,
            ),
            (
                (
                    FailureKind::InvalidInput,
                    "FINANCE_SALES_QUERY_INVALID",
                    "Use ISO dates in the sales receipts list.",
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_SALES_QUERY_INVALID","message":"Use ISO dates in the sales receipts list."}}"#,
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
                (FailureKind::NotFound, "NOT_FOUND", "Not found."),
                StatusCode::NOT_FOUND,
                NOT_FOUND_BODY,
            ),
            (
                (
                    FailureKind::Conflict,
                    "WORK_CONTEXT_CHANGED",
                    "Your work role changed. Reload and review before submitting.",
                ),
                StatusCode::CONFLICT,
                r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed. Reload and review before submitting."}}"#,
            ),
            (
                (
                    FailureKind::Unavailable,
                    "FINANCE_SALES_RECEIPTS_LIST_UNAVAILABLE",
                    "The sales receipts list is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_SALES_RECEIPTS_LIST_UNAVAILABLE","message":"The sales receipts list is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend::failing(error));
            let (status, _headers, body) = body_text(
                state
                    .receipts_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[test]
    fn duplicate_or_misorigined_targets_rejected_at_construction() {
        let target = || FinanceSalesReceiptsListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend::success()),
        };
        let error = FinanceSalesReceiptsListHttpState::new(vec![target(), target()])
            .err()
            .unwrap();
        assert_eq!(
            error.code,
            "FINANCE_SALES_RECEIPTS_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.jesadakorn.com".to_owned();
        let error = FinanceSalesReceiptsListHttpState::new(vec![misorigined])
            .err()
            .unwrap();
        assert_eq!(
            error.code,
            "FINANCE_SALES_RECEIPTS_HTTP_CONFIGURATION_INVALID"
        );
    }
}
