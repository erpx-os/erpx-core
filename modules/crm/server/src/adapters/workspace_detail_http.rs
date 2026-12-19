//! Native CRM workspace/detail GET ingress.
//!
//! Transport facts only: a registered Host/Holding target, the workspace
//! (`GET .../crm/workspace`) or one bounded lead detail
//! (`GET .../crm/workspace/{lead_id}`), and business-error mapping. Normal
//! Account session resolution, the selected Company/branch/department
//! scope, current purchase admission, Support source cases and the
//! serializable owner unit remain composition responsibilities behind
//! [`CrmWorkspaceDetailHttpBackend`]; the router never mints an actor or
//! reads a database. Success replies are the exact workspace/detail payload
//! shapes of the retained TypeScript `crmWorkspace` / `crmDetail` reads.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 4 * 1024;

pub type CrmWorkspaceDetailHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CrmWorkspaceDetailHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// `None` is the workspace read; `Some` is one lead detail read.
    pub lead_id: Option<&'a str>,
    /// Detail only: the retained route default includes Support source
    /// cases (`includeSupport` unset); `?support=0` mirrors the presenter
    /// opt-out used for the OASIS demo origin.
    pub include_support: bool,
}

#[derive(Clone, Debug)]
pub struct CrmWorkspaceDetailHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl CrmWorkspaceDetailHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, purchase, Support-source and
/// serializable owner-unit adapter.
pub trait CrmWorkspaceDetailHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CrmWorkspaceDetailHttpReadRequest<'a>,
    ) -> CrmWorkspaceDetailHttpFuture<'a, CrmWorkspaceDetailHttpResponse>;
}

pub struct CrmWorkspaceDetailHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CrmWorkspaceDetailHttpBackend>,
}

struct CrmWorkspaceDetailHttpState {
    targets: BTreeMap<(String, String), CrmWorkspaceDetailHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_WORKSPACE_REQUEST_INVALID",
        "Use one bounded CRM workspace read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_WORKSPACE_CONFIGURATION_INVALID",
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

fn valid_lead_id(value: &str) -> bool {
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
    state: &'a CrmWorkspaceDetailHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CrmWorkspaceDetailHttpTarget, BusinessError> {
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

/// The workspace read takes no query; the detail read takes at most
/// `support=0|1`. Anything else is malformed, never ignored.
fn include_support(request: &Request, detail: bool) -> Result<bool, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Ok(true);
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut include = true;
    let mut seen = std::collections::BTreeSet::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if !seen.insert(name.clone()) || !detail || name != "support" {
            return Err(malformed());
        }
        include = match value.as_str() {
            "1" => true,
            "0" => false,
            _ => return Err(malformed()),
        };
    }
    Ok(include)
}

pub fn crm_workspace_detail_http_router(
    targets: Vec<CrmWorkspaceDetailHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/crm/workspace",
            get(read_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/workspace/{lead_id}",
            get(read_detail),
        )
        .with_state(Arc::new(CrmWorkspaceDetailHttpState {
            targets: configured,
        })))
}

async fn read_workspace(
    State(state): State<Arc<CrmWorkspaceDetailHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    respond(state, slug, request, None).await
}

async fn read_detail(
    State(state): State<Arc<CrmWorkspaceDetailHttpState>>,
    Path((slug, lead_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if !valid_lead_id(&lead_id) {
        return error_response(malformed());
    }
    respond(state, slug, request, Some(lead_id)).await
}

async fn respond(
    state: Arc<CrmWorkspaceDetailHttpState>,
    slug: String,
    request: Request,
    lead_id: Option<String>,
) -> Response {
    let detail = lead_id.is_some();
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let include_support = include_support(&request, detail)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        found
            .backend
            .read(CrmWorkspaceDetailHttpReadRequest {
                host: &found.host,
                holding_slug: &found.holding_slug,
                headers: &headers,
                lead_id: lead_id.as_deref(),
                include_support,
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

    struct NeverBackend;
    impl CrmWorkspaceDetailHttpBackend for NeverBackend {
        fn read<'a>(
            &'a self,
            _request: CrmWorkspaceDetailHttpReadRequest<'a>,
        ) -> CrmWorkspaceDetailHttpFuture<'a, CrmWorkspaceDetailHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    fn target(host: &str, slug: &str, origin: &str) -> CrmWorkspaceDetailHttpTarget {
        CrmWorkspaceDetailHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(NeverBackend),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(crm_workspace_detail_http_router(vec![target(
            "acme.jesadakorn.com",
            "acme",
            "https://acme.jesadakorn.com"
        )])
        .is_ok());
        assert!(crm_workspace_detail_http_router(vec![]).is_err());
        assert!(crm_workspace_detail_http_router(vec![
            target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
        ])
        .is_err());
        assert!(crm_workspace_detail_http_router(vec![target(
            "acme.jesadakorn.com",
            "acme",
            "http://acme.jesadakorn.com"
        )])
        .is_err());
    }

    #[test]
    fn query_rules_keep_workspace_bare_and_detail_support_bounded() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        assert_eq!(include_support(&request("/w"), false).expect("bare"), true);
        assert!(include_support(&request("/w?q=x"), false).is_err());
        assert!(include_support(&request("/w?support=0"), false).is_err());
        assert_eq!(
            include_support(&request("/w/lead-1"), true).expect("default"),
            true
        );
        assert_eq!(
            include_support(&request("/w/lead-1?support=0"), true).expect("off"),
            false
        );
        assert!(include_support(&request("/w/lead-1?support=2"), true).is_err());
        assert!(include_support(&request("/w/lead-1?support=1&support=0"), true).is_err());
        assert!(include_support(&request("/w/lead-1?id=lead-1"), true).is_err());
    }

    #[test]
    fn envelope_carries_data_and_context_only() {
        let reply = CrmWorkspaceDetailHttpResponse {
            data: serde_json::json!({"items":[]}),
            context: serde_json::json!({"companyId":"company"}),
        };
        assert_eq!(
            reply.value(),
            serde_json::json!({"data":{"items":[]},"context":{"companyId":"company"}})
        );
    }

    #[test]
    fn lead_ids_are_bounded() {
        assert!(valid_lead_id("lead-1"));
        assert!(!valid_lead_id(""));
        assert!(!valid_lead_id("a\u{0}b"));
        assert!(!valid_lead_id(&"a".repeat(201)));
    }
}
