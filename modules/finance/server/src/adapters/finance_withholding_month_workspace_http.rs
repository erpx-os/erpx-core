//! Owner-local HTTP ingress for the native Finance withholding-month
//! workspace and manual-workpaper export reads.
//!
//! Canonical public successors of the TS catch-all
//! `GET finance/withholding-months` and
//! `GET finance/withholding-months/{id}/export` arms. Transport facts
//! only: registered Host/Holding target, exact origin and an empty
//! exact query (the TS arms take no selector; the Company scope comes
//! from the WorkContext). The Account session, `finance.read`
//! permission, the `finance.tax` purchase gate, Company tax authority
//! and the serializable owner unit (including
//! `lock_finance_withholding_month_workspace_sources` and
//! `read_finance_withholding_month_workspace` /
//! `read_finance_withholding_month_export` in
//! `finance_withholding_month_workspace`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner reads on the Holding unit and
//! returns the workspace object or the checksum-verified workpaper.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

use super::finance_withholding_month_workspace::WithholdingPackageExport;

pub type FinanceWithholdingMonthWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceWithholdingMonthWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceWithholdingMonthExportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub package_id: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including
/// `finance.read` and Company tax authority), locks the
/// withholding-month sources, and runs
/// `read_finance_withholding_month_workspace` /
/// `read_finance_withholding_month_export` on that unit.
pub trait FinanceWithholdingMonthWorkspaceHttpBackend: Send + Sync {
    fn withholding_month_workspace<'a>(
        &'a self,
        request: FinanceWithholdingMonthWorkspaceHttpRequest<'a>,
    ) -> FinanceWithholdingMonthWorkspaceHttpFuture<'a, Value>;
    fn withholding_month_export<'a>(
        &'a self,
        request: FinanceWithholdingMonthExportHttpRequest<'a>,
    ) -> FinanceWithholdingMonthWorkspaceHttpFuture<'a, WithholdingPackageExport>;
}

pub struct FinanceWithholdingMonthWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceWithholdingMonthWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceWithholdingMonthWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceWithholdingMonthWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceWithholdingMonthWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceWithholdingMonthWorkspaceHttpTarget,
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
        "FINANCE_WITHHOLDING_MONTH_WORKSPACE_QUERY_INVALID",
        "The withholding-month workspace uses the current Company without a query selector.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE",
        "The Finance withholding-month workspace is unavailable.",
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

fn valid_origin(
    origin: &str,
    host: &str,
    policy: FinanceWithholdingMonthWorkspaceOriginPolicy,
) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceWithholdingMonthWorkspaceOriginPolicy::NonProduction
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

/// The TS export response: the retained CSV bytes with the manual
/// workpaper filename and its checksum header.
fn export_response(exported: WithholdingPackageExport) -> Result<Response, BusinessError> {
    let filename = format!(
        "{}-{}-manual-workpaper.csv",
        exported.form_kind, exported.month
    );
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .map_err(|_| unavailable())?;
    let sha256 = HeaderValue::from_str(&exported.sha256).map_err(|_| unavailable())?;
    let mut response = (StatusCode::OK, exported.content).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-content-sha256", sha256);
    Ok(response)
}

impl FinanceWithholdingMonthWorkspaceHttpState {
    pub fn new(
        targets: Vec<FinanceWithholdingMonthWorkspaceHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceWithholdingMonthWorkspaceOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceWithholdingMonthWorkspaceHttpTarget>,
        policy: FinanceWithholdingMonthWorkspaceOriginPolicy,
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
                    "FINANCE_WITHHOLDING_MONTH_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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
    pub async fn withholding_month_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .withholding_month_workspace_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn withholding_month_workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .withholding_month_workspace(FinanceWithholdingMonthWorkspaceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await
    }

    /// Exact GET export handler used by both the Router and owner tests.
    pub async fn withholding_month_export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .withholding_month_export_inner(headers, holding_slug, package_id, query_raw)
            .await
        {
            Ok(exported) => match export_response(exported) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn withholding_month_export_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        query_raw: Option<&str>,
    ) -> Result<WithholdingPackageExport, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .withholding_month_export(FinanceWithholdingMonthExportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                package_id,
                headers,
            })
            .await
    }
}

async fn withholding_month_workspace_handler(
    State(state): State<Arc<FinanceWithholdingMonthWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .withholding_month_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn withholding_month_export_handler(
    State(state): State<Arc<FinanceWithholdingMonthWorkspaceHttpState>>,
    Path((slug, package_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .withholding_month_export(&parts.headers, &slug, &package_id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_withholding_month_workspace_http_router(
    targets: Vec<FinanceWithholdingMonthWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_withholding_month_workspace_http_router_with_origin_policy(
        targets,
        FinanceWithholdingMonthWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_withholding_month_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceWithholdingMonthWorkspaceHttpTarget>,
    policy: FinanceWithholdingMonthWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceWithholdingMonthWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-months",
            get(withholding_month_workspace_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-months/{package_id}/export",
            get(withholding_month_export_handler),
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
        for raw in ["month=2026-11", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(
                error.code, "FINANCE_WITHHOLDING_MONTH_WORKSPACE_QUERY_INVALID",
                "{raw}"
            );
        }
    }

    struct FakeBackend {
        data: Value,
        exported: WithholdingPackageExport,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FakeBackend {
        fn ok() -> Self {
            Self {
                data: Value::Null,
                exported: WithholdingPackageExport {
                    content: "abc".to_owned(),
                    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                        .to_owned(),
                    form_kind: "pnd3".to_owned(),
                    month: "2026-11".to_owned(),
                },
                error: None,
            }
        }
    }

    impl FinanceWithholdingMonthWorkspaceHttpBackend for FakeBackend {
        fn withholding_month_workspace<'a>(
            &'a self,
            _request: FinanceWithholdingMonthWorkspaceHttpRequest<'a>,
        ) -> FinanceWithholdingMonthWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.data.clone()) }),
            }
        }

        fn withholding_month_export<'a>(
            &'a self,
            _request: FinanceWithholdingMonthExportHttpRequest<'a>,
        ) -> FinanceWithholdingMonthWorkspaceHttpFuture<'a, WithholdingPackageExport> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.exported.clone()) }),
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceWithholdingMonthWorkspaceHttpState {
        FinanceWithholdingMonthWorkspaceHttpState::new(vec![
            FinanceWithholdingMonthWorkspaceHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(backend),
            },
        ])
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
        let target = || FinanceWithholdingMonthWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend::ok()),
        };
        assert!(finance_withholding_month_workspace_http_router(vec![target()]).is_ok());
        let duplicate =
            match finance_withholding_month_workspace_http_router(vec![target(), target()]) {
                Ok(_) => panic!("duplicate target accepted"),
                Err(error) => error,
            };
        assert_eq!(
            duplicate.code,
            "FINANCE_WITHHOLDING_MONTH_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn workspace_success_pins_exact_body_and_no_store_headers() {
        let mut backend = FakeBackend::ok();
        backend.data = serde_json::json!({
            "packages": [{"id": "pkg-1"}],
            "banks": []
        });
        let state = fake_state(backend);
        let (status, headers, body) = body_text(
            state
                .withholding_month_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"data":{"banks":[],"packages":[{"id":"pkg-1"}]}}"#);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn export_success_pins_csv_bytes_and_ts_headers() {
        let state = fake_state(FakeBackend::ok());
        let (status, headers, body) = body_text(
            state
                .withholding_month_export(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", "pkg-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "abc");
        assert_eq!(headers[header::CONTENT_TYPE], "text/csv; charset=utf-8");
        assert_eq!(
            headers[header::CONTENT_DISPOSITION],
            "attachment; filename=\"pnd3-2026-11-manual-workpaper.csv\""
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            headers["x-content-sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend::ok());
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
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("month=2026-11"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_WITHHOLDING_MONTH_WORKSPACE_QUERY_INVALID","message":"The withholding-month workspace uses the current Company without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .withholding_month_workspace(&request_headers, slug, query)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
        let (status, _headers, body) = body_text(
            state
                .withholding_month_export(&headers(GOOD_HOST, GOOD_ORIGIN), "other", "pkg-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, not_found);
    }

    #[tokio::test]
    async fn backend_errors_pass_through_with_kind_status_mapping() {
        let cases: Vec<((FailureKind, &'static str, &'static str), StatusCode, &str)> = vec![
            (
                (
                    FailureKind::Forbidden,
                    "COMPANY_TAX_AUTHORITY_REQUIRED",
                    "Use a Company Finance assignment for statutory identities and documents.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"COMPANY_TAX_AUTHORITY_REQUIRED","message":"Use a Company Finance assignment for statutory identities and documents."}}"#,
            ),
            (
                (
                    FailureKind::NotFound,
                    "WITHHOLDING_PACKAGE_NOT_FOUND",
                    "The Company monthly withholding workpaper was not found.",
                ),
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"WITHHOLDING_PACKAGE_NOT_FOUND","message":"The Company monthly withholding workpaper was not found."}}"#,
            ),
            (
                (
                    FailureKind::Conflict,
                    "WITHHOLDING_EXPORT_CHECKSUM_INVALID",
                    "The retained manual filing workpaper failed its source checksum.",
                ),
                StatusCode::CONFLICT,
                r#"{"error":{"code":"WITHHOLDING_EXPORT_CHECKSUM_INVALID","message":"The retained manual filing workpaper failed its source checksum."}}"#,
            ),
            (
                (
                    FailureKind::Unavailable,
                    "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE",
                    "The Finance withholding-month workspace is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE","message":"The Finance withholding-month workspace is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let mut backend = FakeBackend::ok();
            backend.error = Some(error);
            let state = fake_state(backend);
            let (status, _headers, body) = body_text(
                state
                    .withholding_month_export(
                        &headers(GOOD_HOST, GOOD_ORIGIN),
                        "acme",
                        "pkg-1",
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
