//! Owner-local HTTP ingress for the native Finance tax workspace reads.
//!
//! Canonical public successors of the TS catch-all GET arms
//! `tax-identities`, `withholding`, `thai-documents/{id}`, `tax-register`,
//! `tax-entries/{id}`, `vat-corrections/{id}` and `vat-packages/{id}`.
//! Transport facts only: registered Host/Holding target, exact origin,
//! the path id and the workspace query selectors (`paymentId` for
//! withholding; `chartId`/`filingMonth` for the tax register; no selector
//! elsewhere). The Account session, `finance.read` permission, the
//! purchased-read gates, Company scope and the serializable owner unit
//! (including `lock_finance_tax_workspace_sources` and the
//! `read_finance_tax_*` readers in `finance_tax_workspace`, plus the
//! Files-owned signature workspace for tax identities) remain
//! composition responsibilities supplied through the backend trait; the
//! router never mints a session, actor, Company scope or permission.
//! The composition backend runs the owner read on the Holding unit and
//! returns its workspace object as the route's `data`.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

use super::finance_tax_workspace::valid_month;

pub type FinanceTaxWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceTaxWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter. Each
/// method resolves the full selected WorkContext (including
/// `finance.read`, the applicable purchased-read gate and, for the
/// company-tax arms, Company scope), locks the workspace sources and
/// runs the matching `read_finance_tax_*` reader on that unit. The
/// returned object is the route's `data` payload.
pub trait FinanceTaxWorkspaceHttpBackend: Send + Sync {
    fn finance_tax_identity_workspace<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
    fn finance_withholding_workspace<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
        payment_id: Option<String>,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
    fn finance_thai_document_detail<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
    fn finance_tax_register_workspace<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
        chart_id: Option<String>,
        filing_month: Option<String>,
        current_month: String,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
    fn finance_tax_entry_detail<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
    fn finance_vat_correction_detail<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
    fn finance_vat_package_detail<'a>(
        &'a self,
        request: FinanceTaxWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceTaxWorkspaceHttpFuture<'a, Value>;
}

pub struct FinanceTaxWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceTaxWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceTaxWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceTaxWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceTaxWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceTaxWorkspaceHttpTarget,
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
        "FINANCE_TAX_WORKSPACE_QUERY_INVALID",
        "Use a valid Finance tax workspace query.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceTaxWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceTaxWorkspaceOriginPolicy::NonProduction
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

/// The withholding selector: at most one `paymentId`, nothing else. An
/// empty value reads as absent, matching the TS falsy `paymentId` gate.
fn parse_withholding_query(raw: Option<&str>) -> Result<Option<String>, BusinessError> {
    let raw = raw.filter(|value| !value.is_empty());
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut payment_id: Option<String> = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        if key != "paymentId" || payment_id.is_some() {
            return Err(query_invalid());
        }
        payment_id = Some(decode_component(value)?);
    }
    Ok(payment_id.filter(|value| !value.is_empty()))
}

/// The tax-register selectors: at most one `chartId` (an explicit empty
/// chart stays empty, matching the TS `??` default) and at most one
/// valid `filingMonth`; nothing else.
fn parse_register_query(
    raw: Option<&str>,
) -> Result<(Option<String>, Option<String>), BusinessError> {
    let raw = raw.filter(|value| !value.is_empty());
    let Some(raw) = raw else {
        return Ok((None, None));
    };
    let mut chart_id: Option<String> = None;
    let mut filing_month: Option<String> = None;
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        let slot = match key {
            "chartId" => &mut chart_id,
            "filingMonth" => &mut filing_month,
            _ => return Err(query_invalid()),
        };
        if slot.is_some() {
            return Err(query_invalid());
        }
        *slot = Some(decode_component(value)?);
    }
    if filing_month
        .as_deref()
        .is_some_and(|value| !valid_month(value))
    {
        return Err(query_invalid());
    }
    Ok((chart_id, filing_month))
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

/// The current UTC `YYYY-MM`, the TS `new Date(now)` filing-month default.
fn current_month() -> String {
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
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}")
}

impl FinanceTaxWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceTaxWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceTaxWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceTaxWorkspaceHttpTarget>,
        policy: FinanceTaxWorkspaceOriginPolicy,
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
                    "FINANCE_TAX_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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

    /// Exact `GET tax-identities` handler used by the Router and tests.
    pub async fn finance_tax_identity_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.identity_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn identity_inner(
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
            .finance_tax_identity_workspace(FinanceTaxWorkspaceHttpRequest {
                host: parsed.host,
                holding_slug: &parsed.target.holding_slug,
                headers,
            })
            .await
    }

    /// Exact `GET withholding` handler used by the Router and tests.
    pub async fn finance_withholding_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .withholding_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn withholding_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let payment_id = parse_withholding_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_withholding_workspace(
                FinanceTaxWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                payment_id,
            )
            .await
    }

    /// Exact `GET thai-documents/{id}` handler used by the Router and tests.
    pub async fn finance_thai_document_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .thai_detail_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn thai_detail_inner(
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
            .finance_thai_document_detail(
                FinanceTaxWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                id,
            )
            .await
    }

    /// Exact `GET tax-register` handler used by the Router and tests.
    pub async fn finance_tax_register_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.register_inner(headers, holding_slug, query_raw).await {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn register_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        let (chart_id, filing_month) = parse_register_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_tax_register_workspace(
                FinanceTaxWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                chart_id,
                filing_month,
                current_month(),
            )
            .await
    }

    /// Exact `GET tax-entries/{id}` handler used by the Router and tests.
    pub async fn finance_tax_entry_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .entry_detail_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn entry_detail_inner(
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
            .finance_tax_entry_detail(
                FinanceTaxWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                id,
            )
            .await
    }

    /// Exact `GET vat-corrections/{id}` handler used by the Router and tests.
    pub async fn finance_vat_correction_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .correction_detail_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn correction_detail_inner(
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
            .finance_vat_correction_detail(
                FinanceTaxWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                id,
            )
            .await
    }

    /// Exact `GET vat-packages/{id}` handler used by the Router and tests.
    pub async fn finance_vat_package_detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .package_detail_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn package_detail_inner(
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
            .finance_vat_package_detail(
                FinanceTaxWorkspaceHttpRequest {
                    host: parsed.host,
                    holding_slug: &parsed.target.holding_slug,
                    headers,
                },
                id,
            )
            .await
    }
}

async fn tax_identity_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_tax_identity_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn withholding_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_withholding_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn thai_document_detail_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_thai_document_detail(&parts.headers, &slug, id, parts.uri.query())
        .await
}

async fn tax_register_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_tax_register_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn tax_entry_detail_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_tax_entry_detail(&parts.headers, &slug, id, parts.uri.query())
        .await
}

async fn vat_correction_detail_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_vat_correction_detail(&parts.headers, &slug, id, parts.uri.query())
        .await
}

async fn vat_package_detail_handler(
    State(state): State<Arc<FinanceTaxWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_vat_package_detail(&parts.headers, &slug, id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_tax_workspace_http_router(
    targets: Vec<FinanceTaxWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_tax_workspace_http_router_with_origin_policy(
        targets,
        FinanceTaxWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_tax_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceTaxWorkspaceHttpTarget>,
    policy: FinanceTaxWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceTaxWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-identities",
            get(tax_identity_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding",
            get(withholding_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/thai-documents/{id}",
            get(thai_document_detail_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-register",
            get(tax_register_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-entries/{id}",
            get(tax_entry_detail_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/vat-corrections/{id}",
            get(vat_correction_detail_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/vat-packages/{id}",
            get(vat_package_detail_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FinanceTaxWorkspaceHttpBackend for FakeBackend {
        fn finance_tax_identity_workspace<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async {
                    Ok(serde_json::json!({
                        "identities": [{"id": "tax-identity-1", "status": "approved"}],
                        "parties": [],
                        "signatures": [],
                        "rulePack": {"version": "TH-WHT-2026-10-03-r1"},
                    }))
                }),
            }
        }

        fn finance_withholding_workspace<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
            payment_id: Option<String>,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(serde_json::json!({
                        "payment": payment_id,
                        "invoices": [],
                    }))
                }),
            }
        }

        fn finance_thai_document_detail<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(serde_json::json!({"document": {"id": id}, "snapshot": {}}))
                }),
            }
        }

        fn finance_tax_register_workspace<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
            chart_id: Option<String>,
            filing_month: Option<String>,
            _current_month: String,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(serde_json::json!({
                        "chartId": chart_id,
                        "filingMonth": filing_month,
                    }))
                }),
            }
        }

        fn finance_tax_entry_detail<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(serde_json::json!({"entry": {"id": id}})) }),
            }
        }

        fn finance_vat_correction_detail<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move {
                    Ok(serde_json::json!({"correction": {"id": id}, "entries": []}))
                }),
            }
        }

        fn finance_vat_package_detail<'a>(
            &'a self,
            _request: FinanceTaxWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceTaxWorkspaceHttpFuture<'a, Value> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    Box::pin(
                        async move { Ok(serde_json::json!({"package": {"id": id}, "events": []})) },
                    )
                }
            }
        }
    }

    fn fake_target(backend: FakeBackend) -> FinanceTaxWorkspaceHttpTarget {
        FinanceTaxWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceTaxWorkspaceHttpState {
        FinanceTaxWorkspaceHttpState::new(vec![fake_target(backend)]).unwrap()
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
    fn query_parsers_pin_empty_withholding_and_register_shapes() {
        assert!(parse_empty_query(None).is_ok());
        assert!(parse_empty_query(Some("")).is_ok());
        assert_eq!(
            parse_empty_query(Some("bogus=1")).unwrap_err().code,
            "FINANCE_TAX_WORKSPACE_QUERY_INVALID"
        );

        assert_eq!(parse_withholding_query(None).unwrap(), None);
        assert_eq!(parse_withholding_query(Some("")).unwrap(), None);
        assert_eq!(
            parse_withholding_query(Some("paymentId=pay-1")).unwrap(),
            Some("pay-1".to_owned())
        );
        assert_eq!(parse_withholding_query(Some("paymentId=")).unwrap(), None);
        for raw in ["paymentId=a&paymentId=b", "chartId=c-1", "paymentId"] {
            assert_eq!(
                parse_withholding_query(Some(raw)).unwrap_err().code,
                "FINANCE_TAX_WORKSPACE_QUERY_INVALID",
                "{raw}"
            );
        }

        assert_eq!(parse_register_query(None).unwrap(), (None, None));
        assert_eq!(
            parse_register_query(Some("chartId=chart-1&filingMonth=2026-02")).unwrap(),
            (Some("chart-1".to_owned()), Some("2026-02".to_owned()))
        );
        assert_eq!(
            parse_register_query(Some("chartId=")).unwrap(),
            (Some(String::new()), None)
        );
        for raw in [
            "filingMonth=",
            "filingMonth=2026-13",
            "filingMonth=2026-02&filingMonth=2026-03",
            "bogus=1",
        ] {
            assert_eq!(
                parse_register_query(Some(raw)).unwrap_err().code,
                "FINANCE_TAX_WORKSPACE_QUERY_INVALID",
                "{raw}"
            );
        }
        assert!(valid_month(&current_month()));
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        let backend = || FakeBackend { error: None };
        assert!(FinanceTaxWorkspaceHttpState::new(vec![fake_target(backend())]).is_ok());
        let duplicate = match FinanceTaxWorkspaceHttpState::new(vec![
            fake_target(backend()),
            fake_target(backend()),
        ]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_TAX_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = fake_target(backend());
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceTaxWorkspaceHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_TAX_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[test]
    fn router_constructs() {
        assert!(
            finance_tax_workspace_http_router(vec![fake_target(FakeBackend { error: None })])
                .is_ok()
        );
    }

    #[tokio::test]
    async fn identity_success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend { error: None });
        let (status, headers, body) = body_text(
            state
                .finance_tax_identity_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"identities":[{"id":"tax-identity-1","status":"approved"}],"parties":[],"rulePack":{"version":"TH-WHT-2026-10-03-r1"},"signatures":[]}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn detail_and_selector_routes_pin_success_bodies() {
        let state = fake_state(FakeBackend { error: None });
        let (status, _, body) = body_text(
            state
                .finance_thai_document_detail(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    "doc-1".to_owned(),
                    None,
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"document":{"id":"doc-1"},"snapshot":{}}}"#
        );

        let (status, _, body) = body_text(
            state
                .finance_withholding_workspace(
                    &headers(GOOD_HOST, None),
                    "acme",
                    Some("paymentId=pay-1"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"data":{"invoices":[],"payment":"pay-1"}}"#);

        let (status, _, body) = body_text(
            state
                .finance_tax_register_workspace(
                    &headers(GOOD_HOST, None),
                    "acme",
                    Some("chartId=chart-1&filingMonth=2026-02"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"chartId":"chart-1","filingMonth":"2026-02"}}"#
        );
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend { error: None });
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let query_invalid = r#"{"error":{"code":"FINANCE_TAX_WORKSPACE_QUERY_INVALID","message":"Use a valid Finance tax workspace query."}}"#;
        let origin_forbidden =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;

        let (status, _, body) = body_text(
            state
                .finance_tax_identity_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "other", None)
                .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, not_found));

        let (status, _, body) = body_text(
            state
                .finance_tax_identity_workspace(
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
                .finance_tax_entry_detail(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    "entry-1".to_owned(),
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
                .finance_withholding_workspace(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("paymentId=a&paymentId=b"),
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
                .finance_tax_register_workspace(
                    &headers(GOOD_HOST, GOOD_ORIGIN),
                    "acme",
                    Some("filingMonth=2026-13"),
                )
                .await,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, query_invalid)
        );
    }
}
