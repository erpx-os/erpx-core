//! Native CRM calendar lead-facts GET ingress.
//!
//! Transport facts only: a registered Host/Holding target, the bounded
//! query (`company`, optional `branch`/`department`, the JSON `scopes`
//! list, `from`/`to`, `mode`, `user`, optional `person`, `search`,
//! `limit`), the exact browser Origin and business-error mapping.
//! Current Account session resolution, selected Company scope, current
//! authority, `sales.crm` purchase-enforcement facts and the
//! serializable owner unit remain composition responsibilities behind
//! [`CalendarLeadFactsHttpBackend`]. The router never mints an actor,
//! reads a database, plans SQL for a caller to execute, or falls back to
//! TypeScript: an unregistered target, an invalid query or an invalid
//! reply fails closed.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

// The wire carries the percent-encoded JSON scope list plus the search
// text, so the bounded raw query is larger than the attachment-policy
// one; every parameter value is still individually length-checked.
const QUERY_LIMIT: usize = 16 * 1024;
const ID_LIMIT: usize = 200;
const TEXT_LIMIT: usize = 2_000;
const SCOPES_LIMIT: usize = 2_048;
const SCOPES_COUNT_LIMIT: usize = 1_024;
const LIMIT_CEILING: i64 = 1_000_000;

pub type CalendarLeadFactsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Bounded calendar lead-facts facts carried from the wire. Absent
/// `branch`/`department`/`person` parameters stay `None` and bind SQL
/// NULL.
#[derive(Clone, Debug, PartialEq)]
pub struct CalendarLeadFactsQuery {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_ids: String,
    pub from: String,
    pub to: String,
    pub mode: String,
    pub user_id: String,
    pub person_id: Option<String>,
    pub search: String,
    pub limit: i64,
}

/// Bounded calendar lead-facts read facts carried from the wire.
pub struct CalendarLeadFactsReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub facts: &'a CalendarLeadFactsQuery,
}

/// Owner read data plus the validated current context. Composition
/// supplies `context`; the router never mints it.
#[derive(Clone, Debug)]
pub struct CalendarLeadFactsHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl CalendarLeadFactsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, authority, purchase facts
/// and serializable owner-unit adapter. The router never reads a
/// database or plans SQL.
pub trait CalendarLeadFactsHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CalendarLeadFactsReadRequest<'a>,
    ) -> CalendarLeadFactsHttpFuture<'a, CalendarLeadFactsHttpResponse>;
}

pub struct CalendarLeadFactsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn CalendarLeadFactsHttpBackend>,
}

struct CalendarLeadFactsHttpState {
    targets: BTreeMap<(String, String), CalendarLeadFactsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_CALENDAR_LEAD_FACTS_REQUEST_INVALID",
        "Use one bounded CRM calendar lead-facts read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_CALENDAR_LEAD_FACTS_CONFIGURATION_INVALID",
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

fn valid_scopes(value: &str) -> bool {
    if value.is_empty() || !valid_text(value, SCOPES_LIMIT) {
        return false;
    }
    match serde_json::from_str::<Vec<String>>(value) {
        Ok(ids) => ids.len() <= SCOPES_COUNT_LIMIT && ids.iter().all(|id| valid_identifier(id)),
        Err(_) => false,
    }
}

fn parse_limit(value: &str) -> Result<i64, BusinessError> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(malformed());
    }
    let limit: i64 = value.parse().map_err(|_| malformed())?;
    if limit > LIMIT_CEILING {
        return Err(malformed());
    }
    Ok(limit)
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
    state: &'a CalendarLeadFactsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CalendarLeadFactsHttpTarget, BusinessError> {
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

/// One bounded `company`, `scopes`, `from`, `to`, `mode`, `user`,
/// `search` and `limit`, optional `branch`, `department` and `person`,
/// and no other query parameters.
fn lead_facts_query(request: &Request) -> Result<CalendarLeadFactsQuery, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Err(malformed());
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut company_id: Option<String> = None;
    let mut branch_id: Option<String> = None;
    let mut department_id: Option<String> = None;
    let mut scope_ids: Option<String> = None;
    let mut from: Option<String> = None;
    let mut to: Option<String> = None;
    let mut mode: Option<String> = None;
    let mut user_id: Option<String> = None;
    let mut person_id: Option<String> = None;
    let mut search: Option<String> = None;
    let mut limit: Option<i64> = None;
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
            "scopes" if scope_ids.is_none() && valid_scopes(&value) => scope_ids = Some(value),
            "from" if from.is_none() && valid_identifier(&value) => from = Some(value),
            "to" if to.is_none() && valid_identifier(&value) => to = Some(value),
            "mode" if mode.is_none() && matches!(value.as_str(), "mine" | "team") => {
                mode = Some(value)
            }
            "user" if user_id.is_none() && valid_identifier(&value) => user_id = Some(value),
            "person" if person_id.is_none() && valid_identifier(&value) => person_id = Some(value),
            "search" if search.is_none() && valid_text(&value, TEXT_LIMIT) => search = Some(value),
            "limit" if limit.is_none() => limit = Some(parse_limit(&value)?),
            _ => return Err(malformed()),
        }
    }
    Ok(CalendarLeadFactsQuery {
        company_id: company_id.ok_or_else(malformed)?,
        branch_id,
        department_id,
        scope_ids: scope_ids.ok_or_else(malformed)?,
        from: from.ok_or_else(malformed)?,
        to: to.ok_or_else(malformed)?,
        mode: mode.ok_or_else(malformed)?,
        user_id: user_id.ok_or_else(malformed)?,
        person_id,
        search: search.ok_or_else(malformed)?,
        limit: limit.ok_or_else(malformed)?,
    })
}

pub fn calendar_lead_facts_http_router(
    targets: Vec<CalendarLeadFactsHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/crm/calendar-lead-facts",
            get(read_lead_facts),
        )
        .with_state(Arc::new(CalendarLeadFactsHttpState {
            targets: configured,
        })))
}

async fn read_lead_facts(
    State(state): State<Arc<CalendarLeadFactsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let facts = lead_facts_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(CalendarLeadFactsReadRequest {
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

    fn target(host: &str, slug: &str, origin: &str) -> CalendarLeadFactsHttpTarget {
        CalendarLeadFactsHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(NeverBackend),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(
            calendar_lead_facts_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "https://acme.jesadakorn.com"
            )])
            .is_ok()
        );
        assert!(calendar_lead_facts_http_router(vec![]).is_err());
        assert!(
            calendar_lead_facts_http_router(vec![
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            ])
            .is_err()
        );
        assert!(
            calendar_lead_facts_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "http://acme.jesadakorn.com"
            )])
            .is_err()
        );
    }

    struct NeverBackend;
    impl CalendarLeadFactsHttpBackend for NeverBackend {
        fn read<'a>(
            &'a self,
            _request: CalendarLeadFactsReadRequest<'a>,
        ) -> CalendarLeadFactsHttpFuture<'a, CalendarLeadFactsHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    fn request(uri: &str) -> Request {
        Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("request")
    }

    const FULL: &str = "/crm/calendar-lead-facts?company=company&branch=branch-1&department=dept-1&scopes=%5B%22company%22%5D&from=2026-01-01&to=2026-02-01&mode=team&user=user-1&person=person-1&search=lead&limit=50";
    const MINIMAL: &str = "/crm/calendar-lead-facts?company=company&scopes=%5B%5D&from=2026-01-01&to=2026-02-01&mode=mine&user=user-1&search=&limit=0";

    #[test]
    fn query_accepts_bounded_facts_and_rejects_everything_else() {
        let query = lead_facts_query(&request(FULL)).expect("full query");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(query.department_id.as_deref(), Some("dept-1"));
        assert_eq!(query.scope_ids, "[\"company\"]");
        assert_eq!(query.mode, "team");
        assert_eq!(query.person_id.as_deref(), Some("person-1"));
        assert_eq!(query.search, "lead");
        assert_eq!(query.limit, 50);
        let minimal = lead_facts_query(&request(MINIMAL)).expect("minimal query");
        assert!(minimal.branch_id.is_none() && minimal.department_id.is_none());
        assert!(minimal.person_id.is_none() && minimal.search.is_empty());
        assert_eq!(minimal.limit, 0);
        for bad in [
            "/crm/calendar-lead-facts?company=company&scopes=%5B%5D&from=a&to=b&mode=mine&user=u&search=&limit=1&limit=2",
            "/crm/calendar-lead-facts?company=company&scopes=%5B%5D&from=a&to=b&mode=all&user=u&search=&limit=1",
            "/crm/calendar-lead-facts?company=company&scopes=not-json&from=a&to=b&mode=mine&user=u&search=&limit=1",
            "/crm/calendar-lead-facts?company=company&scopes=%5B%5D&from=a&to=b&mode=mine&user=u&search=&limit=-1",
            "/crm/calendar-lead-facts?company=company&scopes=%5B%5D&from=a&to=b&mode=mine&user=u&search=&limit=1&extra=x",
            "/crm/calendar-lead-facts?company=company&scopes=%5B%5D&from=a&to=b&mode=mine&user=u&limit=1",
        ] {
            assert!(lead_facts_query(&request(bad)).is_err(), "{bad}");
        }
    }
}
