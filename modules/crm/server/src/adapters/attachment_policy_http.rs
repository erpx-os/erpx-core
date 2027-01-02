//! Native CRM attachment-policy GET ingress.
//!
//! Transport facts only: a registered Host/Holding target, the bounded
//! account (`id`, `company`, `user`, optional `branch`, optional
//! `department`) and opportunity (`id`, `company`, optional `branch`,
//! optional `department`) queries, the exact browser Origin and
//! business-error mapping. Current Account session resolution, selected
//! Company scope, current authority and the serializable owner unit remain
//! composition responsibilities behind [`AttachmentPolicyHttpBackend`]. The
//! router never mints an actor, reads a database, plans SQL for a caller to
//! execute, or falls back to TypeScript: an unregistered target, an invalid
//! query or an invalid reply fails closed.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 2 * 1024;

pub type AttachmentPolicyHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Bounded account attachment-policy facts carried from the wire. Absent
/// `branch`/`department` parameters stay `None` and bind SQL NULL.
pub struct AttachmentPolicyAccountReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub user_id: &'a str,
    pub department_id: Option<&'a str>,
}

/// Bounded opportunity attachment-policy facts carried from the wire.
pub struct AttachmentPolicyOpportunityReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
}

/// Owner read data plus the validated current context. Composition supplies
/// `context`; the router never mints it.
#[derive(Clone, Debug)]
pub struct AttachmentPolicyHttpResponse {
    /// The exact retired policy row, or JSON `null` when absent.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl AttachmentPolicyHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, authority and serializable
/// owner-unit adapter. The router never reads a database or plans SQL.
pub trait AttachmentPolicyHttpBackend: Send + Sync {
    fn read_account<'a>(
        &'a self,
        request: AttachmentPolicyAccountReadRequest<'a>,
    ) -> AttachmentPolicyHttpFuture<'a, AttachmentPolicyHttpResponse>;
    fn read_opportunity<'a>(
        &'a self,
        request: AttachmentPolicyOpportunityReadRequest<'a>,
    ) -> AttachmentPolicyHttpFuture<'a, AttachmentPolicyHttpResponse>;
}

pub struct AttachmentPolicyHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn AttachmentPolicyHttpBackend>,
}

struct AttachmentPolicyHttpState {
    targets: BTreeMap<(String, String), AttachmentPolicyHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_ATTACHMENT_POLICY_REQUEST_INVALID",
        "Use one bounded CRM attachment-policy read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_ATTACHMENT_POLICY_CONFIGURATION_INVALID",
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
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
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
    state: &'a AttachmentPolicyHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AttachmentPolicyHttpTarget, BusinessError> {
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

struct AccountQuery {
    target_id: String,
    company_id: String,
    branch_id: Option<String>,
    user_id: String,
    department_id: Option<String>,
}

struct OpportunityQuery {
    target_id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
}

/// One bounded `id`, `company` and `user`, optional `branch` and
/// `department`, and no other query parameters.
fn account_query(request: &Request) -> Result<AccountQuery, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Err(malformed());
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut target_id: Option<String> = None;
    let mut company_id: Option<String> = None;
    let mut branch_id: Option<String> = None;
    let mut user_id: Option<String> = None;
    let mut department_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            "id" if target_id.is_none() && valid_identifier(&value) => target_id = Some(value),
            "company" if company_id.is_none() && valid_identifier(&value) => {
                company_id = Some(value)
            }
            "branch" if branch_id.is_none() && valid_identifier(&value) => branch_id = Some(value),
            "user" if user_id.is_none() && valid_identifier(&value) => user_id = Some(value),
            "department" if department_id.is_none() && valid_identifier(&value) => {
                department_id = Some(value)
            }
            _ => return Err(malformed()),
        }
    }
    Ok(AccountQuery {
        target_id: target_id.ok_or_else(malformed)?,
        company_id: company_id.ok_or_else(malformed)?,
        branch_id,
        user_id: user_id.ok_or_else(malformed)?,
        department_id,
    })
}

/// One bounded `id` and `company`, optional `branch` and `department`, and
/// no other query parameters.
fn opportunity_query(request: &Request) -> Result<OpportunityQuery, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Err(malformed());
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut target_id: Option<String> = None;
    let mut company_id: Option<String> = None;
    let mut branch_id: Option<String> = None;
    let mut department_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            "id" if target_id.is_none() && valid_identifier(&value) => target_id = Some(value),
            "company" if company_id.is_none() && valid_identifier(&value) => {
                company_id = Some(value)
            }
            "branch" if branch_id.is_none() && valid_identifier(&value) => branch_id = Some(value),
            "department" if department_id.is_none() && valid_identifier(&value) => {
                department_id = Some(value)
            }
            _ => return Err(malformed()),
        }
    }
    Ok(OpportunityQuery {
        target_id: target_id.ok_or_else(malformed)?,
        company_id: company_id.ok_or_else(malformed)?,
        branch_id,
        department_id,
    })
}

pub fn attachment_policy_http_router(
    targets: Vec<AttachmentPolicyHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/crm/attachment-policy/account",
            get(read_account),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/attachment-policy/opportunity",
            get(read_opportunity),
        )
        .with_state(Arc::new(AttachmentPolicyHttpState {
            targets: configured,
        })))
}

async fn read_account(
    State(state): State<Arc<AttachmentPolicyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let query = account_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read_account(AttachmentPolicyAccountReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                target_id: &query.target_id,
                company_id: &query.company_id,
                branch_id: query.branch_id.as_deref(),
                user_id: &query.user_id,
                department_id: query.department_id.as_deref(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_opportunity(
    State(state): State<Arc<AttachmentPolicyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let query = opportunity_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read_opportunity(AttachmentPolicyOpportunityReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                target_id: &query.target_id,
                company_id: &query.company_id,
                branch_id: query.branch_id.as_deref(),
                department_id: query.department_id.as_deref(),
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

    fn target(host: &str, slug: &str, origin: &str) -> AttachmentPolicyHttpTarget {
        AttachmentPolicyHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(NeverBackend),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(attachment_policy_http_router(vec![target(
            "acme.jesadakorn.com",
            "acme",
            "https://acme.jesadakorn.com"
        )])
        .is_ok());
        assert!(attachment_policy_http_router(vec![]).is_err());
        assert!(attachment_policy_http_router(vec![
            target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
        ])
        .is_err());
        assert!(attachment_policy_http_router(vec![target(
            "acme.jesadakorn.com",
            "acme",
            "http://acme.jesadakorn.com"
        )])
        .is_err());
    }

    struct NeverBackend;
    impl AttachmentPolicyHttpBackend for NeverBackend {
        fn read_account<'a>(
            &'a self,
            _request: AttachmentPolicyAccountReadRequest<'a>,
        ) -> AttachmentPolicyHttpFuture<'a, AttachmentPolicyHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
        fn read_opportunity<'a>(
            &'a self,
            _request: AttachmentPolicyOpportunityReadRequest<'a>,
        ) -> AttachmentPolicyHttpFuture<'a, AttachmentPolicyHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn account_query_accepts_bounded_facts_and_rejects_everything_else() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        let query = account_query(&request(
            "/crm/attachment-policy/account?id=account-1&company=company&user=user-1&branch=branch-1&department=dept-1",
        ))
        .expect("account query");
        assert_eq!(query.target_id, "account-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(query.user_id, "user-1");
        assert_eq!(query.department_id.as_deref(), Some("dept-1"));
        let minimal = account_query(&request(
            "/crm/attachment-policy/account?id=account%2D1&company=company&user=user-1",
        ))
        .expect("minimal account query");
        assert_eq!(minimal.target_id, "account-1");
        assert!(minimal.branch_id.is_none() && minimal.department_id.is_none());
        assert!(account_query(&request("/crm/attachment-policy/account?id=a&company=c")).is_err());
        assert!(account_query(&request(
            "/crm/attachment-policy/account?id=a&company=c&user=u&id=b"
        ))
        .is_err());
        assert!(account_query(&request(
            "/crm/attachment-policy/account?id=a&company=c&user=u&other=1"
        ))
        .is_err());
    }

    #[test]
    fn opportunity_query_accepts_bounded_facts_and_rejects_everything_else() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        let query = opportunity_query(&request(
            "/crm/attachment-policy/opportunity?id=opportunity-1&company=company&branch=branch-1",
        ))
        .expect("opportunity query");
        assert_eq!(query.target_id, "opportunity-1");
        assert_eq!(query.department_id, None);
        assert!(opportunity_query(&request(
            "/crm/attachment-policy/opportunity?id=a&company=c&user=u"
        ))
        .is_err());
        assert!(opportunity_query(&request("/crm/attachment-policy/opportunity?id=a")).is_err());
    }

    #[test]
    fn envelope_carries_data_and_context_only() {
        let reply = AttachmentPolicyHttpResponse {
            data: serde_json::json!({"company_id":"company","version":2}),
            context: serde_json::json!({"companyId":"company"}),
        };
        assert_eq!(
            reply.value(),
            serde_json::json!({
                "data":{"company_id":"company","version":2},
                "context":{"companyId":"company"}
            })
        );
        let absent = AttachmentPolicyHttpResponse {
            data: serde_json::Value::Null,
            context: serde_json::json!({"companyId":"company"}),
        };
        assert_eq!(absent.value()["data"], serde_json::Value::Null);
    }
}
