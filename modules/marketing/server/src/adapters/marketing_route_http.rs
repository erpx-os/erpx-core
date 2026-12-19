//! Native exact-path `GET /marketing` dispatch ingress.
//!
//! The retained TypeScript route dispatches one GET on the query: `id=<…>`
//! reads one candidate detail (already native-only there) and a bare
//! request reads the workspace, which has no native endpoint yet. This
//! router owns the exact-path dispatch: the detail branch reuses
//! `MarketingLeadHttpBackend`, the workspace branch calls the new
//! `MarketingWorkspaceHttpBackend` port. Session, scope, purchase admission
//! and the serializable owner unit stay composition duties; the router
//! never mints an actor, reads a database or falls back to TypeScript.
use crate::adapters::lead_candidate_http::{
    MarketingLeadHttpBackend, MarketingLeadHttpReadRequest,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const QUERY_LIMIT: usize = 4 * 1024;

pub type MarketingWorkspaceHttpFuture<'a> = Pin<
    Box<dyn Future<Output = Result<MarketingWorkspaceHttpResponse, BusinessError>> + Send + 'a>,
>;

pub struct MarketingWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct MarketingWorkspaceHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl MarketingWorkspaceHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({ "data": self.data, "context": self.context })
    }
}

/// Composition-owned workspace read: assets, candidates, branches, campaign
/// summary/ledger, cost sources, form readiness and content publications
/// for the resolved Company scope.
pub trait MarketingWorkspaceHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: MarketingWorkspaceHttpRequest<'a>,
    ) -> MarketingWorkspaceHttpFuture<'a>;
}

/// One bounded dispatch of the retained `GET /marketing` query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MarketingRouteQuery {
    Workspace,
    Detail(String),
}

pub struct MarketingRouteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub lead_backend: Arc<dyn MarketingLeadHttpBackend>,
    pub workspace_backend: Arc<dyn MarketingWorkspaceHttpBackend>,
}

struct MarketingRouteHttpState {
    targets: BTreeMap<(String, String), MarketingRouteHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_ROUTE_REQUEST_INVALID",
        "Use one bounded Marketing request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_ROUTE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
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

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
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
    state: &'a MarketingRouteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a MarketingRouteHttpTarget, BusinessError> {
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

/// Exact retained-route dispatch. No parameter (or an empty `id`, which the
/// retained route treats as absent) reads the workspace; one bounded
/// non-empty `id` reads that candidate detail. Anything else is malformed,
/// never ignored.
pub fn marketing_route_query(request: &Request) -> Result<MarketingRouteQuery, BusinessError> {
    let raw = request.uri().query().unwrap_or("");
    if raw.len() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut candidate_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            "id" if candidate_id.is_none() => {
                if valid_id(&value) {
                    candidate_id = Some(value);
                } else if !value.is_empty() {
                    return Err(malformed());
                }
            }
            _ => return Err(malformed()),
        }
    }
    Ok(match candidate_id {
        Some(id) => MarketingRouteQuery::Detail(id),
        None => MarketingRouteQuery::Workspace,
    })
}

/// Register one exact `host` + `holding_slug` target per registered Holding.
pub fn marketing_route_http_router(
    targets: Vec<MarketingRouteHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/marketing",
            get(read_marketing_route),
        )
        .with_state(Arc::new(MarketingRouteHttpState {
            targets: configured,
        })))
}

async fn read_marketing_route(
    State(state): State<Arc<MarketingRouteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let query = marketing_route_query(&request)?;
        let host = found.host.clone();
        let holding_slug = found.holding_slug.clone();
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        match query {
            MarketingRouteQuery::Detail(candidate_id) => found
                .lead_backend
                .read(MarketingLeadHttpReadRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    candidate_id: Some(&candidate_id),
                    headers: &headers,
                })
                .await
                .map(|reply| reply.value()),
            MarketingRouteQuery::Workspace => found
                .workspace_backend
                .read(MarketingWorkspaceHttpRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers: &headers,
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
    use crate::adapters::lead_candidate_http::{
        MarketingLeadHttpFuture, MarketingLeadHttpResponse,
    };
    use erpx_platform_runtime_server::public::http_support::{Body, Request as HttpRequest, serve};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl MarketingLeadHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: MarketingLeadHttpReadRequest<'a>,
        ) -> MarketingLeadHttpFuture<'a, MarketingLeadHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "detail:{}",
                request.candidate_id.unwrap_or_default()
            ));
            Box::pin(async {
                Ok(MarketingLeadHttpResponse {
                    data: json!({"candidate":{"id":"candidate-1"}}),
                    context: json!({}),
                })
            })
        }
    }

    impl MarketingWorkspaceHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: MarketingWorkspaceHttpRequest<'a>,
        ) -> MarketingWorkspaceHttpFuture<'a> {
            self.seen.lock().unwrap().push("workspace".into());
            Box::pin(async {
                Ok(MarketingWorkspaceHttpResponse {
                    data: json!({"assets":[],"candidates":[]}),
                    context: json!({}),
                })
            })
        }
    }

    fn target(probe: Arc<Probe>) -> MarketingRouteHttpTarget {
        MarketingRouteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            lead_backend: probe.clone(),
            workspace_backend: probe,
        }
    }

    fn request(uri: &str) -> HttpRequest {
        HttpRequest::builder()
            .uri(uri)
            .header("host", "acme.example.test")
            .body(Body::empty())
            .expect("request")
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(marketing_route_http_router(vec![target(probe.clone())]).is_ok());
        assert!(marketing_route_http_router(vec![]).is_err());
        assert!(marketing_route_http_router(vec![target(probe.clone()), target(probe)]).is_err());
    }

    #[test]
    fn query_dispatch_matches_the_retained_route() {
        assert_eq!(
            marketing_route_query(&request("/api/v1/holdings/acme/marketing")).unwrap(),
            MarketingRouteQuery::Workspace
        );
        assert_eq!(
            marketing_route_query(&request("/api/v1/holdings/acme/marketing?id=")).unwrap(),
            MarketingRouteQuery::Workspace
        );
        assert_eq!(
            marketing_route_query(&request("/api/v1/holdings/acme/marketing?id=candidate%2D1"))
                .unwrap(),
            MarketingRouteQuery::Detail("candidate-1".into())
        );
        for uri in [
            "/api/v1/holdings/acme/marketing?view=x",
            "/api/v1/holdings/acme/marketing?id=a&id=b",
            "/api/v1/holdings/acme/marketing?id=%zz",
        ] {
            assert_eq!(
                marketing_route_query(&request(uri)).unwrap_err().code,
                "MARKETING_ROUTE_REQUEST_INVALID",
                "{uri}"
            );
        }
    }

    async fn roundtrip(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let raw =
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[tokio::test]
    async fn exact_path_dispatches_workspace_and_detail() {
        let probe = Arc::new(Probe::default());
        let router = marketing_route_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/marketing").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"assets\""), "{body}");

        let (status, body) =
            roundtrip(addr, "/api/v1/holdings/acme/marketing?id=candidate-1").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("candidate-1"), "{body}");

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/marketing?source=spring").await;
        assert_eq!(status, 422, "{body}");
        assert!(body.contains("MARKETING_ROUTE_REQUEST_INVALID"), "{body}");

        server.abort();
        assert_eq!(
            probe.seen.lock().unwrap().clone(),
            vec!["workspace".to_owned(), "detail:candidate-1".to_owned()]
        );
    }
}
