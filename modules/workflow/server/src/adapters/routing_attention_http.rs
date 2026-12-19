//! Owner-local HTTP ingress for the routing-attention read.
//!
//! Route is the exact browser path of the retained workplace route
//! (`GET /api/v1/holdings/{holdingSlug}/routing-attention`): transport mirrors
//! that route — `requireWorkContext(slug)` then
//! `routingAttention(actor, Object.fromEntries(searchParams))`, answered as
//! `Response.json({data}, Cache-Control: private, no-store)` with the shared
//! `{error:{code,message}}` mapping. `canonicalDestinationLinks` is a no-op on
//! this shape because no page/item field name ends in `Href`/`_href`. The query
//! is validated by [`RoutingQuery::parse`] (`422 ROUTING_QUERY_INVALID`)
//! before the backend runs; the application re-validates before its manager
//! gate. Session resolution, Company organization-management authority, owner
//! rows, flow access and flow resolution stay behind
//! [`RoutingAttentionHttpBackend`] (composition binds the existing
//! `RoutingAttentionPorts`); this router never mints an actor.
use crate::domain::routing_attention::RoutingQuery;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type RoutingAttentionHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum RoutingAttentionHttpCommand {
    Read { query: RoutingQuery },
}

pub struct RoutingAttentionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: RoutingAttentionHttpCommand,
}

#[derive(Clone, Debug)]
pub struct RoutingAttentionHttpResponse {
    pub data: Value,
}

impl RoutingAttentionHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait RoutingAttentionHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: RoutingAttentionHttpRequest<'a>,
    ) -> RoutingAttentionHttpFuture<'a, RoutingAttentionHttpResponse>;
}

pub struct RoutingAttentionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn RoutingAttentionHttpBackend>,
}

struct RoutingAttentionHttpState {
    targets: BTreeMap<(String, String), RoutingAttentionHttpTarget>,
}

fn malformed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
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
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ROUTING_ATTENTION_HTTP_CONFIGURATION_INVALID",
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
        if rest.is_empty()
            || rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
        {
            return false;
        }
        match rest.rsplit_once(':') {
            None => true,
            Some((host, "3443")) => host.ends_with(".erpx.localhost"),
            Some(_) => false,
        }
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}
fn bounded(body: Value) -> Response {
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
    state: &'a RoutingAttentionHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RoutingAttentionHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_origin(
    target: &RoutingAttentionHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(origin_forbidden());
    }
    Ok(())
}

/// Decode one `URLSearchParams` component (`+` is space, `%XX` is a byte,
/// a stray `%` stays literal, bytes decode as UTF-8 with replacement).
fn decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |offset: usize| {
                    (bytes[index + offset] as char)
                        .to_digit(16)
                        .map(|d| d as u8)
                };
                match (hex(1), hex(2)) {
                    (Some(high), Some(low)) => {
                        decoded.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Build the validated query from the raw query string exactly like
/// `Object.fromEntries(new URL(request.url).searchParams)` fed into
/// `routingQuerySchema` (missing fields default, last duplicate wins,
/// unknown fields stripped by the schema).
pub fn parse_routing_attention_query(query: Option<&str>) -> Result<RoutingQuery, BusinessError> {
    let mut object = serde_json::Map::new();
    if let Some(query) = query {
        for segment in query.split('&') {
            if segment.is_empty() {
                continue;
            }
            let (key, value) = match segment.split_once('=') {
                Some((key, value)) => (key, value),
                None => (segment, ""),
            };
            object.insert(
                decode_component(key),
                Value::String(decode_component(value)),
            );
        }
    }
    RoutingQuery::parse(&Value::Object(object))
}

pub fn routing_attention_http_router(
    targets: Vec<RoutingAttentionHttpTarget>,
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
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/routing-attention",
            get(read_routing_attention),
        )
        .with_state(Arc::new(RoutingAttentionHttpState {
            targets: configured,
        })))
}

async fn read_routing_attention(
    State(state): State<Arc<RoutingAttentionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let headers = request.headers().clone();
        let raw_query = request.uri().query().map(ToOwned::to_owned);
        let query = parse_routing_attention_query(raw_query.as_deref())?;
        target
            .backend
            .execute(RoutingAttentionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RoutingAttentionHttpCommand::Read { query },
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
    use crate::domain::routing_attention::FlowKind;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    }
    impl RoutingAttentionHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: RoutingAttentionHttpRequest<'a>,
        ) -> RoutingAttentionHttpFuture<'a, RoutingAttentionHttpResponse> {
            Box::pin(async move {
                match &request.command {
                    RoutingAttentionHttpCommand::Read { query } => {
                        self.seen.lock().unwrap().push(format!(
                            "{}:{}:{}",
                            query.kind.as_str(),
                            query.after,
                            query.limit
                        ));
                        if let Some(error) = self.fail.lock().unwrap().clone() {
                            return Err(error);
                        }
                        Ok(RoutingAttentionHttpResponse {
                            data: serde_json::json!({
                                "kind": query.kind.as_str(),
                                "items": [{
                                    "id": "a", "kind": query.kind.as_str(),
                                    "title": "Document a", "state": "draft",
                                    "blocker": "Choose primary", "action": "Approve",
                                    "team": "Company", "recordVersion": 3, "routeVersion": 1
                                }],
                                "nextAfter": null, "checkedAt": 42, "coverage": "named_flow"
                            }),
                        })
                    }
                }
            })
        }
    }

    fn target(
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    ) -> RoutingAttentionHttpTarget {
        RoutingAttentionHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen, fail }),
        }
    }
    async fn start(
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    ) -> std::net::SocketAddr {
        let router = routing_attention_http_router(vec![target(seen, fail)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }
    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            text.to_lowercase(),
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    }
    fn get(path: &str, headers: &[(&str, &str)]) -> String {
        let mut raw =
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n");
        for (name, value) in headers {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw
    }
    const PATH: &str = "/api/v1/holdings/acme/routing-attention";

    #[tokio::test]
    async fn read_envelope_is_data_only_with_defaults_and_query_passthrough() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone(), Arc::new(Mutex::new(None))).await;
        let (status, text, body) = http(addr, &get(PATH, &[])).await;
        assert_eq!(status, 200);
        assert!(text.contains("cache-control: private, no-store"));
        assert_eq!(body["data"]["kind"], "expense");
        assert_eq!(body["data"]["coverage"], "named_flow");
        assert_eq!(body["data"]["checkedAt"], 42);
        assert_eq!(body["data"]["nextAfter"], Value::Null);
        assert_eq!(body["data"]["items"][0]["id"], "a");
        assert_eq!(body["data"]["items"][0]["recordVersion"], 3);
        assert!(body.get("error").is_none());
        let (status, _, body) = http(
            addr,
            &get(
                &format!("{PATH}?kind=invoice&after=abc&limit=10&foo=bar"),
                &[("Origin", "https://acme.example.test")],
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["kind"], "invoice");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["expense::25", "invoice:abc:10"]
        );
    }

    #[tokio::test]
    async fn invalid_query_origin_and_target_fail_before_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone(), Arc::new(Mutex::new(None))).await;
        for suffix in ["?limit=0", "?limit=51", "?kind=bogus", "?limit=many"] {
            let (status, _, body) = http(addr, &get(&format!("{PATH}{suffix}"), &[])).await;
            assert_eq!(status, 422, "{suffix}");
            assert_eq!(body["error"]["code"], "ROUTING_QUERY_INVALID", "{suffix}");
        }
        let long = format!("{PATH}?after={}", "x".repeat(181));
        let (status, _, body) = http(addr, &get(&long, &[])).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "ROUTING_QUERY_INVALID");
        let (status, _, body) =
            http(addr, &get(PATH, &[("Origin", "https://evil.example.test")])).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, _, body) =
            http(addr, &get("/api/v1/holdings/other/routing-attention", &[])).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_errors_map_by_failure_kind() {
        let fail = Arc::new(Mutex::new(None));
        let addr = start(Arc::new(Mutex::new(Vec::new())), fail.clone()).await;
        *fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Forbidden,
            "ROUTING_MANAGER_REQUIRED",
            "Use an active Company organization-management assignment to inspect routing.",
        ));
        let (status, _, body) = http(addr, &get(PATH, &[])).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ROUTING_MANAGER_REQUIRED");
        *fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        ));
        let (status, _, body) = http(addr, &get(PATH, &[])).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    }

    #[test]
    fn duplicate_targets_are_configuration_invalid() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let error = routing_attention_http_router(vec![
            target(seen.clone(), fail.clone()),
            target(seen, fail),
        ])
        .err()
        .unwrap();
        assert_eq!(error.code, "ROUTING_ATTENTION_HTTP_CONFIGURATION_INVALID");
    }

    #[test]
    fn query_decoding_matches_url_search_params() {
        let query =
            parse_routing_attention_query(Some("kind=invoice&after=a%20b+c&limit=1&limit=2&&flag"))
                .unwrap();
        assert_eq!(query.kind, FlowKind::Invoice);
        assert_eq!(query.after, "a b c");
        assert_eq!(query.limit, 2);
        let query = parse_routing_attention_query(Some("after=%zz%2")).unwrap();
        assert_eq!(query.after, "%zz%2");
        assert_eq!(
            parse_routing_attention_query(None).unwrap(),
            RoutingQuery {
                kind: FlowKind::Expense,
                after: String::new(),
                limit: 25,
            }
        );
    }
}
