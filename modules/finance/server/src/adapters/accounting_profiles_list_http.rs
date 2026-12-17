//! Owner-local HTTP ingress for the native Finance accounting-profiles list read.
//!
//! Canonical public successor of the TS catch-all `GET finance/accounting-profiles`
//! arm. Transport facts only: registered Host/Holding target, exact origin
//! and an empty exact query (the TS arm takes no selector; the Company
//! scope comes from the WorkContext). The TS arm accepted any depth under
//! `accounting-profiles`; this router is exact-path only, a deliberate
//! tightening in line with the payments/charts canonical routers. The
//! Account session, `finance.read` permission, the `finance.accounting`
//! purchase gate, Company scope and the serializable owner unit (including
//! `lock_accounting_profiles_list_sources` and `read_accounting_profiles_list`
//! in `accounting_profiles_list`) remain composition responsibilities
//! supplied through the backend trait; the router never mints a session,
//! actor, Company scope or permission. The composition backend runs the
//! owner read on the Holding unit and returns its rows.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceAccountingProfilesListHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceAccountingProfilesListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter. The backend
/// resolves the full selected WorkContext (including `finance.read` and
/// the Company scope), locks the accounting-profile sources, and runs
/// `read_accounting_profiles_list` on that unit. Rows are the route's bare
/// `data` array, newest first.
pub trait FinanceAccountingProfilesListHttpBackend: Send + Sync {
    fn accounting_profiles_list<'a>(
        &'a self,
        request: FinanceAccountingProfilesListHttpRequest<'a>,
    ) -> FinanceAccountingProfilesListHttpFuture<'a, Vec<Value>>;
}

pub struct FinanceAccountingProfilesListHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceAccountingProfilesListHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceAccountingProfilesOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceAccountingProfilesListHttpState {
    targets: BTreeMap<(String, String), FinanceAccountingProfilesListHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAccountingProfilesListHttpTarget,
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
        "FINANCE_ACCOUNTING_PROFILES_QUERY_INVALID",
        "The accounting profiles list uses the current Company without a query selector.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAccountingProfilesOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAccountingProfilesOriginPolicy::NonProduction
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

impl FinanceAccountingProfilesListHttpState {
    pub fn new(
        targets: Vec<FinanceAccountingProfilesListHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccountingProfilesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAccountingProfilesListHttpTarget>,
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
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn accounting_profiles_list(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .accounting_profiles_list_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn accounting_profiles_list_inner(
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
            .accounting_profiles_list(FinanceAccountingProfilesListHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await
    }
}

async fn accounting_profiles_list_handler(
    State(state): State<Arc<FinanceAccountingProfilesListHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .accounting_profiles_list(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_accounting_profiles_list_http_router(
    targets: Vec<FinanceAccountingProfilesListHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_accounting_profiles_list_http_router_with_origin_policy(
        targets,
        FinanceAccountingProfilesOriginPolicy::Production,
    )
}

pub fn finance_accounting_profiles_list_http_router_with_origin_policy(
    targets: Vec<FinanceAccountingProfilesListHttpTarget>,
    policy: FinanceAccountingProfilesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAccountingProfilesListHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accounting-profiles",
            get(accounting_profiles_list_handler),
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
        for raw in ["chartId=chart-1", "status=draft", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(
                error.code, "FINANCE_ACCOUNTING_PROFILES_QUERY_INVALID",
                "{raw}"
            );
        }
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceAccountingProfilesListHttpBackend for Backend {
            fn accounting_profiles_list<'a>(
                &'a self,
                _request: FinanceAccountingProfilesListHttpRequest<'a>,
            ) -> FinanceAccountingProfilesListHttpFuture<'a, Vec<Value>> {
                Box::pin(async { Ok(Vec::new()) })
            }
        }
        let target = || FinanceAccountingProfilesListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceAccountingProfilesListHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceAccountingProfilesListHttpState::new(vec![target(), target()])
        {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_ACCOUNTING_PROFILES_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceAccountingProfilesListHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_ACCOUNTING_PROFILES_HTTP_CONFIGURATION_INVALID"
        );
    }

    struct FakeBackend {
        rows: Vec<Value>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceAccountingProfilesListHttpBackend for FakeBackend {
        fn accounting_profiles_list<'a>(
            &'a self,
            _request: FinanceAccountingProfilesListHttpRequest<'a>,
        ) -> FinanceAccountingProfilesListHttpFuture<'a, Vec<Value>> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.rows.clone()) }),
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceAccountingProfilesListHttpState {
        FinanceAccountingProfilesListHttpState::new(vec![FinanceAccountingProfilesListHttpTarget {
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
        let target = || FinanceAccountingProfilesListHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend {
                rows: Vec::new(),
                error: None,
            }),
        };
        assert!(finance_accounting_profiles_list_http_router(vec![target()]).is_ok());
        let duplicate = match finance_accounting_profiles_list_http_router(vec![target(), target()])
        {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_ACCOUNTING_PROFILES_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            rows: vec![serde_json::json!({
                "id": "profile-1",
                "chart_name": "Main ledger",
                "status": "draft"
            })],
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .accounting_profiles_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":[{"chart_name":"Main ledger","id":"profile-1","status":"draft"}]}"#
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
                .accounting_profiles_list(&headers(GOOD_HOST, None), "acme", Some(""))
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
                Some("status=draft"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_ACCOUNTING_PROFILES_QUERY_INVALID","message":"The accounting profiles list uses the current Company without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .accounting_profiles_list(&request_headers, slug, query)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        let mut duplicate = headers(GOOD_HOST, GOOD_ORIGIN);
        duplicate.append("host", HeaderValue::from_static("acme.jesadakorn.com"));
        let (status, _headers, body) = body_text(
            state
                .accounting_profiles_list(&duplicate, "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"FINANCE_ACCOUNTING_PROFILES_QUERY_INVALID","message":"The accounting profiles list uses the current Company without a query selector."}}"#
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
                    "FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE",
                    "The accounting profiles list is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE","message":"The accounting profiles list is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                rows: Vec::new(),
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .accounting_profiles_list(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
