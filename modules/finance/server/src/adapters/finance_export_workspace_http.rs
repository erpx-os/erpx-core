//! Owner-local HTTP ingress for the native Finance retained-export
//! reads.
//!
//! Canonical public successors of the TS catch-all GET arms
//! `group-editions/{id}/export`, `report-snapshots/{id}/export`,
//! `statement-packages/{id}/export`, `thai-documents/{id}/export`
//! and `vat-packages/{id}/export`. Transport facts only: registered
//! Host/Holding target, exact origin, the path id and an empty
//! exact query (the TS arms take no selector). The Account session,
//! `finance.read` permission, the purchased-read gates, actor
//! scope and the serializable owner unit (including
//! `lock_finance_export_workspace_sources` and the
//! `read_finance_*_export` readers in `finance_export_workspace`)
//! remain composition responsibilities supplied through the backend
//! trait; the router never mints a session, actor, Company scope or
//! permission. Download headers reproduce the TS route per arm:
//! content type, disposition filename, cache control, nosniff and
//! the checksum header appear exactly where the retained TS route
//! set them (the VAT export carries no checksum header).
#[cfg(test)]
use erpx_platform_runtime_server::public::http_support::to_bytes;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

use super::finance_export_workspace::FinanceRetainedExport;

pub type FinanceExportWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceGroupEditionExportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub edition_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceReportSnapshotExportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub snapshot_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceStatementPackageExportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub package_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceThaiDocumentExportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub document_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceVatPackageExportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub package_id: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including
/// `finance.read`, the purchased read and any Company scope gate),
/// locks the export sources, and runs the matching
/// `read_finance_*_export` reader on that unit.
pub trait FinanceExportWorkspaceHttpBackend: Send + Sync {
    fn group_edition_export<'a>(
        &'a self,
        request: FinanceGroupEditionExportHttpRequest<'a>,
    ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport>;
    fn report_snapshot_export<'a>(
        &'a self,
        request: FinanceReportSnapshotExportHttpRequest<'a>,
    ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport>;
    fn statement_package_export<'a>(
        &'a self,
        request: FinanceStatementPackageExportHttpRequest<'a>,
    ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport>;
    fn thai_document_export<'a>(
        &'a self,
        request: FinanceThaiDocumentExportHttpRequest<'a>,
    ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport>;
    fn vat_package_export<'a>(
        &'a self,
        request: FinanceVatPackageExportHttpRequest<'a>,
    ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport>;
}

pub struct FinanceExportWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceExportWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's
/// NODE_ENV. Supplied by composition, never inferred from Host or
/// headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceExportWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceExportWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceExportWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceExportWorkspaceHttpTarget,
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
        "FINANCE_EXPORT_WORKSPACE_QUERY_INVALID",
        "The retained Finance exports use no query selector.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_EXPORT_WORKSPACE_UNAVAILABLE",
        "The Finance retained export is unavailable.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceExportWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceExportWorkspaceOriginPolicy::NonProduction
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

/// Per-arm download headers, exactly as the TS route set them.
#[derive(Clone, Copy)]
struct ExportHeaders {
    content_type: &'static str,
    cache_control: bool,
    nosniff: bool,
    checksum_header: bool,
}

const GROUP_HEADERS: ExportHeaders = ExportHeaders {
    content_type: "text/csv; charset=utf-8",
    cache_control: false,
    nosniff: false,
    checksum_header: true,
};
const REPORT_SNAPSHOT_HEADERS: ExportHeaders = ExportHeaders {
    content_type: "text/csv; charset=utf-8",
    cache_control: true,
    nosniff: false,
    checksum_header: true,
};
const HTML_HEADERS: ExportHeaders = ExportHeaders {
    content_type: "text/html; charset=utf-8",
    cache_control: true,
    nosniff: true,
    checksum_header: true,
};
const VAT_HEADERS: ExportHeaders = ExportHeaders {
    content_type: "text/csv; charset=utf-8",
    cache_control: true,
    nosniff: false,
    checksum_header: false,
};

fn export_response(
    exported: FinanceRetainedExport,
    headers: ExportHeaders,
) -> Result<Response, BusinessError> {
    if exported.filename.is_empty()
        || exported
            .filename
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '"' | '\\'))
    {
        return Err(unavailable());
    }
    let disposition =
        HeaderValue::from_str(&format!("attachment; filename=\"{}\"", exported.filename))
            .map_err(|_| unavailable())?;
    let content_length = exported.content.len();
    let mut response = (StatusCode::OK, exported.content).into_response();
    let response_headers = response.headers_mut();
    response_headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&content_length.to_string()).map_err(|_| unavailable())?,
    );
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(headers.content_type),
    );
    response_headers.insert(header::CONTENT_DISPOSITION, disposition);
    if headers.cache_control {
        response_headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    if headers.nosniff {
        response_headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
    }
    if headers.checksum_header {
        let sha256 = HeaderValue::from_str(&exported.sha256).map_err(|_| unavailable())?;
        response_headers.insert("x-content-sha256", sha256);
    }
    Ok(response)
}

impl FinanceExportWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceExportWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceExportWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceExportWorkspaceHttpTarget>,
        policy: FinanceExportWorkspaceOriginPolicy,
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
                    "FINANCE_EXPORT_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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
    pub async fn group_edition_export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        edition_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .group_edition_export_inner(headers, holding_slug, edition_id, query_raw)
            .await
        {
            Ok(exported) => match export_response(exported, GROUP_HEADERS) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn group_edition_export_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        edition_id: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceRetainedExport, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .group_edition_export(FinanceGroupEditionExportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                edition_id,
                headers,
            })
            .await
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn report_snapshot_export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        snapshot_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .report_snapshot_export_inner(headers, holding_slug, snapshot_id, query_raw)
            .await
        {
            Ok(exported) => match export_response(exported, REPORT_SNAPSHOT_HEADERS) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn report_snapshot_export_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        snapshot_id: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceRetainedExport, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .report_snapshot_export(FinanceReportSnapshotExportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                snapshot_id,
                headers,
            })
            .await
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn statement_package_export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .statement_package_export_inner(headers, holding_slug, package_id, query_raw)
            .await
        {
            Ok(exported) => match export_response(exported, HTML_HEADERS) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn statement_package_export_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceRetainedExport, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .statement_package_export(FinanceStatementPackageExportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                package_id,
                headers,
            })
            .await
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn thai_document_export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        document_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .thai_document_export_inner(headers, holding_slug, document_id, query_raw)
            .await
        {
            Ok(exported) => match export_response(exported, HTML_HEADERS) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn thai_document_export_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        document_id: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceRetainedExport, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .thai_document_export(FinanceThaiDocumentExportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                document_id,
                headers,
            })
            .await
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn vat_package_export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .vat_package_export_inner(headers, holding_slug, package_id, query_raw)
            .await
        {
            Ok(exported) => match export_response(exported, VAT_HEADERS) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn vat_package_export_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceRetainedExport, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .vat_package_export(FinanceVatPackageExportHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                package_id,
                headers,
            })
            .await
    }
}

async fn group_edition_export_handler(
    State(state): State<Arc<FinanceExportWorkspaceHttpState>>,
    Path((slug, edition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .group_edition_export(&parts.headers, &slug, &edition_id, parts.uri.query())
        .await
}

async fn report_snapshot_export_handler(
    State(state): State<Arc<FinanceExportWorkspaceHttpState>>,
    Path((slug, snapshot_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .report_snapshot_export(&parts.headers, &slug, &snapshot_id, parts.uri.query())
        .await
}

async fn statement_package_export_handler(
    State(state): State<Arc<FinanceExportWorkspaceHttpState>>,
    Path((slug, package_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .statement_package_export(&parts.headers, &slug, &package_id, parts.uri.query())
        .await
}

async fn thai_document_export_handler(
    State(state): State<Arc<FinanceExportWorkspaceHttpState>>,
    Path((slug, document_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .thai_document_export(&parts.headers, &slug, &document_id, parts.uri.query())
        .await
}

async fn vat_package_export_handler(
    State(state): State<Arc<FinanceExportWorkspaceHttpState>>,
    Path((slug, package_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .vat_package_export(&parts.headers, &slug, &package_id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_export_workspace_http_router(
    targets: Vec<FinanceExportWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_export_workspace_http_router_with_origin_policy(
        targets,
        FinanceExportWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_export_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceExportWorkspaceHttpTarget>,
    policy: FinanceExportWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceExportWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/group-editions/{edition_id}/export",
            get(group_edition_export_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/report-snapshots/{snapshot_id}/export",
            get(report_snapshot_export_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/statement-packages/{package_id}/export",
            get(statement_package_export_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/thai-documents/{document_id}/export",
            get(thai_document_export_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/vat-packages/{package_id}/export",
            get(vat_package_export_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBackend {
        exported: FinanceRetainedExport,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FakeBackend {
        fn ok() -> Self {
            Self {
                exported: FinanceRetainedExport {
                    content: "abc".to_owned(),
                    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                        .to_owned(),
                    filename: "download.csv".to_owned(),
                },
                error: None,
            }
        }

        fn result(&self) -> Result<FinanceRetainedExport, BusinessError> {
            match self.error {
                Some((kind, code, message)) => Err(BusinessError::new(kind, code, message)),
                None => Ok(self.exported.clone()),
            }
        }
    }

    impl FinanceExportWorkspaceHttpBackend for FakeBackend {
        fn group_edition_export<'a>(
            &'a self,
            _request: FinanceGroupEditionExportHttpRequest<'a>,
        ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport> {
            Box::pin(async move { self.result() })
        }

        fn report_snapshot_export<'a>(
            &'a self,
            _request: FinanceReportSnapshotExportHttpRequest<'a>,
        ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport> {
            Box::pin(async move { self.result() })
        }

        fn statement_package_export<'a>(
            &'a self,
            _request: FinanceStatementPackageExportHttpRequest<'a>,
        ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport> {
            Box::pin(async move { self.result() })
        }

        fn thai_document_export<'a>(
            &'a self,
            _request: FinanceThaiDocumentExportHttpRequest<'a>,
        ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport> {
            Box::pin(async move { self.result() })
        }

        fn vat_package_export<'a>(
            &'a self,
            _request: FinanceVatPackageExportHttpRequest<'a>,
        ) -> FinanceExportWorkspaceHttpFuture<'a, FinanceRetainedExport> {
            Box::pin(async move { self.result() })
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceExportWorkspaceHttpState {
        FinanceExportWorkspaceHttpState::new(vec![FinanceExportWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }])
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            "host",
            HeaderValue::from_str("acme.jesadakorn.com").unwrap(),
        );
        headers.insert(
            "origin",
            HeaderValue::from_str("https://acme.jesadakorn.com").unwrap(),
        );
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[test]
    fn parse_query_accepts_only_the_empty_query() {
        assert!(parse_query(None).is_ok());
        assert!(parse_query(Some("")).is_ok());
        assert_eq!(
            parse_query(Some("bogus=1")).unwrap_err().code,
            "FINANCE_EXPORT_WORKSPACE_QUERY_INVALID"
        );
    }

    #[tokio::test]
    async fn group_export_headers_match_ts_route() {
        let state = fake_state(FakeBackend::ok());
        let (status, headers, body) = body_text(
            state
                .group_edition_export(&headers(), "acme", "edition-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "abc");
        assert_eq!(headers["content-type"], "text/csv; charset=utf-8");
        assert_eq!(
            headers["content-disposition"],
            "attachment; filename=\"download.csv\""
        );
        assert_eq!(
            headers["x-content-sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(headers.get(header::CACHE_CONTROL).is_none());
        assert!(headers.get(header::X_CONTENT_TYPE_OPTIONS).is_none());
    }

    #[tokio::test]
    async fn vat_export_headers_omit_checksum_and_nosniff_like_ts_route() {
        let state = fake_state(FakeBackend::ok());
        let (status, headers, _) = body_text(
            state
                .vat_package_export(&headers(), "acme", "package-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("private, no-store")
        );
        assert!(!headers.contains_key("x-content-sha256"));
        assert!(headers.get(header::X_CONTENT_TYPE_OPTIONS).is_none());
    }

    #[tokio::test]
    async fn html_exports_carry_nosniff_cache_and_checksum() {
        let state = fake_state(FakeBackend::ok());
        for response in [
            state
                .statement_package_export(&headers(), "acme", "package-1", None)
                .await,
            state
                .thai_document_export(&headers(), "acme", "document-1", None)
                .await,
        ] {
            let (status, headers, _) = body_text(response).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(headers["content-type"], "text/html; charset=utf-8");
            assert_eq!(
                headers
                    .get(header::X_CONTENT_TYPE_OPTIONS)
                    .and_then(|v| v.to_str().ok()),
                Some("nosniff")
            );
            assert_eq!(
                headers
                    .get(header::CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok()),
                Some("private, no-store")
            );
            assert!(headers.contains_key("x-content-sha256"));
        }
        let (status, headers, _) = body_text(
            state
                .report_snapshot_export(&headers(), "acme", "snapshot-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], "text/csv; charset=utf-8");
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("private, no-store")
        );
        assert!(headers.contains_key("x-content-sha256"));
        assert!(headers.get(header::X_CONTENT_TYPE_OPTIONS).is_none());
    }

    #[tokio::test]
    async fn statement_export_headers_represent_retained_bytes_without_private_ids() {
        let backend = FakeBackend {
            exported: FinanceRetainedExport {
                content: "abc".to_owned(),
                sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                    .to_owned(),
                filename: "financial-statements-edition-4.html".to_owned(),
            },
            error: None,
        };
        let state = fake_state(backend);
        let (status, headers, body) = body_text(
            state
                .statement_package_export(&headers(), "acme", "package-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "abc");
        assert_eq!(headers["content-type"], "text/html; charset=utf-8");
        assert_eq!(headers[header::CONTENT_LENGTH], body.len().to_string());
        assert_eq!(
            headers["x-content-sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            headers["content-disposition"],
            "attachment; filename=\"financial-statements-edition-4.html\""
        );
        for value in headers.values() {
            assert!(!value.to_str().unwrap_or_default().contains("package-1"));
        }
    }

    #[tokio::test]
    async fn unknown_host_query_and_backend_errors_map_to_ts_statuses() {
        let state = fake_state(FakeBackend::ok());
        let mut foreign = HeaderMap::new();
        foreign.insert(
            "host",
            HeaderValue::from_str("other.jesadakorn.com").unwrap(),
        );
        let (status, _, _) = body_text(
            state
                .thai_document_export(&foreign, "acme", "document-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _, body) = body_text(
            state
                .thai_document_export(&headers(), "acme", "document-1", Some("bogus=1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("FINANCE_EXPORT_WORKSPACE_QUERY_INVALID"));

        let failing = fake_state(FakeBackend {
            exported: FakeBackend::ok().exported,
            error: Some((
                FailureKind::NotFound,
                "THAI_DOCUMENT_NOT_FOUND",
                "The retained issued document was not found.",
            )),
        });
        let (status, _, _) = body_text(
            failing
                .thai_document_export(&headers(), "acme", "document-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn scope_and_stale_stamp_errors_map_without_export_bytes() {
        let denied = fake_state(FakeBackend {
            exported: FakeBackend::ok().exported,
            error: Some((
                FailureKind::Forbidden,
                "COMPANY_FINANCE_REQUIRED",
                "Use a current Company Finance assignment.",
            )),
        });
        let (status, _, body) = body_text(
            denied
                .report_snapshot_export(&headers(), "acme", "snapshot-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("COMPANY_FINANCE_REQUIRED"));
        assert!(!body.contains("abc"));

        let stale = fake_state(FakeBackend {
            exported: FakeBackend::ok().exported,
            error: Some((
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )),
        });
        let (status, _, body) = body_text(
            stale
                .statement_package_export(&headers(), "acme", "package-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body.contains("WORK_CONTEXT_CHANGED"));
        assert!(!body.contains("abc"));
    }

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let target = || FinanceExportWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend::ok()),
        };
        assert!(finance_export_workspace_http_router(vec![target()]).is_ok());
        let error = finance_export_workspace_http_router(vec![target(), target()]).unwrap_err();
        assert_eq!(
            error.code,
            "FINANCE_EXPORT_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }
}
