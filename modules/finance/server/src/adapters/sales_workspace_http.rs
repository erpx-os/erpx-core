//! Owner-local HTTP ingress for the native Finance sales workspace read (`GET /finance/sales`).
//!
//! Transport facts only: registered Host/Holding target, exact origin and
//! bounded exact query parsing. The Account session, `finance.read`
//! permission, Company/branch/department authority and the serializable
//! owner unit (including `lock_sales_workspace_sources`) remain
//! composition responsibilities supplied through the backend trait; the
//! router never mints a session, actor, Company scope or permission. The
//! backend returns that authorized read context with the data as the
//! route's `context`; the router validates it fail-closed against the
//! registered target Company and never grants a permission itself.
use crate::adapters::sales_workspace::{SalesWorkspace, SalesWorkspaceQuery};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceSalesWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceSalesWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: SalesWorkspaceQuery,
}

pub struct FinanceSalesWorkspaceHttpResponse {
    pub data: SalesWorkspace,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read`, the
/// Company/branch/department scope and `commerce.read` for the
/// quotations/orders tabs), locks the workspace sources, and runs
/// `read_sales_workspace` on that unit, supplying the Commerce
/// sales-documents port when `commerce.read` is held. The returned data
/// is the route's `data` payload and the returned context is the route's
/// `context` envelope, built by composition from that same authorized
/// work context.
pub trait FinanceSalesWorkspaceHttpBackend: Send + Sync {
    fn sales_workspace<'a>(
        &'a self,
        request: FinanceSalesWorkspaceHttpRequest<'a>,
    ) -> FinanceSalesWorkspaceHttpFuture<'a, FinanceSalesWorkspaceHttpResponse>;
}

pub struct FinanceSalesWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceSalesWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceSalesOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceSalesWorkspaceHttpState {
    targets: BTreeMap<(String, String, String), FinanceSalesWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceSalesWorkspaceHttpTarget,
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
        "Use the sales workspace filters.",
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

fn parse_query(raw: Option<&str>) -> Result<SalesWorkspaceQuery, BusinessError> {
    let mut query = SalesWorkspaceQuery {
        tab: "invoices".to_owned(),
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_SALES_WORKSPACE_CONTEXT_INVALID",
        "The Finance sales workspace context is unavailable.",
    )
}

fn authorized_context(context: &Value, company_id: &str) -> Result<(), BusinessError> {
    let context = context.as_object().ok_or_else(context_invalid)?;
    let permissions = context
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(context_invalid)?;
    if permissions
        .iter()
        .any(|permission| permission.as_str().is_none_or(|value| value.is_empty()))
    {
        return Err(context_invalid());
    }
    if !permissions
        .iter()
        .any(|permission| permission.as_str() == Some("finance.read"))
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    for key in ["companyId", "role", "userId"] {
        if context
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|value| value.is_empty())
        {
            return Err(context_invalid());
        }
    }
    if context["companyId"] != company_id {
        return Err(context_invalid());
    }
    Ok(())
}

fn envelope(
    response: FinanceSalesWorkspaceHttpResponse,
    company_id: &str,
) -> Result<Value, BusinessError> {
    authorized_context(&response.context, company_id)?;
    Ok(serde_json::json!({"data": response.data, "context": response.context}))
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

impl FinanceSalesWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceSalesWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceSalesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceSalesWorkspaceHttpTarget>,
        policy: FinanceSalesOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company_id.is_empty()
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
                    "FINANCE_SALES_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let selected = requested.and_then(|company| {
            self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            ))
        });
        let target = match selected {
            Some(target) => target,
            None => {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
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
                target
            }
        };
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn sales_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .sales_workspace_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(body) => bounded(body),
            Err(error) => error_response(error),
        }
    }

    async fn sales_workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_query(query_raw)?;
        let response = target
            .target
            .backend
            .sales_workspace(FinanceSalesWorkspaceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                query,
            })
            .await?;
        envelope(response, &target.target.company_id)
    }
}

async fn sales_workspace_handler(
    State(state): State<Arc<FinanceSalesWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .sales_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_sales_workspace_http_router(
    targets: Vec<FinanceSalesWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_sales_workspace_http_router_with_origin_policy(
        targets,
        FinanceSalesOriginPolicy::Production,
    )
}

pub fn finance_sales_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceSalesWorkspaceHttpTarget>,
    policy: FinanceSalesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceSalesWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/sales",
            get(sales_workspace_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_query_defaults_to_invoices_tab() {
        let query = parse_query(None).unwrap();
        assert_eq!(query.tab, "invoices");
        assert_eq!(query.q, "");
        assert_eq!(query.status, "");
        assert!(query.start_date.is_none() && query.queue.is_none());
        let query = parse_query(Some("tab=&q=acme&queue=received")).unwrap();
        assert_eq!(query.tab, "invoices");
        assert_eq!(query.q, "acme");
        assert_eq!(query.queue.as_deref(), Some("received"));
    }

    #[test]
    fn parse_query_decodes_and_passes_tab_through() {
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

    #[test]
    fn parse_query_passes_commerce_tabs_through() {
        for tab in ["quotations", "orders", "receipts"] {
            let raw = format!("tab={tab}&status=open");
            let query = parse_query(Some(&raw)).unwrap();
            assert_eq!(query.tab, tab);
            assert_eq!(query.status, "open");
        }
    }

    struct RejectingBackend;

    impl FinanceSalesWorkspaceHttpBackend for RejectingBackend {
        fn sales_workspace<'a>(
            &'a self,
            _request: FinanceSalesWorkspaceHttpRequest<'a>,
        ) -> FinanceSalesWorkspaceHttpFuture<'a, FinanceSalesWorkspaceHttpResponse> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "FINANCE_SALES_WORKSPACE_UNAVAILABLE",
                    "The sales workspace is unavailable.",
                ))
            })
        }
    }

    fn target(origin: &str) -> FinanceSalesWorkspaceHttpTarget {
        FinanceSalesWorkspaceHttpTarget {
            host: "acme.example.com".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(RejectingBackend),
        }
    }

    #[test]
    fn state_rejects_mismatched_origin_and_duplicate_targets() {
        let error =
            match FinanceSalesWorkspaceHttpState::new(vec![target("https://other.example.com")]) {
                Ok(_) => panic!("mismatched origin must be rejected"),
                Err(error) => error,
            };
        assert_eq!(
            error.code,
            "FINANCE_SALES_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let error = match FinanceSalesWorkspaceHttpState::new(vec![
            target("https://acme.example.com"),
            target("https://acme.example.com"),
        ]) {
            Ok(_) => panic!("duplicate targets must be rejected"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_SALES_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let mut beacon = target("https://acme.example.com");
        beacon.company_id = "beacon-co".to_owned();
        assert!(
            FinanceSalesWorkspaceHttpState::new(vec![target("https://acme.example.com"), beacon])
                .is_ok()
        );
    }

    #[tokio::test]
    async fn handler_without_registered_host_is_not_found() {
        let state =
            FinanceSalesWorkspaceHttpState::new(vec![target("https://acme.example.com")]).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("unknown.example.com"));
        let response = state.sales_workspace(&headers, "acme", None).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.example.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.com"),
        );
        let response = state.sales_workspace(&headers, "acme", None).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    use crate::adapters::sales_workspace::SalesWorkspacePage;

    /// Echoes the parsed query and mirrors the sibling workspace shape:
    /// quotations/orders without `commerce.read` return `page: null` with
    /// `permissionRequired: "commerce.read"` (TS `salesWorkspace` parity).
    fn fake_authorized_context() -> Value {
        serde_json::json!({
            "companyId": "acme-co",
            "permissions": ["finance.read", "finance.write", "finance.approve"],
            "role": "accountant",
            "userId": "user-1",
        })
    }

    struct EchoBackend {
        context: Option<Value>,
    }

    impl FinanceSalesWorkspaceHttpBackend for EchoBackend {
        fn sales_workspace<'a>(
            &'a self,
            request: FinanceSalesWorkspaceHttpRequest<'a>,
        ) -> FinanceSalesWorkspaceHttpFuture<'a, FinanceSalesWorkspaceHttpResponse> {
            let context = self.context.clone().unwrap_or_else(fake_authorized_context);
            Box::pin(async move {
                let commerce_denied = matches!(request.query.tab.as_str(), "quotations" | "orders");
                Ok(FinanceSalesWorkspaceHttpResponse {
                    context,
                    data: SalesWorkspace {
                    query: request.query,
                    summary: vec![serde_json::json!({
                        "currency": "THB",
                        "awaiting_minor": 1500,
                        "overdue_minor": 500
                    })],
                    received: vec![serde_json::json!({
                        "currency": "THB",
                        "received_minor": 2000
                    })],
                    page: if commerce_denied {
                        None
                    } else {
                        Some(SalesWorkspacePage {
                            items: vec![serde_json::json!({"id": "inv-1"})],
                            next_cursor: None,
                            previous_cursor: None,
                            has_more: false,
                        })
                    },
                    permission_required: commerce_denied.then(|| "commerce.read".to_owned()),
                    },
                })
            })
        }
    }

    fn state_with(
        backend: Arc<dyn FinanceSalesWorkspaceHttpBackend>,
    ) -> FinanceSalesWorkspaceHttpState {
        FinanceSalesWorkspaceHttpState::new(vec![FinanceSalesWorkspaceHttpTarget {
            host: "acme.example.com".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: "https://acme.example.com".to_owned(),
            backend,
        }])
        .unwrap()
    }

    fn request_headers(host: Option<&str>, origin: Option<&str>) -> HeaderMap {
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
        use erpx_platform_runtime_server::public::http_support::to_bytes;
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn routes_by_context_company_and_rejects_closed() {
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers =
                request_headers(Some("acme.example.com"), Some("https://acme.example.com"));
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let state = FinanceSalesWorkspaceHttpState::new(vec![
            FinanceSalesWorkspaceHttpTarget {
                host: "acme.example.com".to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "acme-co".to_owned(),
                origin: "https://acme.example.com".to_owned(),
                backend: Arc::new(EchoBackend { context: None }),
            },
            FinanceSalesWorkspaceHttpTarget {
                host: "acme.example.com".to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "beacon-co".to_owned(),
                origin: "https://acme.example.com".to_owned(),
                backend: Arc::new(RejectingBackend),
            },
        ])
        .unwrap();
        let (status, _headers, _body) = body_text(
            state
                .sales_workspace(&company_headers(Some("acme-co")), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _headers, body) = body_text(
            state
                .sales_workspace(&company_headers(Some("beacon-co")), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            r#"{"error":{"code":"FINANCE_SALES_WORKSPACE_UNAVAILABLE","message":"The sales workspace is unavailable."}}"#
        );
        let (status, _headers, body) = body_text(
            state
                .sales_workspace(&company_headers(Some("other-co")), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            body,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed. Reload and review before submitting."}}"#
        );
        let (status, _headers, body) = body_text(
            state
                .sales_workspace(&company_headers(None), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            body,
            r#"{"error":{"code":"WORK_COMPANY_REQUIRED","message":"Select the Company before reading this Holding workspace."}}"#
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = state_with(Arc::new(EchoBackend { context: None }));
        let (status, headers, body) = body_text(
            state
                .sales_workspace(
                    &request_headers(Some("acme.example.com"), Some("https://acme.example.com")),
                    "acme",
                    None,
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"acme-co","permissions":["finance.read","finance.write","finance.approve"],"role":"accountant","userId":"user-1"},"data":{"page":{"hasMore":false,"items":[{"id":"inv-1"}],"nextCursor":null,"previousCursor":null},"permissionRequired":null,"query":{"q":"","status":"","tab":"invoices"},"received":[{"currency":"THB","received_minor":2000}],"summary":[{"awaiting_minor":1500,"currency":"THB","overdue_minor":500}]}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn commerce_denied_tab_pins_exact_body() {
        let state = state_with(Arc::new(EchoBackend { context: None }));
        let (status, _headers, body) = body_text(
            state
                .sales_workspace(
                    &request_headers(Some("acme.example.com"), None),
                    "acme",
                    Some("tab=quotations&q=acme&status=open&currency=THB"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"acme-co","permissions":["finance.read","finance.write","finance.approve"],"role":"accountant","userId":"user-1"},"data":{"page":null,"permissionRequired":"commerce.read","query":{"currency":"THB","q":"acme","status":"open","tab":"quotations"},"received":[{"currency":"THB","received_minor":2000}],"summary":[{"awaiting_minor":1500,"currency":"THB","overdue_minor":500}]}}"#
        );
    }

    #[tokio::test]
    async fn transport_and_backend_errors_pin_exact_status_and_body() {
        let state = state_with(Arc::new(RejectingBackend));
        let good = || request_headers(Some("acme.example.com"), Some("https://acme.example.com"));
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let query_invalid = r#"{"error":{"code":"FINANCE_SALES_QUERY_INVALID","message":"Use the sales workspace filters."}}"#;
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            // Unregistered Host.
            (
                request_headers(Some("other.example.com"), Some("https://acme.example.com")),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            // Missing Host header.
            (
                request_headers(None, Some("https://acme.example.com")),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            // Unknown Holding slug for a registered Host.
            (good(), "other", None, StatusCode::NOT_FOUND, not_found),
            // Mismatched Origin.
            (
                request_headers(Some("acme.example.com"), Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            // Unknown query key.
            (
                good(),
                "acme",
                Some("bogus=1"),
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid,
            ),
            // Duplicate query key.
            (
                good(),
                "acme",
                Some("q=a&q=b"),
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid,
            ),
            // Backend failure passes through with its kind status mapping.
            (
                good(),
                "acme",
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_SALES_WORKSPACE_UNAVAILABLE","message":"The sales workspace is unavailable."}}"#,
            ),
        ];
        for (headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.sales_workspace(&headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        // Duplicate Host header is rejected like a bad query.
        let mut duplicate = good();
        duplicate.append("host", HeaderValue::from_static("acme.example.com"));
        let (status, _headers, body) =
            body_text(state.sales_workspace(&duplicate, "acme", None).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, query_invalid);
    }

    #[tokio::test]
    async fn authorized_context_scope_passes_through_and_denial_fails_closed() {
        let headers = || {
            request_headers(Some("acme.example.com"), Some("https://acme.example.com"))
        };
        let scoped = serde_json::json!({
            "companyId": "acme-co",
            "permissions": ["finance.read"],
            "role": "treasurer",
            "userId": "user-9",
        });
        let state = state_with(Arc::new(EchoBackend {
            context: Some(scoped.clone()),
        }));
        let (status, _headers, body) = body_text(state.sales_workspace(&headers(), "acme", None).await).await;
        assert_eq!(status, StatusCode::OK);
        let envelope: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(envelope["context"], scoped);
        assert_eq!(envelope["data"]["page"]["items"][0]["id"], "inv-1");

        let denied = r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#;
        let state = state_with(Arc::new(EchoBackend {
            context: Some(serde_json::json!({
                "companyId": "acme-co",
                "permissions": ["finance.write"],
                "role": "treasurer",
                "userId": "user-9",
            })),
        }));
        let (status, _headers, body) = body_text(state.sales_workspace(&headers(), "acme", None).await).await;
        assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));
        assert!(!body.contains("\"data\""));
        assert!(!body.contains("\"context\""));

        let state = state_with(Arc::new(EchoBackend {
            context: Some(serde_json::json!({
                "companyId": "acme-co",
                "permissions": [],
                "role": "treasurer",
                "userId": "user-9",
            })),
        }));
        let (status, _headers, body) = body_text(state.sales_workspace(&headers(), "acme", None).await).await;
        assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));
        assert!(!body.contains("\"data\""));
        assert!(!body.contains("\"context\""));

        let invalid = r#"{"error":{"code":"FINANCE_SALES_WORKSPACE_CONTEXT_INVALID","message":"The Finance sales workspace context is unavailable."}}"#;
        for context in [
            serde_json::json!({"companyId": "other-co", "permissions": ["finance.read"], "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"permissions": ["finance.read"], "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "permissions": ["finance.read"], "role": "", "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "permissions": ["finance.read"], "role": "treasurer"}),
            serde_json::json!({"companyId": "acme-co", "permissions": "finance.read", "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "permissions": [7], "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "role": "treasurer", "userId": "user-9"}),
            Value::Null,
            serde_json::json!("finance.read"),
            serde_json::json!(["finance.read"]),
            serde_json::json!({"companyId": "acme-co", "permissions": ["finance.read", ""], "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "permissions": ["finance.read", 7], "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"companyId": 7, "permissions": ["finance.read"], "role": "treasurer", "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "permissions": ["finance.read"], "role": 7, "userId": "user-9"}),
            serde_json::json!({"companyId": "acme-co", "permissions": ["finance.read"], "role": "treasurer", "userId": ""}),
        ] {
            let state = state_with(Arc::new(EchoBackend {
                context: Some(context),
            }));
            let (status, _headers, body) =
                body_text(state.sales_workspace(&headers(), "acme", None).await).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::SERVICE_UNAVAILABLE, invalid)
            );
            assert!(!body.contains("\"data\""));
            assert!(!body.contains("\"context\""));
        }
    }

    #[test]
    fn router_constructs_for_registered_target_and_rejects_bad_config() {
        assert!(
            finance_sales_workspace_http_router(vec![target("https://acme.example.com")]).is_ok()
        );
        let error =
            match finance_sales_workspace_http_router(vec![target("https://other.example.com")]) {
                Ok(_) => panic!("mismatched origin must be rejected"),
                Err(error) => error,
            };
        assert_eq!(
            error.code,
            "FINANCE_SALES_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            error.message,
            "Use exact distinct registered Holding targets."
        );
    }
}
