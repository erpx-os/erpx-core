//! Owner-local HTTP ingress for the native Finance operations
//! workspace reads.
//!
//! Canonical public successors of the TS catch-all GET arms
//! `bank-match-groups`, `collection-cases`, `cash-forecast` and
//! `consolidation-runs`. Transport facts only: registered
//! Host/Holding target, exact origin and the workspace query
//! selectors (the three bank-match cursors plus `chart`/`q`/
//! `cashQuery`; `asOf` plus the invoice/case cursors and `q` for
//! collections; `chartId`/`asOf` for the forecast; no selector for
//! consolidation). The Account session, `finance.read` permission,
//! the purchased-read gates, Holding scope and the serializable
//! owner unit (including `lock_finance_ops_workspace_sources` and
//! the `read_finance_*` readers in `finance_ops_workspace`) remain
//! composition responsibilities supplied through the backend trait;
//! the router never mints a session, actor, Company scope or
//! permission. The composition backend runs the owner read on the
//! Holding unit and returns its workspace object as the route's
//! `data`, together with the authorized read context built from
//! the current work context (authenticated company, effective
//! role and held permissions) as the route's `context`. The
//! router validates that context fail-closed and never grants a
//! permission itself.
#[cfg(test)]
use erpx_platform_runtime_server::public::http_support::to_bytes;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceOpsWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceOpsWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceOpsWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. Each
/// method resolves the full selected WorkContext (including
/// `finance.read` and the applicable purchased-read gate, plus
/// Holding scope for consolidation), locks the workspace sources
/// and runs the matching reader on that unit. The returned data is
/// the route's `data` payload and the returned context is the
/// route's `context` envelope, built by composition from that same
/// authorized work context.
pub struct BankMatchWorkspaceQuery {
    pub bank_cursor: Option<String>,
    pub cash_cursor: Option<String>,
    pub group_cursor: Option<String>,
    pub chart: String,
    pub q: String,
    pub cash_query: String,
}

pub trait FinanceOpsWorkspaceHttpBackend: Send + Sync {
    fn finance_bank_match_workspace<'a>(
        &'a self,
        request: FinanceOpsWorkspaceHttpRequest<'a>,
        query: BankMatchWorkspaceQuery,
    ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse>;
    fn finance_collection_workspace<'a>(
        &'a self,
        request: FinanceOpsWorkspaceHttpRequest<'a>,
        as_of: Option<String>,
        today: String,
        invoice_cursor: Option<String>,
        case_cursor: Option<String>,
        q: Option<String>,
    ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse>;
    fn finance_cash_forecast<'a>(
        &'a self,
        request: FinanceOpsWorkspaceHttpRequest<'a>,
        chart_id: String,
        as_of: Option<String>,
        today: String,
    ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse>;
    fn finance_consolidation_workspace<'a>(
        &'a self,
        request: FinanceOpsWorkspaceHttpRequest<'a>,
    ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse>;
}

pub struct FinanceOpsWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceOpsWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceOpsWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceOpsWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceOpsWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceOpsWorkspaceHttpTarget,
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
        "FINANCE_OPS_WORKSPACE_QUERY_INVALID",
        "Use a valid Finance operations workspace query.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceOpsWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceOpsWorkspaceOriginPolicy::NonProduction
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
            b'a'..=b'f' => Ok(byte - b'A' + 10),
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

/// Strict selector parsing shared by the three picker routes: every
/// pair must name an allowed key exactly once; values are
/// percent-decoded and kept verbatim (an explicit empty value stays
/// empty, matching the TS `??` defaults).
fn parse_selectors<'a>(
    raw: Option<&str>,
    allowed: &[&'a str],
) -> Result<BTreeMap<&'a str, String>, BusinessError> {
    let mut out = BTreeMap::new();
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(out);
    };
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        let key = allowed
            .iter()
            .find(|candidate| **candidate == key)
            .copied()
            .ok_or_else(query_invalid)?;
        if out.insert(key, decode_component(value)?).is_some() {
            return Err(query_invalid());
        }
    }
    Ok(out)
}

#[derive(Debug)]
struct BankQuery {
    bank_cursor: Option<String>,
    cash_cursor: Option<String>,
    group_cursor: Option<String>,
    chart: String,
    q: String,
    cash_query: String,
}

fn parse_bank_query(raw: Option<&str>) -> Result<BankQuery, BusinessError> {
    let selectors = parse_selectors(
        raw,
        &[
            "bankCursor",
            "cashCursor",
            "groupCursor",
            "chart",
            "q",
            "cashQuery",
        ],
    )?;
    let take = |key: &str| selectors.get(key).cloned();
    Ok(BankQuery {
        bank_cursor: take("bankCursor"),
        cash_cursor: take("cashCursor"),
        group_cursor: take("groupCursor"),
        chart: take("chart").unwrap_or_default(),
        q: take("q").unwrap_or_default(),
        cash_query: take("cashQuery").unwrap_or_default(),
    })
}

#[derive(Debug)]
struct CollectionQuery {
    as_of: Option<String>,
    invoice_cursor: Option<String>,
    case_cursor: Option<String>,
    q: Option<String>,
}

fn parse_collection_query(raw: Option<&str>) -> Result<CollectionQuery, BusinessError> {
    let selectors = parse_selectors(raw, &["asOf", "invoiceCursor", "caseCursor", "q"])?;
    Ok(CollectionQuery {
        as_of: selectors.get("asOf").cloned(),
        invoice_cursor: selectors.get("invoiceCursor").cloned(),
        case_cursor: selectors.get("caseCursor").cloned(),
        q: selectors.get("q").cloned(),
    })
}

fn parse_forecast_query(raw: Option<&str>) -> Result<(String, Option<String>), BusinessError> {
    let selectors = parse_selectors(raw, &["chartId", "asOf"])?;
    Ok((
        selectors.get("chartId").cloned().unwrap_or_default(),
        selectors.get("asOf").cloned(),
    ))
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
        "FINANCE_OPS_WORKSPACE_CONTEXT_INVALID",
        "The Finance operations workspace context is unavailable.",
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
    for key in ["companyId", "role"] {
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

fn envelope(response: FinanceOpsWorkspaceHttpResponse) -> Result<Value, BusinessError> {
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

/// The current UTC `YYYY-MM-DD`, the TS `new Date()` as-of default.
fn current_date() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| (elapsed.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    // Civil-from-days (Howard Hinnant's algorithm), proleptic Gregorian.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

impl FinanceOpsWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceOpsWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceOpsWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceOpsWorkspaceHttpTarget>,
        policy: FinanceOpsWorkspaceOriginPolicy,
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
                    "FINANCE_OPS_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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

    /// Exact `GET bank-match-groups` handler used by the Router and tests.
    pub async fn finance_bank_match_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.bank_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(data),
            Err(error) => error_response(error),
        }
    }

    async fn bank_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let query = parse_bank_query(query_raw)?;
        let response = parsed
            .target
            .backend
            .finance_bank_match_workspace(
                FinanceOpsWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                BankMatchWorkspaceQuery {
                    bank_cursor: query.bank_cursor,
                    cash_cursor: query.cash_cursor,
                    group_cursor: query.group_cursor,
                    chart: query.chart,
                    q: query.q,
                    cash_query: query.cash_query,
                },
            )
            .await?;
        envelope(response)
    }

    /// Exact `GET collection-cases` handler used by the Router and tests.
    pub async fn finance_collection_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .collection_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(data),
            Err(error) => error_response(error),
        }
    }

    async fn collection_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let query = parse_collection_query(query_raw)?;
        let response = parsed
            .target
            .backend
            .finance_collection_workspace(
                FinanceOpsWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                query.as_of,
                current_date(),
                query.invoice_cursor,
                query.case_cursor,
                query.q,
            )
            .await?;
        envelope(response)
    }

    /// Exact `GET cash-forecast` handler used by the Router and tests.
    pub async fn finance_cash_forecast(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.forecast_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(data),
            Err(error) => error_response(error),
        }
    }

    async fn forecast_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let (chart_id, as_of) = parse_forecast_query(query_raw)?;
        let response = parsed
            .target
            .backend
            .finance_cash_forecast(
                FinanceOpsWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                chart_id,
                as_of,
                current_date(),
            )
            .await?;
        envelope(response)
    }

    /// Exact `GET consolidation-runs` handler used by the Router and tests.
    pub async fn finance_consolidation_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .consolidation_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(data),
            Err(error) => error_response(error),
        }
    }

    async fn consolidation_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        let response = parsed
            .target
            .backend
            .finance_consolidation_workspace(FinanceOpsWorkspaceHttpRequest {
                host: parsed.host,
                holding_slug: &parsed.target.holding_slug,
                headers,
            })
            .await?;
        envelope(response)
    }
}

async fn bank_match_handler(
    State(state): State<Arc<FinanceOpsWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_bank_match_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn collection_handler(
    State(state): State<Arc<FinanceOpsWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_collection_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn cash_forecast_handler(
    State(state): State<Arc<FinanceOpsWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_cash_forecast(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn consolidation_handler(
    State(state): State<Arc<FinanceOpsWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_consolidation_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_ops_workspace_http_router(
    targets: Vec<FinanceOpsWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_ops_workspace_http_router_with_origin_policy(
        targets,
        FinanceOpsWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_ops_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceOpsWorkspaceHttpTarget>,
    policy: FinanceOpsWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceOpsWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/bank-match-groups",
            get(bank_match_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/collection-cases",
            get(collection_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/cash-forecast",
            get(cash_forecast_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/consolidation-runs",
            get(consolidation_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
        context: Option<Value>,
    }

    fn fake_authorized_context() -> Value {
        serde_json::json!({
            "companyId": "company-1",
            "role": "accountant",
            "userId": "user-1",
            "permissions": ["finance.read", "finance.write", "finance.approve"],
        })
    }

    impl FakeBackend {
        fn context(&self) -> Value {
            self.context.clone().unwrap_or_else(fake_authorized_context)
        }
    }

    impl FinanceOpsWorkspaceHttpBackend for FakeBackend {
        fn finance_bank_match_workspace<'a>(
            &'a self,
            _request: FinanceOpsWorkspaceHttpRequest<'a>,
            query: BankMatchWorkspaceQuery,
        ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse> {
            let context = self.context();
            let BankMatchWorkspaceQuery {
                bank_cursor,
                cash_cursor,
                group_cursor,
                chart,
                q,
                cash_query,
            } = query;
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(FinanceOpsWorkspaceHttpResponse {
                        data: serde_json::json!({
                            "bankCursor": bank_cursor,
                            "cashCursor": cash_cursor,
                            "groupCursor": group_cursor,
                            "chart": chart,
                            "q": q,
                            "cashQuery": cash_query,
                        }),
                        context,
                    })
                }),
            }
        }

        fn finance_collection_workspace<'a>(
            &'a self,
            _request: FinanceOpsWorkspaceHttpRequest<'a>,
            as_of: Option<String>,
            today: String,
            invoice_cursor: Option<String>,
            case_cursor: Option<String>,
            q: Option<String>,
        ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse> {
            let context = self.context();
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(FinanceOpsWorkspaceHttpResponse {
                        data: serde_json::json!({
                            "asOf": as_of,
                            "today": today,
                            "invoiceCursor": invoice_cursor,
                            "caseCursor": case_cursor,
                            "q": q,
                        }),
                        context,
                    })
                }),
            }
        }

        fn finance_cash_forecast<'a>(
            &'a self,
            _request: FinanceOpsWorkspaceHttpRequest<'a>,
            chart_id: String,
            as_of: Option<String>,
            today: String,
        ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse> {
            let context = self.context();
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(FinanceOpsWorkspaceHttpResponse {
                        data: serde_json::json!({
                            "chartId": chart_id,
                            "asOf": as_of,
                            "today": today,
                        }),
                        context,
                    })
                }),
            }
        }

        fn finance_consolidation_workspace<'a>(
            &'a self,
            _request: FinanceOpsWorkspaceHttpRequest<'a>,
        ) -> FinanceOpsWorkspaceHttpFuture<'a, FinanceOpsWorkspaceHttpResponse> {
            let context = self.context();
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(FinanceOpsWorkspaceHttpResponse {
                        data: serde_json::json!({"runs": [], "accounts": [], "canWrite": true, "canApprove": false}),
                        context,
                    })
                }),
            }
        }
    }

    fn fake_target(backend: FakeBackend) -> FinanceOpsWorkspaceHttpTarget {
        FinanceOpsWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceOpsWorkspaceHttpState {
        FinanceOpsWorkspaceHttpState::new(vec![fake_target(backend)]).unwrap()
    }

    fn fake_backend() -> FakeBackend {
        FakeBackend {
            error: None,
            context: None,
        }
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
    const INVALID: &str = "FINANCE_OPS_WORKSPACE_QUERY_INVALID";

    #[test]
    fn query_parsers_pin_picker_shapes() {
        let bank = parse_bank_query(None).unwrap();
        assert_eq!(
            (bank.bank_cursor, bank.cash_cursor, bank.group_cursor),
            (None, None, None)
        );
        assert_eq!(
            (
                bank.chart.as_str(),
                bank.q.as_str(),
                bank.cash_query.as_str()
            ),
            ("", "", "")
        );
        let bank = parse_bank_query(Some(
            "chart=c-1&q=rent&bankCursor=b1&cashCursor=c1&groupCursor=g1&cashQuery=sales",
        ))
        .unwrap();
        assert_eq!(bank.chart, "c-1");
        assert_eq!(bank.bank_cursor.as_deref(), Some("b1"));
        assert_eq!(bank.cash_query, "sales");
        for raw in ["chart=a&chart=b", "bogus=1", "q"] {
            assert_eq!(
                parse_bank_query(Some(raw)).unwrap_err().code,
                INVALID,
                "{raw}"
            );
        }

        let collection = parse_collection_query(Some("asOf=2026-01-01&q=acme")).unwrap();
        assert_eq!(collection.as_of.as_deref(), Some("2026-01-01"));
        assert_eq!(collection.q.as_deref(), Some("acme"));
        assert_eq!(collection.invoice_cursor, None);
        for raw in ["asOf=2026-01-01&asOf=2026-01-02", "chartId=c-1"] {
            assert_eq!(
                parse_collection_query(Some(raw)).unwrap_err().code,
                INVALID,
                "{raw}"
            );
        }

        assert_eq!(parse_forecast_query(None).unwrap(), (String::new(), None));
        assert_eq!(
            parse_forecast_query(Some("chartId=&asOf=2026-01-01")).unwrap(),
            (String::new(), Some("2026-01-01".to_owned()))
        );
        assert_eq!(
            parse_forecast_query(Some("chartId=c-1&chartId=c-2"))
                .unwrap_err()
                .code,
            INVALID
        );

        assert!(parse_empty_query(Some("")).is_ok());
        assert_eq!(parse_empty_query(Some("x=1")).unwrap_err().code, INVALID);
        let today = current_date();
        assert_eq!(today.len(), 10, "{today}");
        assert_eq!(&today[4..5], "-");
        assert_eq!(&today[7..8], "-");
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        let backend = fake_backend;
        assert!(FinanceOpsWorkspaceHttpState::new(vec![fake_target(backend())]).is_ok());
        let duplicate = match FinanceOpsWorkspaceHttpState::new(vec![
            fake_target(backend()),
            fake_target(backend()),
        ]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_OPS_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = fake_target(backend());
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceOpsWorkspaceHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_OPS_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[test]
    fn router_constructs() {
        assert!(
            finance_ops_workspace_http_router(vec![fake_target(fake_backend())])
                .is_ok()
        );
    }

    #[tokio::test]
    async fn picker_routes_pin_success_bodies() {
        let state = fake_state(fake_backend());

        let (status, hdrs, body) = body_text(
            state
                .finance_bank_match_workspace(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("chart=c-1&q=rent"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let envelope: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            envelope["data"],
            serde_json::json!({"bankCursor":null,"cashCursor":null,"cashQuery":"","chart":"c-1","groupCursor":null,"q":"rent"})
        );
        assert_eq!(envelope["context"], fake_authorized_context());
        assert_eq!(hdrs[header::CACHE_CONTROL], "private, no-store");

        let (status, _, body) = body_text(
            state
                .finance_collection_workspace(
                    &headers(GOOD_HOST, None),
                    "acme",
                    Some("asOf=2026-01-01&q=acme"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let data: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(data["data"]["asOf"], "2026-01-01");
        assert_eq!(data["data"]["q"], "acme");
        assert_eq!(data["data"]["invoiceCursor"], Value::Null);
        assert_eq!(data["context"], fake_authorized_context());
        assert!(data["data"]["today"].as_str().unwrap().chars().count() == 10);

        let (status, _, body) = body_text(
            state
                .finance_cash_forecast(&headers(GOOD_HOST, None), "acme", Some("chartId=c-1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let data: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(data["data"]["chartId"], "c-1");
        assert_eq!(data["data"]["asOf"], Value::Null);
        assert_eq!(data["context"], fake_authorized_context());

        let (status, _, body) = body_text(
            state
                .finance_consolidation_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let envelope: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            envelope["data"],
            serde_json::json!({"accounts":[],"canApprove":false,"canWrite":true,"runs":[]})
        );
        assert_eq!(envelope["context"], fake_authorized_context());
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(fake_backend());
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let query_invalid = r#"{"error":{"code":"FINANCE_OPS_WORKSPACE_QUERY_INVALID","message":"Use a valid Finance operations workspace query."}}"#;
        let origin_forbidden =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;

        let (status, _, body) = body_text(
            state
                .finance_consolidation_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "other", None)
                .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, not_found));

        let (status, _, body) = body_text(
            state
                .finance_bank_match_workspace(
                    &headers(GOOD_HOST, Some("https://other.example.com")),
                    "acme",
                    None,
                )
                .await,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::FORBIDDEN, origin_forbidden)
        );

        let (status, _, body) = body_text(
            state
                .finance_consolidation_workspace(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("bogus=1"),
                )
                .await,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, query_invalid)
        );

        let (status, _, body) = body_text(
            state
                .finance_collection_workspace(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("q=a&q=b"),
                )
                .await,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, query_invalid)
        );
    }

    #[tokio::test]
    async fn authorized_context_scope_passes_through_and_denial_fails_closed() {
        let scoped = serde_json::json!({
            "companyId": "company-9",
            "role": "treasurer",
            "userId": "user-9",
            "permissions": ["finance.read"],
        });
        let state = fake_state(FakeBackend {
            error: None,
            context: Some(scoped.clone()),
        });
        let (status, _, body) = body_text(
            state
                .finance_bank_match_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let envelope: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(envelope["context"], scoped);
        let permissions = envelope["context"]["permissions"].as_array().unwrap();
        assert_eq!(permissions.len(), 1);
        assert_eq!(permissions[0].as_str(), Some("finance.read"));

        let denied = r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#;
        let state = fake_state(FakeBackend {
            error: Some((
                FailureKind::Forbidden,
                "FINANCE_PERMISSION_REQUIRED",
                "Finance read permission is required.",
            )),
            context: None,
        });
        let (status, _, body) = body_text(
            state
                .finance_bank_match_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));

        let state = fake_state(FakeBackend {
            error: None,
            context: Some(serde_json::json!({
                "companyId": "company-9",
                "role": "treasurer",
                "permissions": ["finance.write"],
            })),
        });
        let (status, _, body) = body_text(
            state
                .finance_bank_match_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));
        assert!(!body.contains("\"data\""));

        let invalid = r#"{"error":{"code":"FINANCE_OPS_WORKSPACE_CONTEXT_INVALID","message":"The Finance operations workspace context is unavailable."}}"#;
        for context in [
            serde_json::json!({"role": "treasurer", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "permissions": "finance.read"}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "permissions": [7]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer"}),
        ] {
            let state = fake_state(FakeBackend {
                error: None,
                context: Some(context),
            });
            let (status, _, body) = body_text(
                state
                    .finance_collection_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::SERVICE_UNAVAILABLE, invalid)
            );
            assert!(!body.contains("\"data\""));
        }
    }
}
