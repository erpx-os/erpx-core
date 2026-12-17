//! Owner-local HTTP ingress for the native Finance calculation-run
//! detail read.
//!
//! Canonical public successor of the TS catch-all
//! `GET finance/calculation-runs/{runId}` arm. Transport facts only:
//! registered Host/Holding target, exact origin, the `{run_id}` path
//! selector and an empty exact query (the TS arm takes no query
//! selector; the Company scope comes from the WorkContext). The
//! Account session, `finance.read` permission, the
//! `finance.advanced` purchased read, Company scope and the
//! serializable owner unit (including
//! `lock_finance_calculation_run_sources` and
//! `read_finance_calculation_run_detail` in
//! `finance_calculation_run_detail`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner read on the Holding unit and
//! returns its detail object (run row spread with parsed
//! input/result/explanation and events) as the route's `data`.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceCalculationRunDetailHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceCalculationRunDetailHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub run_id: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including
/// `finance.read` and the `finance.advanced` purchased-read gate),
/// locks the detail sources, and runs
/// `read_finance_calculation_run_detail` on that unit. The returned
/// object is the route's `data` payload.
pub trait FinanceCalculationRunDetailHttpBackend: Send + Sync {
    fn finance_calculation_run_detail<'a>(
        &'a self,
        request: FinanceCalculationRunDetailHttpRequest<'a>,
    ) -> FinanceCalculationRunDetailHttpFuture<'a, Value>;
}

pub struct FinanceCalculationRunDetailHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceCalculationRunDetailHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceCalculationRunDetailOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceCalculationRunDetailHttpState {
    targets: BTreeMap<(String, String), FinanceCalculationRunDetailHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceCalculationRunDetailHttpTarget,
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
        "FINANCE_CALCULATION_RUN_QUERY_INVALID",
        "The calculation run detail uses the run in the path without a query selector.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceCalculationRunDetailOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceCalculationRunDetailOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn valid_run_id(run_id: &str) -> bool {
    !run_id.is_empty()
        && run_id.encode_utf16().count() <= 200
        && !run_id.chars().any(char::is_control)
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

impl FinanceCalculationRunDetailHttpState {
    pub fn new(targets: Vec<FinanceCalculationRunDetailHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceCalculationRunDetailOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceCalculationRunDetailHttpTarget>,
        policy: FinanceCalculationRunDetailOriginPolicy,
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
                    "FINANCE_CALCULATION_RUN_HTTP_CONFIGURATION_INVALID",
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
    pub async fn finance_calculation_run_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        run_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .finance_calculation_run_detail_inner(headers, holding_slug, run_id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn finance_calculation_run_detail_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        run_id: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        if !valid_run_id(run_id) {
            return Err(missing());
        }
        target
            .target
            .backend
            .finance_calculation_run_detail(FinanceCalculationRunDetailHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                run_id,
                headers,
            })
            .await
    }
}

async fn finance_calculation_run_detail_handler(
    State(state): State<Arc<FinanceCalculationRunDetailHttpState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_calculation_run_detail(&parts.headers, &slug, &run_id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_calculation_run_detail_http_router(
    targets: Vec<FinanceCalculationRunDetailHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_calculation_run_detail_http_router_with_origin_policy(
        targets,
        FinanceCalculationRunDetailOriginPolicy::Production,
    )
}

pub fn finance_calculation_run_detail_http_router_with_origin_policy(
    targets: Vec<FinanceCalculationRunDetailHttpTarget>,
    policy: FinanceCalculationRunDetailOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceCalculationRunDetailHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/calculation-runs/{run_id}",
            get(finance_calculation_run_detail_handler),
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
        for raw in ["expand=events", "companyId=company-1", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_CALCULATION_RUN_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn valid_run_id_accepts_typical_ids_and_rejects_bad_ones() {
        assert!(valid_run_id("calc-key-1"));
        assert!(!valid_run_id(""));
        assert!(!valid_run_id("calc\n1"));
        assert!(!valid_run_id(&"x".repeat(201)));
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceCalculationRunDetailHttpBackend for Backend {
            fn finance_calculation_run_detail<'a>(
                &'a self,
                _request: FinanceCalculationRunDetailHttpRequest<'a>,
            ) -> FinanceCalculationRunDetailHttpFuture<'a, Value> {
                Box::pin(async { Ok(serde_json::json!({})) })
            }
        }
        let target = || FinanceCalculationRunDetailHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceCalculationRunDetailHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceCalculationRunDetailHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_CALCULATION_RUN_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceCalculationRunDetailHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_CALCULATION_RUN_HTTP_CONFIGURATION_INVALID"
        );
    }

    struct FakeBackend {
        data: Value,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceCalculationRunDetailHttpBackend for FakeBackend {
        fn finance_calculation_run_detail<'a>(
            &'a self,
            _request: FinanceCalculationRunDetailHttpRequest<'a>,
        ) -> FinanceCalculationRunDetailHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.data.clone()) }),
            }
        }
    }

    fn fake_target(backend: FakeBackend) -> FinanceCalculationRunDetailHttpTarget {
        FinanceCalculationRunDetailHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceCalculationRunDetailHttpState {
        FinanceCalculationRunDetailHttpState::new(vec![fake_target(backend)]).unwrap()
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

    fn detail_object() -> Value {
        serde_json::json!({
            "id": "calc-key-1",
            "kind": "allocation",
            "status": "prepared",
            "input_json": "{\"total\":\"100.00\"}",
            "input": {"total": "100.00"},
            "result_json": "{\"ok\":true}",
            "result": {"ok": true},
            "explanation_json": "{\"engine\":\"erpx-deterministic-v1\"}",
            "explanation": {"engine": "erpx-deterministic-v1"},
            "events": [{"id": "event-1", "action": "prepare", "version": 1}],
        })
    }

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let backend = || FakeBackend {
            data: detail_object(),
            error: None,
        };
        assert!(finance_calculation_run_detail_http_router(vec![fake_target(backend())]).is_ok());
        let duplicate = match finance_calculation_run_detail_http_router(vec![
            fake_target(backend()),
            fake_target(backend()),
        ]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_CALCULATION_RUN_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_spread_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            data: detail_object(),
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .finance_calculation_run_detail(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    "calc-key-1",
                    None,
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"events":[{"action":"prepare","id":"event-1","version":1}],"explanation":{"engine":"erpx-deterministic-v1"},"explanation_json":"{\"engine\":\"erpx-deterministic-v1\"}","id":"calc-key-1","input":{"total":"100.00"},"input_json":"{\"total\":\"100.00\"}","kind":"allocation","result":{"ok":true},"result_json":"{\"ok\":true}","status":"prepared"}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn success_without_origin_pins_exact_body() {
        let state = fake_state(FakeBackend {
            data: detail_object(),
            error: None,
        });
        let (status, _headers, body) = body_text(
            state
                .finance_calculation_run_detail(
                    &headers(GOOD_HOST, None),
                    "acme",
                    "calc-key-1",
                    Some(""),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"events":[{"action":"prepare","id":"event-1","version":1}],"explanation":{"engine":"erpx-deterministic-v1"},"explanation_json":"{\"engine\":\"erpx-deterministic-v1\"}","id":"calc-key-1","input":{"total":"100.00"},"input_json":"{\"total\":\"100.00\"}","kind":"allocation","result":{"ok":true},"result_json":"{\"ok\":true}","status":"prepared"}}"#
        );
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend {
            data: detail_object(),
            error: None,
        });
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let query_invalid = r#"{"error":{"code":"FINANCE_CALCULATION_RUN_QUERY_INVALID","message":"The calculation run detail uses the run in the path without a query selector."}}"#;
        let cases: Vec<(HeaderMap, &str, &str, Option<&str>, StatusCode, &str)> = vec![
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                "calc-key-1",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(None, GOOD_ORIGIN),
                "acme",
                "calc-key-1",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(Some("other.jesadakorn.com"), GOOD_ORIGIN),
                "acme",
                "calc-key-1",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                "calc-key-1",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                "calc-key-1",
                Some("expand=events"),
                StatusCode::UNPROCESSABLE_ENTITY,
                query_invalid,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                "",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
        ];
        for (request_headers, slug, run_id, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .finance_calculation_run_detail(&request_headers, slug, run_id, query)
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
                .finance_calculation_run_detail(&duplicate, "acme", "calc-key-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, query_invalid);
    }

    #[tokio::test]
    async fn backend_errors_pass_through_with_kind_status_mapping() {
        let cases: Vec<((FailureKind, &'static str, &'static str), StatusCode, &str)> = vec![
            (
                (
                    FailureKind::NotFound,
                    "CALCULATION_NOT_FOUND",
                    "Calculation run not found.",
                ),
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"CALCULATION_NOT_FOUND","message":"Calculation run not found."}}"#,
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
                    FailureKind::Unavailable,
                    "FINANCE_CALCULATION_RUN_UNAVAILABLE",
                    "The Finance calculation run is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_CALCULATION_RUN_UNAVAILABLE","message":"The Finance calculation run is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                data: detail_object(),
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .finance_calculation_run_detail(
                        &headers(GOOD_HOST, GOOD_ORIGIN),
                        "acme",
                        "calc-key-1",
                        None,
                    )
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
