//! Native CRM sales-projection GET ingress.
//!
//! Transport facts only: a registered Host/Holding target, the bounded
//! queries (`company`, optional `branch`/`department`, the
//! comma-joined `customers` list for counts and the single `customer`
//! for open opportunities), the exact browser Origin and
//! business-error mapping. Current Account session resolution,
//! selected Company scope, current authority, `sales.crm`
//! purchase-enforcement facts and the serializable owner unit remain
//! composition responsibilities behind
//! [`SalesProjectionHttpBackend`]. The router never mints an actor,
//! reads a database, plans SQL for a caller to execute, or falls back
//! to TypeScript: an unregistered target, an invalid query or an
//! invalid reply fails closed.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

// The wire carries the percent-encoded joined customer list, so the
// bounded raw query is larger than the calendar one; every parameter
// value is still individually length-checked.
const QUERY_LIMIT: usize = 32 * 1024;
const ID_LIMIT: usize = 200;
const CUSTOMERS_LIMIT: usize = 8_192;
const CUSTOMERS_COUNT_LIMIT: usize = 1_024;

pub type SalesProjectionHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Bounded opportunity-counts facts carried from the wire. Absent
/// `branch`/`department` parameters stay `None` and bind SQL NULL.
#[derive(Clone, Debug, PartialEq)]
pub struct SalesOpportunityCountsQuery {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub customer_ids: String,
}

/// Bounded open-opportunities facts carried from the wire.
#[derive(Clone, Debug, PartialEq)]
pub struct SalesOpenOpportunitiesQuery {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub customer_id: String,
}

/// Bounded counts read facts carried from the wire.
pub struct SalesOpportunityCountsReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub facts: &'a SalesOpportunityCountsQuery,
}

/// Bounded open-opportunities read facts carried from the wire.
pub struct SalesOpenOpportunitiesReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub facts: &'a SalesOpenOpportunitiesQuery,
}

/// Owner read data plus the validated current context. Composition
/// supplies `context`; the router never mints it.
#[derive(Clone, Debug)]
pub struct SalesProjectionHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl SalesProjectionHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, authority, purchase facts
/// and serializable owner-unit adapter. The router never reads a
/// database or plans SQL.
pub trait SalesProjectionHttpBackend: Send + Sync {
    fn opportunity_counts<'a>(
        &'a self,
        request: SalesOpportunityCountsReadRequest<'a>,
    ) -> SalesProjectionHttpFuture<'a, SalesProjectionHttpResponse>;

    fn open_opportunities<'a>(
        &'a self,
        request: SalesOpenOpportunitiesReadRequest<'a>,
    ) -> SalesProjectionHttpFuture<'a, SalesProjectionHttpResponse>;
}

pub struct SalesProjectionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn SalesProjectionHttpBackend>,
}

struct SalesProjectionHttpState {
    targets: BTreeMap<(String, String), SalesProjectionHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_SALES_PROJECTION_REQUEST_INVALID",
        "Use one bounded CRM sales-projection read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_SALES_PROJECTION_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= ID_LIMIT
        && !value.chars().any(char::is_control)
}

fn valid_text(value: &str, limit: usize) -> bool {
    value.encode_utf16().count() <= limit && !value.chars().any(char::is_control)
}

fn valid_customers(value: &str) -> bool {
    if value.is_empty() || !valid_text(value, CUSTOMERS_LIMIT) {
        return false;
    }
    let ids: Vec<&str> = value.split(',').collect();
    ids.len() <= CUSTOMERS_COUNT_LIMIT && ids.iter().all(|id| valid_identifier(id))
}

fn status(kind: FailureKind) -> StatusCode {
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
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: serde_json::Value) -> Response {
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

fn target<'a>(
    state: &'a SalesProjectionHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SalesProjectionHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

/// Parse the shared scope facts plus the per-route customer facts.
/// `customers` carries the comma-joined counts list; `customer`
/// carries the single open-opportunities id. No other query
/// parameters are admitted.
fn sales_projection_query(
    request: &Request,
    counts: bool,
) -> Result<SalesProjectionQuery, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Err(malformed());
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut company_id: Option<String> = None;
    let mut branch_id: Option<String> = None;
    let mut department_id: Option<String> = None;
    let mut customer_ids: Option<String> = None;
    let mut customer_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            "company" if company_id.is_none() && valid_identifier(&value) => {
                company_id = Some(value)
            }
            "branch" if branch_id.is_none() && valid_identifier(&value) => branch_id = Some(value),
            "department" if department_id.is_none() && valid_identifier(&value) => {
                department_id = Some(value)
            }
            "customers" if counts && customer_ids.is_none() && valid_customers(&value) => {
                customer_ids = Some(value)
            }
            "customer" if !counts && customer_id.is_none() && valid_identifier(&value) => {
                customer_id = Some(value)
            }
            _ => return Err(malformed()),
        }
    }
    Ok(SalesProjectionQuery {
        company_id: company_id.ok_or_else(malformed)?,
        branch_id,
        department_id,
        customer_ids,
        customer_id,
    })
}

struct SalesProjectionQuery {
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    customer_ids: Option<String>,
    customer_id: Option<String>,
}

pub fn sales_projection_http_router(
    targets: Vec<SalesProjectionHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/crm/sales-projection/opportunity-counts",
            get(read_counts),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/sales-projection/open-opportunities",
            get(read_open),
        )
        .with_state(Arc::new(SalesProjectionHttpState {
            targets: configured,
        })))
}

async fn read_counts(
    State(state): State<Arc<SalesProjectionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let parsed = sales_projection_query(&request, true)?;
        let facts = SalesOpportunityCountsQuery {
            company_id: parsed.company_id,
            branch_id: parsed.branch_id,
            department_id: parsed.department_id,
            customer_ids: parsed.customer_ids.ok_or_else(malformed)?,
        };
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .opportunity_counts(SalesOpportunityCountsReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                facts: &facts,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_open(
    State(state): State<Arc<SalesProjectionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let parsed = sales_projection_query(&request, false)?;
        let facts = SalesOpenOpportunitiesQuery {
            company_id: parsed.company_id,
            branch_id: parsed.branch_id,
            department_id: parsed.department_id,
            customer_id: parsed.customer_id.ok_or_else(malformed)?,
        };
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .open_opportunities(SalesOpenOpportunitiesReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                facts: &facts,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::Body;

    fn target(host: &str, slug: &str, origin: &str) -> SalesProjectionHttpTarget {
        SalesProjectionHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(NeverBackend),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(
            sales_projection_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "https://acme.jesadakorn.com"
            )])
            .is_ok()
        );
        assert!(sales_projection_http_router(vec![]).is_err());
        assert!(
            sales_projection_http_router(vec![
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            ])
            .is_err()
        );
        assert!(
            sales_projection_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "http://acme.jesadakorn.com"
            )])
            .is_err()
        );
    }

    struct NeverBackend;
    impl SalesProjectionHttpBackend for NeverBackend {
        fn opportunity_counts<'a>(
            &'a self,
            _request: SalesOpportunityCountsReadRequest<'a>,
        ) -> SalesProjectionHttpFuture<'a, SalesProjectionHttpResponse> {
            Box::pin(async { Err(missing()) })
        }

        fn open_opportunities<'a>(
            &'a self,
            _request: SalesOpenOpportunitiesReadRequest<'a>,
        ) -> SalesProjectionHttpFuture<'a, SalesProjectionHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    fn request(uri: &str) -> Request {
        Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("request")
    }

    const COUNTS_FULL: &str = "/crm/sales-projection/opportunity-counts?company=company&branch=branch-1&department=dept-1&customers=customer-1%2Ccustomer-2";
    const COUNTS_MINIMAL: &str =
        "/crm/sales-projection/opportunity-counts?company=company&customers=customer-1";
    const OPEN_FULL: &str = "/crm/sales-projection/open-opportunities?company=company&branch=branch-1&customer=customer-1";

    #[test]
    fn query_accepts_bounded_facts_and_rejects_everything_else() {
        let full = sales_projection_query(&request(COUNTS_FULL), true).expect("full counts query");
        assert_eq!(full.company_id, "company");
        assert_eq!(full.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(full.department_id.as_deref(), Some("dept-1"));
        assert_eq!(full.customer_ids.as_deref(), Some("customer-1,customer-2"));
        assert!(full.customer_id.is_none());
        let minimal =
            sales_projection_query(&request(COUNTS_MINIMAL), true).expect("minimal counts query");
        assert!(minimal.branch_id.is_none() && minimal.department_id.is_none());
        let open = sales_projection_query(&request(OPEN_FULL), false).expect("open query");
        assert_eq!(open.customer_id.as_deref(), Some("customer-1"));
        assert!(open.customer_ids.is_none());
        for (uri, counts) in [
            (
                "/x?company=company&customers=customer-1&customers=customer-2",
                true,
            ),
            ("/x?company=company&customers=", true),
            (
                "/x?company=company&customers=customer-1%2C%2Ccustomer-2",
                true,
            ),
            (
                "/x?company=company&customers=customer-1&customer=customer-1",
                true,
            ),
            (
                "/x?company=company&customer=customer-1&customers=customer-1",
                false,
            ),
            ("/x?company=company&customer=", false),
            ("/x?company=company&customer=customer-1&extra=x", false),
            ("/x?company=company&customers=customer-1", false),
        ] {
            assert!(
                sales_projection_query(&request(uri), counts).is_err(),
                "{uri}"
            );
        }
    }
}
