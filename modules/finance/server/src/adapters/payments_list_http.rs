//! Owner-local HTTP ingress for the native Finance payments list read.
//!
//! Transport facts only: registered Host/Holding target, exact origin and
//! an empty exact query (the TS payments route takes no selector and uses
//! the default limit; the Company scope comes from the WorkContext). The
//! Account session, `finance.read` permission, `finance.banking` purchase
//! gate, Company scope and the serializable owner unit (including
//! `lock_downstream_read_sources` and `read_payments_list` in
//! `downstream_reads`) remain composition responsibilities supplied
//! through the backend trait; the router never mints a session, actor,
//! Company scope or permission. The composition backend returns the
//! route's `data` rows together with the authorized read context built
//! from that same work context as `context`; the router validates that
//! context fail-closed and never grants a permission itself.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinancePaymentsListHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinancePaymentsListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinancePaymentsListHttpResponse {
    pub data: Vec<Value>,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read`, the
/// `finance.banking` purchase gate and the Company scope), locks the
/// downstream read sources, and runs `read_payments_list` on that unit.
/// Rows are the route's `data` array, newest first; context is the route's
/// `context` envelope, built by composition from that same work context.
pub trait FinancePaymentsListHttpBackend: Send + Sync {
    fn payments_list<'a>(
        &'a self,
        request: FinancePaymentsListHttpRequest<'a>,
    ) -> FinancePaymentsListHttpFuture<'a, FinancePaymentsListHttpResponse>;
}

pub struct FinancePaymentsListHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinancePaymentsListHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinancePaymentsOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinancePaymentsListHttpState {
    targets: BTreeMap<(String, String), FinancePaymentsListHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinancePaymentsListHttpTarget,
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
        "FINANCE_PAYMENTS_QUERY_INVALID",
        "The payments list uses the current Company without a query selector.",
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

fn valid_origin(origin: &str, host: &str, policy: FinancePaymentsOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinancePaymentsOriginPolicy::NonProduction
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PAYMENTS_LIST_CONTEXT_INVALID",
        "The payments list context is unavailable.",
    )
}

fn authorized_context(context: &Value) -> Result<(), BusinessError> {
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
    Ok(())
}

fn envelope(response: FinancePaymentsListHttpResponse) -> Result<Value, BusinessError> {
    authorized_context(&response.context)?;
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

impl FinancePaymentsListHttpState {
    pub fn new(targets: Vec<FinancePaymentsListHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinancePaymentsOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinancePaymentsListHttpTarget>,
        policy: FinancePaymentsOriginPolicy,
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
                    "FINANCE_PAYMENTS_HTTP_CONFIGURATION_INVALID",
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
    pub async fn payments_list(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .payments_list_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(response) => match envelope(response) {
                Ok(body) => bounded(body),
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn payments_list_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinancePaymentsListHttpResponse, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .payments_list(FinancePaymentsListHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await
    }
}

async fn payments_list_handler(
    State(state): State<Arc<FinancePaymentsListHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .payments_list(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_payments_list_http_router(
    targets: Vec<FinancePaymentsListHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_payments_list_http_router_with_origin_policy(
        targets,
        FinancePaymentsOriginPolicy::Production,
    )
}

pub fn finance_payments_list_http_router_with_origin_policy(
    targets: Vec<FinancePaymentsListHttpTarget>,
    policy: FinancePaymentsOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinancePaymentsListHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payments",
            get(payments_list_handler),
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
        for raw in ["chartId=chart-1", "status=open", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_PAYMENTS_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinancePaymentsListHttpBackend for Backend {
            fn payments_list<'a>(
                &'a self,
                _request: FinancePaymentsListHttpRequest<'a>,
            ) -> FinancePaymentsListHttpFuture<'a, FinancePaymentsListHttpResponse> {
                Box::pin(async {
                    Ok(FinancePaymentsListHttpResponse {
                        data: Vec::new(),
                        context: good_context(),
                    })
                })
            }
        }
        let target = || FinancePaymentsListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinancePaymentsListHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinancePaymentsListHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_PAYMENTS_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinancePaymentsListHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "FINANCE_PAYMENTS_HTTP_CONFIGURATION_INVALID");
    }

    fn good_context() -> Value {
        serde_json::json!({
            "companyId": "company",
            "permissions": ["finance.read", "finance.write", "finance.approve", "finance.pay"],
            "role": "custom_finance_review",
            "userId": "user-1"
        })
    }

    struct FakeBackend {
        rows: Vec<Value>,
        context: Value,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinancePaymentsListHttpBackend for FakeBackend {
        fn payments_list<'a>(
            &'a self,
            _request: FinancePaymentsListHttpRequest<'a>,
        ) -> FinancePaymentsListHttpFuture<'a, FinancePaymentsListHttpResponse> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let rows = self.rows.clone();
                    let context = self.context.clone();
                    Box::pin(async move {
                        Ok(FinancePaymentsListHttpResponse { data: rows, context })
                    })
                }
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinancePaymentsListHttpState {
        FinancePaymentsListHttpState::new(vec![FinancePaymentsListHttpTarget {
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

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            rows: vec![serde_json::json!({
                "id": "pay-1",
                "amount_minor": 1500,
                "status": "released"
            })],
            context: good_context(),
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .payments_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company","permissions":["finance.read","finance.write","finance.approve","finance.pay"],"role":"custom_finance_review","userId":"user-1"},"data":[{"amount_minor":1500,"id":"pay-1","status":"released"}]}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn success_without_origin_and_empty_rows_pin_exact_body() {
        let state = fake_state(FakeBackend {
            rows: Vec::new(),
            context: good_context(),
            error: None,
        });
        let (status, _headers, body) = body_text(
            state
                .payments_list(&headers(GOOD_HOST, None), "acme", Some(""))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company","permissions":["finance.read","finance.write","finance.approve","finance.pay"],"role":"custom_finance_review","userId":"user-1"},"data":[]}"#
        );
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend {
            rows: Vec::new(),
            context: good_context(),
            error: None,
        });
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            // Unknown Holding slug.
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            // Missing Host header.
            (
                headers(None, GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            // Unregistered Host.
            (
                headers(Some("other.jesadakorn.com"), GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            // Mismatched Origin.
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            // Non-empty query selector.
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("status=open"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_PAYMENTS_QUERY_INVALID","message":"The payments list uses the current Company without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.payments_list(&request_headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        // Duplicate Host header is rejected like a bad query.
        let mut duplicate = headers(GOOD_HOST, GOOD_ORIGIN);
        duplicate.append("host", HeaderValue::from_static("acme.jesadakorn.com"));
        let (status, _headers, body) =
            body_text(state.payments_list(&duplicate, "acme", None).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"FINANCE_PAYMENTS_QUERY_INVALID","message":"The payments list uses the current Company without a query selector."}}"#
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
                    "FINANCE_DOWNSTREAM_READ_UNAVAILABLE",
                    "The finance read is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_DOWNSTREAM_READ_UNAVAILABLE","message":"The finance read is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                rows: Vec::new(),
                context: good_context(),
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .payments_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[tokio::test]
    async fn context_without_finance_read_or_shape_is_rejected() {
        let cases: Vec<(Value, StatusCode, &str)> = vec![
            (
                serde_json::json!({
                    "companyId": "company",
                    "permissions": ["finance.write"],
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
            (
                serde_json::json!({
                    "companyId": "company",
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_PAYMENTS_LIST_CONTEXT_INVALID","message":"The payments list context is unavailable."}}"#,
            ),
            (
                serde_json::json!({
                    "companyId": "",
                    "permissions": ["finance.read"],
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_PAYMENTS_LIST_CONTEXT_INVALID","message":"The payments list context is unavailable."}}"#,
            ),
        ];
        for (context, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                rows: Vec::new(),
                context,
                error: None,
            });
            let (status, _headers, body) = body_text(
                state
                    .payments_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
