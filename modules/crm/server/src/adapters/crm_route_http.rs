//! Native CRM `GET .../crm` dispatch ingress (the retained Next route path).
//!
//! The retained TypeScript route (`holdings/[holdingSlug]/crm/route.ts`)
//! dispatches one GET on the query: `view=guest-history&id=<contactId>`
//! reads contact guest history, `id=<leadId>` reads one lead detail and a
//! bare request reads the workspace. The owner-local Rust slices owned the
//! guest-history branch at this exact path (`guest_history_http`) and the
//! workspace/detail branches under `/crm/workspace[/{lead_id}]`
//! (`workspace_detail_http`), but no handler owned the exact-path dispatch.
//! This router closes that gap following the `workspace_detail_http`
//! transport pattern: a registered Host/Holding target, bounded exact
//! query parsing and business-error mapping only. Session, scope, purchase
//! admission and the serializable owner unit stay composition duties behind
//! the two existing backend ports; SQL stays in `PgGuestHistory` and
//! `PgCrmWorkspaceDetail` (the `native_read_*_sql` plans). The router never
//! mints an actor, reads a database or falls back to TypeScript.
use crate::adapters::guest_history_http::{GuestHistoryHttpBackend, GuestHistoryReadRequest};
use crate::adapters::workspace_detail_http::{
    CrmWorkspaceDetailHttpBackend, CrmWorkspaceDetailHttpReadRequest,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const QUERY_LIMIT: usize = 4 * 1024;
const GUEST_QUERY_LIMIT: usize = 2 * 1024;
const VIEW: &str = "guest-history";

/// One bounded dispatch of the retained `GET .../crm` query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CrmRouteQuery {
    GuestHistory(String),
    Workspace {
        lead_id: Option<String>,
        include_support: bool,
    },
}

pub struct CrmRouteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub guest_backend: Arc<dyn GuestHistoryHttpBackend>,
    pub workspace_backend: Arc<dyn CrmWorkspaceDetailHttpBackend>,
}

struct CrmRouteHttpState {
    targets: BTreeMap<(String, String), CrmRouteHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn guest_malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_GUEST_HISTORY_REQUEST_INVALID",
        "Use one bounded CRM contact guest-history read.",
    )
}

fn workspace_malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_WORKSPACE_REQUEST_INVALID",
        "Use one bounded CRM workspace read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_ROUTE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let malformed = workspace_malformed();
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed);
    }
    first
        .map(|value| value.to_str().map_err(|_| workspace_malformed()))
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

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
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
    state: &'a CrmRouteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CrmRouteHttpTarget, BusinessError> {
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

fn percent_decode(value: &str, guest: bool) -> Result<String, BusinessError> {
    let malformed = if guest {
        guest_malformed()
    } else {
        workspace_malformed()
    };
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed);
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
    String::from_utf8(out).map_err(|_| malformed)
}

/// Exact retained-route dispatch. A `view` parameter selects the
/// guest-history branch (`view=guest-history` plus one bounded `id`, the
/// `guest_history_http` rules, including its 2 KiB query bound) and rejects
/// every other view. Without `view`, the workspace branch accepts no
/// parameter, or one bounded `id` lead detail with at most `support=0|1`
/// (the `workspace_detail_http` detail rule). Anything else is malformed,
/// never ignored.
pub fn crm_route_query(request: &Request) -> Result<CrmRouteQuery, BusinessError> {
    let raw = request.uri().query().unwrap_or("");
    if raw.chars().count() > QUERY_LIMIT {
        return Err(workspace_malformed());
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    let guest = raw.split('&').any(|pair| {
        let name = pair.split_once('=').map_or(pair, |(name, _)| name);
        percent_decode(name, false).is_ok_and(|decoded| decoded == "view")
    });
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name, guest)?;
        let value = percent_decode(value, guest)?;
        pairs.push((name, value));
    }
    if guest {
        if raw.chars().count() > GUEST_QUERY_LIMIT {
            return Err(guest_malformed());
        }
        let mut contact_id: Option<String> = None;
        let mut seen_view = false;
        for (name, value) in pairs {
            match name.as_str() {
                "view" if !seen_view && value == VIEW => seen_view = true,
                "id" if contact_id.is_none() && valid_id(&value) => contact_id = Some(value),
                _ => return Err(guest_malformed()),
            }
        }
        if !seen_view {
            return Err(guest_malformed());
        }
        return contact_id
            .map(CrmRouteQuery::GuestHistory)
            .ok_or_else(guest_malformed);
    }
    let mut lead_id: Option<String> = None;
    let mut include_support = true;
    let mut seen_support = false;
    for (name, value) in pairs {
        match name.as_str() {
            "id" if lead_id.is_none() && valid_id(&value) => lead_id = Some(value),
            "support" if !seen_support => {
                seen_support = true;
                include_support = match value.as_str() {
                    "1" => true,
                    "0" => false,
                    _ => return Err(workspace_malformed()),
                };
            }
            _ => return Err(workspace_malformed()),
        }
    }
    if seen_support && lead_id.is_none() {
        return Err(workspace_malformed());
    }
    Ok(CrmRouteQuery::Workspace {
        lead_id,
        include_support,
    })
}

pub fn crm_route_http_router(targets: Vec<CrmRouteHttpTarget>) -> Result<Router, BusinessError> {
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
        .route("/api/v1/holdings/{holding_slug}/crm", get(read_crm_route))
        .with_state(Arc::new(CrmRouteHttpState {
            targets: configured,
        })))
}

async fn read_crm_route(
    State(state): State<Arc<CrmRouteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let query = crm_route_query(&request)?;
        let guest_backend = found.guest_backend.clone();
        let workspace_backend = found.workspace_backend.clone();
        let host = found.host.clone();
        let holding_slug = found.holding_slug.clone();
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| workspace_malformed())?;
        match query {
            CrmRouteQuery::GuestHistory(contact_id) => guest_backend
                .read(GuestHistoryReadRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers: &headers,
                    contact_id: &contact_id,
                })
                .await
                .map(|reply| reply.value()),
            CrmRouteQuery::Workspace {
                lead_id,
                include_support,
            } => workspace_backend
                .read(CrmWorkspaceDetailHttpReadRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers: &headers,
                    lead_id: lead_id.as_deref(),
                    include_support,
                })
                .await
                .map(|reply| reply.value()),
        }
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::guest_history_http::{GuestHistoryHttpFuture, GuestHistoryHttpResponse};
    use crate::adapters::workspace_detail_http::{
        CrmWorkspaceDetailHttpFuture, CrmWorkspaceDetailHttpResponse,
    };
    use erpx_platform_runtime_server::public::http_support::Body;

    struct NeverGuest;
    impl GuestHistoryHttpBackend for NeverGuest {
        fn read<'a>(
            &'a self,
            _request: GuestHistoryReadRequest<'a>,
        ) -> GuestHistoryHttpFuture<'a, GuestHistoryHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    struct NeverWorkspace;
    impl CrmWorkspaceDetailHttpBackend for NeverWorkspace {
        fn read<'a>(
            &'a self,
            _request: CrmWorkspaceDetailHttpReadRequest<'a>,
        ) -> CrmWorkspaceDetailHttpFuture<'a, CrmWorkspaceDetailHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    fn target(host: &str, slug: &str, origin: &str) -> CrmRouteHttpTarget {
        CrmRouteHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            guest_backend: Arc::new(NeverGuest),
            workspace_backend: Arc::new(NeverWorkspace),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(
            crm_route_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "https://acme.jesadakorn.com"
            )])
            .is_ok()
        );
        assert!(crm_route_http_router(vec![]).is_err());
        assert!(
            crm_route_http_router(vec![
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            ])
            .is_err()
        );
        assert!(
            crm_route_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "http://acme.jesadakorn.com"
            )])
            .is_err()
        );
    }

    #[test]
    fn query_dispatch_matches_the_retained_route() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        assert_eq!(
            crm_route_query(&request("/crm")).expect("bare workspace"),
            CrmRouteQuery::Workspace {
                lead_id: None,
                include_support: true
            }
        );
        assert_eq!(
            crm_route_query(&request("/crm?id=lead-1")).expect("detail"),
            CrmRouteQuery::Workspace {
                lead_id: Some("lead-1".to_owned()),
                include_support: true
            }
        );
        assert_eq!(
            crm_route_query(&request("/crm?id=lead-1&support=0")).expect("detail opt-out"),
            CrmRouteQuery::Workspace {
                lead_id: Some("lead-1".to_owned()),
                include_support: false
            }
        );
        assert_eq!(
            crm_route_query(&request("/crm?view=guest-history&id=contact-1")).expect("guest"),
            CrmRouteQuery::GuestHistory("contact-1".to_owned())
        );
        assert_eq!(
            crm_route_query(&request("/crm?id=contact-1&view=guest-history"))
                .expect("guest reordered"),
            CrmRouteQuery::GuestHistory("contact-1".to_owned())
        );
        assert_eq!(
            crm_route_query(&request("/crm?view=detail&id=contact-1"))
                .unwrap_err()
                .code,
            "CRM_GUEST_HISTORY_REQUEST_INVALID"
        );
        assert!(crm_route_query(&request("/crm?view=guest-history")).is_err());
        assert!(crm_route_query(&request("/crm?support=0")).is_err());
        assert!(crm_route_query(&request("/crm?id=lead-1&support=2")).is_err());
        assert!(crm_route_query(&request("/crm?id=a&id=b")).is_err());
        assert!(crm_route_query(&request("/crm?other=1")).is_err());
    }
}
