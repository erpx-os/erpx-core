//! Owner-local HTTP ingress for the native Finance company-tools list read.
//!
//! Canonical public successor of the TS catch-all `GET finance/company-tools`
//! arm. Transport facts only: registered Host/Holding target, exact origin
//! and an empty exact query (the TS arm takes no selector; the Company
//! scope comes from the WorkContext). The Account session, `finance.read`
//! permission, the `finance.accounting` purchase gate, Company scope and
//! the serializable owner unit (including `lock_company_tools_list_sources`
//! and `read_company_tools_list` in `company_tools_list`) remain
//! composition responsibilities supplied through the backend trait; the
//! router never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner read on the Holding unit and returns
//! its rows.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceCompanyToolsListHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceCompanyToolsListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and
/// the Company scope), locks the company-tools sources, and runs
/// `read_company_tools_list` on that unit. Rows are the route's bare
/// `data` array, ordered by tool.
pub trait FinanceCompanyToolsListHttpBackend: Send + Sync {
    fn company_tools_list<'a>(
        &'a self,
        request: FinanceCompanyToolsListHttpRequest<'a>,
    ) -> FinanceCompanyToolsListHttpFuture<'a, Vec<Value>>;
}

pub struct FinanceCompanyToolsListHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceCompanyToolsListHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceCompanyToolsOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceCompanyToolsListHttpState {
    targets: BTreeMap<(String, String), FinanceCompanyToolsListHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceCompanyToolsListHttpTarget,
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
        "FINANCE_COMPANY_TOOLS_QUERY_INVALID",
        "The company tools list uses the current Company without a query selector.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceCompanyToolsOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceCompanyToolsOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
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

impl FinanceCompanyToolsListHttpState {
    pub fn new(targets: Vec<FinanceCompanyToolsListHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceCompanyToolsOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceCompanyToolsListHttpTarget>,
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
                    "FINANCE_COMPANY_TOOLS_HTTP_CONFIGURATION_INVALID",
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
    pub async fn company_tools_list(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .company_tools_list_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn company_tools_list_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Vec<Value>, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .company_tools_list(FinanceCompanyToolsListHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await
    }
}

async fn company_tools_list_handler(
    State(state): State<Arc<FinanceCompanyToolsListHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .company_tools_list(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_company_tools_list_http_router(
    targets: Vec<FinanceCompanyToolsListHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_company_tools_list_http_router_with_origin_policy(
        targets,
        FinanceCompanyToolsOriginPolicy::Production,
    )
}

pub fn finance_company_tools_list_http_router_with_origin_policy(
    targets: Vec<FinanceCompanyToolsListHttpTarget>,
    policy: FinanceCompanyToolsOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceCompanyToolsListHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/company-tools",
            get(company_tools_list_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    #[test]
    fn parse_query_accepts_only_the_empty_query() {
        assert!(parse_query(None).is_ok());
        assert!(parse_query(Some("")).is_ok());
        for raw in ["tool=planning", "status=open", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_COMPANY_TOOLS_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceCompanyToolsListHttpBackend for Backend {
            fn company_tools_list<'a>(
                &'a self,
                _request: FinanceCompanyToolsListHttpRequest<'a>,
            ) -> FinanceCompanyToolsListHttpFuture<'a, Vec<Value>> {
                Box::pin(async { Ok(Vec::new()) })
            }
        }
        let target = || FinanceCompanyToolsListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceCompanyToolsListHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceCompanyToolsListHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_COMPANY_TOOLS_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceCompanyToolsListHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_COMPANY_TOOLS_HTTP_CONFIGURATION_INVALID"
        );
    }

    struct FakeBackend {
        rows: Vec<Value>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceCompanyToolsListHttpBackend for FakeBackend {
        fn company_tools_list<'a>(
            &'a self,
            _request: FinanceCompanyToolsListHttpRequest<'a>,
        ) -> FinanceCompanyToolsListHttpFuture<'a, Vec<Value>> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.rows.clone()) }),
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceCompanyToolsListHttpState {
        FinanceCompanyToolsListHttpState::new(vec![FinanceCompanyToolsListHttpTarget {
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

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let target = || FinanceCompanyToolsListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend {
                rows: Vec::new(),
                error: None,
            }),
        };
        assert!(finance_company_tools_list_http_router(vec![target()]).is_ok());
        let duplicate = match finance_company_tools_list_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_COMPANY_TOOLS_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            rows: vec![serde_json::json!({
                "tool": "planning",
                "enabled": 1,
                "version": 2
            })],
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .company_tools_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":[{"enabled":1,"tool":"planning","version":2}]}"#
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
                .company_tools_list(&headers(GOOD_HOST, None), "acme", Some(""))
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
                Some("tool=planning"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_COMPANY_TOOLS_QUERY_INVALID","message":"The company tools list uses the current Company without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .company_tools_list(&request_headers, slug, query)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        let mut duplicate = headers(GOOD_HOST, GOOD_ORIGIN);
        duplicate.append("host", HeaderValue::from_static("acme.jesadakorn.com"));
        let (status, _headers, body) =
            body_text(state.company_tools_list(&duplicate, "acme", None).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"FINANCE_COMPANY_TOOLS_QUERY_INVALID","message":"The company tools list uses the current Company without a query selector."}}"#
        );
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
                    "FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE",
                    "The company tools list is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE","message":"The company tools list is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                rows: Vec::new(),
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .company_tools_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
