//! Owner-local HTTP ingress for the native Finance company workspace
//! reads.
//!
//! Canonical public successors of the TS catch-all GET arms
//! `planning`, `budget-revisions/{id}/actuals`, `statement-packages`,
//! `year-closings`, `statement-packages/{id}`, `assets` and
//! `assets/{id}`. Transport facts only: registered Host/Holding
//! target, exact origin, the path id and the workspace chart selector
//! (`chartId` on planning and the statement list; no selector
//! elsewhere). The Account session, `finance.read` permission, the
//! purchased-read gates, Company scope, the Company Money configured
//! scale and the serializable owner unit (including
//! `lock_finance_company_workspace_sources` and the
//! `read_finance_*` readers in `finance_company_workspace`) remain
//! composition responsibilities supplied through the backend trait;
//! the router never mints a session, actor, Company scope or
//! permission. The composition backend runs the owner read on the
//! Holding unit and returns its workspace object (or, for `assets`,
//! its bare array) as the route's `data`.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceCompanyWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceCompanyWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceReportingWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. Each
/// method resolves the full selected WorkContext (including
/// `finance.read`, the applicable purchased-read gate and, for the
/// statement arms, Company scope), locks the workspace sources and
/// runs the matching `read_finance_*` reader on that unit. The
/// returned value is the route's `data` payload.
pub trait FinanceCompanyWorkspaceHttpBackend: Send + Sync {
    fn finance_planning_workspace<'a>(
        &'a self,
        request: FinanceCompanyWorkspaceHttpRequest<'a>,
        chart_id: String,
    ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value>;
    fn finance_budget_actuals<'a>(
        &'a self,
        request: FinanceCompanyWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value>;
    fn finance_reporting_workspace<'a>(
        &'a self,
        request: FinanceCompanyWorkspaceHttpRequest<'a>,
        chart_id: String,
    ) -> FinanceCompanyWorkspaceHttpFuture<'a, FinanceReportingWorkspaceHttpResponse>;
    fn finance_statement_package_detail<'a>(
        &'a self,
        request: FinanceCompanyWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value>;
    fn finance_asset_page<'a>(
        &'a self,
        request: FinanceCompanyWorkspaceHttpRequest<'a>,
    ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value>;
    fn finance_asset_detail<'a>(
        &'a self,
        request: FinanceCompanyWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value>;
}

pub struct FinanceCompanyWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceCompanyWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceCompanyWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceCompanyWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceCompanyWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceCompanyWorkspaceHttpTarget,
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
        "FINANCE_COMPANY_WORKSPACE_QUERY_INVALID",
        "Use a valid Finance company workspace query.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceCompanyWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceCompanyWorkspaceOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_empty_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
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

/// The workspace chart selector: at most one `chartId`, nothing else.
/// An absent selector reads as the empty chart, matching the TS `?? ""`
/// default (which then reads as not found owner-side).
fn parse_chart_query(raw: Option<&str>) -> Result<String, BusinessError> {
    let raw = raw.filter(|value| !value.is_empty());
    let Some(raw) = raw else {
        return Ok(String::new());
    };
    let mut chart_id: Option<String> = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        if key != "chartId" || chart_id.is_some() {
            return Err(query_invalid());
        }
        chart_id = Some(decode_component(value)?);
    }
    Ok(chart_id.unwrap_or_default())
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
        "FINANCE_COMPANY_WORKSPACE_CONTEXT_INVALID",
        "The Finance company workspace context is unavailable.",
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

fn scoped_rows(data: &Value, company_id: &str) -> Result<(), BusinessError> {
    for key in ["packages", "closings", "accounts"] {
        let Some(rows) = data.get(key) else {
            continue;
        };
        let rows = rows.as_array().ok_or_else(context_invalid)?;
        for row in rows {
            match row.get("company_id") {
                None | Some(Value::Null) => {}
                Some(Value::String(owner)) if !owner.is_empty() && owner == company_id => {}
                _ => return Err(context_invalid()),
            }
        }
    }
    Ok(())
}

fn reporting_envelope(
    response: FinanceReportingWorkspaceHttpResponse,
) -> Result<Value, BusinessError> {
    authorized_context(&response.context)?;
    let company_id = response
        .context
        .get("companyId")
        .and_then(Value::as_str)
        .ok_or_else(context_invalid)?;
    scoped_rows(&response.data, company_id)?;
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

impl FinanceCompanyWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceCompanyWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceCompanyWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceCompanyWorkspaceHttpTarget>,
        policy: FinanceCompanyWorkspaceOriginPolicy,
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
                    "FINANCE_COMPANY_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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

    fn request<'a>(
        parsed: &ParsedTarget<'a>,
        headers: &'a HeaderMap,
    ) -> FinanceCompanyWorkspaceHttpRequest<'a> {
        FinanceCompanyWorkspaceHttpRequest {
            host: parsed.host,
            holding_slug: &parsed.target.holding_slug,
            headers,
        }
    }

    /// Exact `GET planning` handler used by the Router and tests.
    pub async fn finance_planning_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.planning_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn planning_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let chart_id = parse_chart_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_planning_workspace(Self::request(&parsed, headers), chart_id)
            .await
    }

    /// Exact `GET budget-revisions/{id}/actuals` handler.
    pub async fn finance_budget_actuals(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .actuals_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn actuals_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_budget_actuals(Self::request(&parsed, headers), id)
            .await
    }

    /// Exact `GET statement-packages` / `GET year-closings` handler.
    pub async fn finance_reporting_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.reporting_inner(headers, holding_slug, query_raw).await {
            Ok(envelope) => bounded(envelope),
            Err(error) => error_response(error),
        }
    }

    async fn reporting_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let chart_id = parse_chart_query(query_raw)?;
        let response = parsed
            .target
            .backend
            .finance_reporting_workspace(Self::request(&parsed, headers), chart_id)
            .await?;
        reporting_envelope(response)
    }

    /// Exact `GET statement-packages/{id}` handler.
    pub async fn finance_statement_package_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .package_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn package_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_statement_package_detail(Self::request(&parsed, headers), id)
            .await
    }

    /// Exact `GET assets` handler (bare-array data).
    pub async fn finance_asset_page(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .asset_page_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn asset_page_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_asset_page(Self::request(&parsed, headers))
            .await
    }

    /// Exact `GET assets/{id}` handler.
    pub async fn finance_asset_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .asset_detail_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn asset_detail_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_asset_detail(Self::request(&parsed, headers), id)
            .await
    }
}

async fn planning_handler(
    State(state): State<Arc<FinanceCompanyWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_planning_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn budget_actuals_handler(
    State(state): State<Arc<FinanceCompanyWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_budget_actuals(&parts.headers, &slug, id, parts.uri.query())
        .await
}

async fn reporting_handler(
    State(state): State<Arc<FinanceCompanyWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_reporting_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn statement_package_detail_handler(
    State(state): State<Arc<FinanceCompanyWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_statement_package_detail(&parts.headers, &slug, id, parts.uri.query())
        .await
}

async fn asset_page_handler(
    State(state): State<Arc<FinanceCompanyWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_asset_page(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn asset_detail_handler(
    State(state): State<Arc<FinanceCompanyWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_asset_detail(&parts.headers, &slug, id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_company_workspace_http_router(
    targets: Vec<FinanceCompanyWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_company_workspace_http_router_with_origin_policy(
        targets,
        FinanceCompanyWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_company_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceCompanyWorkspaceHttpTarget>,
    policy: FinanceCompanyWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceCompanyWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/planning",
            get(planning_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/budget-revisions/{id}/actuals",
            get(budget_actuals_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/statement-packages",
            get(reporting_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/year-closings",
            get(reporting_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/statement-packages/{id}",
            get(statement_package_detail_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/assets",
            get(asset_page_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/assets/{id}",
            get(asset_detail_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
        context: Option<Value>,
        reporting_data: Option<Value>,
    }

    fn fake_authorized_context() -> Value {
        serde_json::json!({
            "companyId": "company-1",
            "role": "accountant",
            "userId": "user-1",
            "permissions": ["finance.read", "finance.write"],
        })
    }

    impl FakeBackend {
        fn finish(&self, value: Value) -> FinanceCompanyWorkspaceHttpFuture<'_, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(value) }),
            }
        }
    }

    impl FinanceCompanyWorkspaceHttpBackend for FakeBackend {
        fn finance_planning_workspace<'a>(
            &'a self,
            _request: FinanceCompanyWorkspaceHttpRequest<'a>,
            chart_id: String,
        ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value> {
            self.finish(serde_json::json!({"chartId": chart_id, "accounts": []}))
        }
        fn finance_budget_actuals<'a>(
            &'a self,
            _request: FinanceCompanyWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value> {
            self.finish(serde_json::json!({"id": id, "lines": []}))
        }
        fn finance_reporting_workspace<'a>(
            &'a self,
            _request: FinanceCompanyWorkspaceHttpRequest<'a>,
            chart_id: String,
        ) -> FinanceCompanyWorkspaceHttpFuture<'a, FinanceReportingWorkspaceHttpResponse> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let context = self.context.clone().unwrap_or_else(fake_authorized_context);
                    let data = self
                        .reporting_data
                        .clone()
                        .unwrap_or_else(|| serde_json::json!({"chartId": chart_id, "packages": []}));
                    Box::pin(async move {
                        Ok(FinanceReportingWorkspaceHttpResponse { data, context })
                    })
                }
            }
        }
        fn finance_statement_package_detail<'a>(
            &'a self,
            _request: FinanceCompanyWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value> {
            self.finish(serde_json::json!({"row": {"id": id}}))
        }
        fn finance_asset_page<'a>(
            &'a self,
            _request: FinanceCompanyWorkspaceHttpRequest<'a>,
        ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value> {
            self.finish(serde_json::json!([{"id": "asset-1"}]))
        }
        fn finance_asset_detail<'a>(
            &'a self,
            _request: FinanceCompanyWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceCompanyWorkspaceHttpFuture<'a, Value> {
            self.finish(serde_json::json!({"asset": {"id": id}}))
        }
    }

    fn fake_state(
        error: Option<(FailureKind, &'static str, &'static str)>,
    ) -> FinanceCompanyWorkspaceHttpState {
        fake_backend_state(FakeBackend {
            error,
            context: None,
            reporting_data: None,
        })
    }

    fn fake_backend_state(backend: FakeBackend) -> FinanceCompanyWorkspaceHttpState {
        FinanceCompanyWorkspaceHttpState::new(vec![FinanceCompanyWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }])
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://acme.jesadakorn.com"),
        );
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[test]
    fn chart_query_parsing() {
        assert_eq!(parse_chart_query(None).unwrap(), "");
        assert_eq!(parse_chart_query(Some("")).unwrap(), "");
        assert_eq!(parse_chart_query(Some("chartId=c1")).unwrap(), "c1");
        assert_eq!(parse_chart_query(Some("chartId=")).unwrap(), "");
        assert_eq!(parse_chart_query(Some("chartId=a%20b")).unwrap(), "a b");
        assert!(parse_chart_query(Some("chartId=a&chartId=b")).is_err());
        assert!(parse_chart_query(Some("other=1")).is_err());
        assert!(parse_chart_query(Some("chartId")).is_err());
    }

    #[tokio::test]
    async fn planning_and_reporting_success() {
        let state = fake_state(None);
        let (status, body) = body_text(
            state
                .finance_planning_workspace(&headers(), "acme", Some("chartId=c1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "{\"data\":{\"accounts\":[],\"chartId\":\"c1\"}}");
        let (status, body) = body_text(
            state
                .finance_reporting_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            "{\"context\":{\"companyId\":\"company-1\",\"permissions\":[\"finance.read\",\"finance.write\"],\"role\":\"accountant\",\"userId\":\"user-1\"},\"data\":{\"chartId\":\"\",\"packages\":[]}}"
        );
    }

    #[tokio::test]
    async fn reporting_context_is_fail_closed() {
        let no_read = fake_backend_state(FakeBackend {
            error: None,
            context: Some(serde_json::json!({
                "companyId": "company-1",
                "role": "accountant",
                "userId": "user-1",
                "permissions": ["finance.write"],
            })),
            reporting_data: None,
        });
        let (status, body) = body_text(
            no_read
                .finance_reporting_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("FINANCE_PERMISSION_REQUIRED"), "{body}");

        let blank_permission = fake_backend_state(FakeBackend {
            error: None,
            context: Some(serde_json::json!({
                "companyId": "company-1",
                "role": "accountant",
                "userId": "user-1",
                "permissions": ["finance.read", ""],
            })),
            reporting_data: None,
        });
        let (status, body) = body_text(
            blank_permission
                .finance_reporting_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("FINANCE_COMPANY_WORKSPACE_CONTEXT_INVALID"), "{body}");

        let foreign_row = fake_backend_state(FakeBackend {
            error: None,
            context: None,
            reporting_data: Some(serde_json::json!({
                "packages": [{"id": "pkg-1", "company_id": "company-2"}],
                "closings": [],
                "accounts": [],
            })),
        });
        let (status, body) = body_text(
            foreign_row
                .finance_reporting_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("FINANCE_COMPANY_WORKSPACE_CONTEXT_INVALID"), "{body}");
    }

    #[tokio::test]
    async fn detail_and_asset_success() {
        let state = fake_state(None);
        let (status, body) = body_text(
            state
                .finance_budget_actuals(&headers(), "acme", "b1".to_owned(), None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "{\"data\":{\"id\":\"b1\",\"lines\":[]}}");
        let (status, body) =
            body_text(state.finance_asset_page(&headers(), "acme", None).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "{\"data\":[{\"id\":\"asset-1\"}]}");
        let (status, body) = body_text(
            state
                .finance_asset_detail(&headers(), "acme", "a1".to_owned(), None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "{\"data\":{\"asset\":{\"id\":\"a1\"}}}");
    }

    #[tokio::test]
    async fn backend_error_and_bad_query_pins() {
        let state = fake_state(Some((
            FailureKind::NotFound,
            "CHART_NOT_FOUND",
            "Company ledger not found.",
        )));
        let (status, body) = body_text(
            state
                .finance_reporting_workspace(&headers(), "acme", Some("chartId=c1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"CHART_NOT_FOUND\",\"message\":\"Company ledger not found.\"}}"
        );
        let (status, body) = body_text(
            state
                .finance_asset_detail(&headers(), "acme", "a1".to_owned(), Some("x=1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("FINANCE_COMPANY_WORKSPACE_QUERY_INVALID"));
    }
}
