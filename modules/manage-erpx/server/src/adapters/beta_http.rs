//! Owner-local HTTP ingress for the retained Work beta paths.
//!
//! Routes are the exact browser paths `betaHandler("beta")` still serves
//! under the Work Sociales allowlist: `GET home|meta|suggestions` and
//! `POST agent-replies/{id}`. Transport mirrors TS: GETs read the query
//! with first-value semantics, POST runs `betaBody` first (origin-if-
//! present, 24000-byte cap, `422 INVALID_JSON`), then the
//! `/^[a-zA-Z0-9:_.-]{8,120}$/` Idempotency-Key rule, then the command.
//! Envelope is `{data}` like the TS `canonicalDestinationLinks({data})`
//! wrapper (href rewriting stays a composition/gateway concern). Session
//! and every backing fact (home posts, people, drafts, tasks, suggestions,
//! agent retry) stay behind [`BetaHttpBackend`]: those rows are owned by
//! collaboration/operations/organization, not by this crate.
use crate::domain::beta_feed::{
    BetaHomeFilter, BetaHomeQuery, MAX_BODY, assemble_meta, command_key_required, parse_home_query,
    parse_suggestions_query, valid_command_key,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type BetaHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum BetaHttpCommand {
    HomePostView { id: String },
    HomeFeed { filter: BetaHomeFilter },
    Meta,
    Suggestions { trigger: String, q: String },
    AgentReplyRetry { id: String, key: String },
}

pub struct BetaHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: BetaHttpCommand,
}

#[derive(Clone, Debug)]
pub struct BetaHttpResponse {
    pub data: Value,
}

impl BetaHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait BetaHttpBackend: Send + Sync {
    /// For `Meta`, `data` is the facts object consumed by
    /// [`assemble_meta`]; for `HomePostView`, the single post view (the
    /// handler wraps it in an array, mirroring TS).
    fn execute<'a>(&'a self, request: BetaHttpRequest<'a>) -> BetaHttpFuture<'a, BetaHttpResponse>;
}

pub struct BetaHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn BetaHttpBackend>,
}

struct BetaHttpState {
    targets: BTreeMap<(String, String), BetaHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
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
        "BETA_CONFIGURATION_INVALID",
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
        && slug.len() <= 128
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
    // TS betaBody answers 413 INPUT_TOO_LARGE; no FailureKind maps to 413.
    let status = if error.code == "INPUT_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status(error.kind)
    };
    (
        status,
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
    state: &'a BetaHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a BetaHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_origin(target: &BetaHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| -> u8 { (bytes[at] as char).to_digit(16).unwrap_or(0) as u8 };
                out.push(hex(index + 1) * 16 + hex(index + 2));
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn query_pairs(request: &Request) -> Vec<(String, String)> {
    request
        .uri()
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

fn beta_http_state(targets: Vec<BetaHttpTarget>) -> Result<Arc<BetaHttpState>, BusinessError> {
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
    Ok(Arc::new(BetaHttpState { targets: configured }))
}

pub fn beta_http_router(targets: Vec<BetaHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/beta/home", get(read_home))
        .route("/api/v1/holdings/{holding_slug}/beta/meta", get(read_meta))
        .route(
            "/api/v1/holdings/{holding_slug}/beta/suggestions",
            get(read_suggestions),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/agent-replies/{id}",
            post(command_agent_reply),
        )
        .with_state(beta_http_state(targets)?))
}

/// Option A: same targets and validation as [`beta_http_router`],
/// WITHOUT the `GET beta/home` route. Composition mounts this
/// variant so collaboration `beta_router` remains the sole owner of
/// `beta/home`; mounting both full routers panics on the duplicate
/// path.
pub fn beta_http_router_no_home(targets: Vec<BetaHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/beta/meta", get(read_meta))
        .route(
            "/api/v1/holdings/{holding_slug}/beta/suggestions",
            get(read_suggestions),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/agent-replies/{id}",
            post(command_agent_reply),
        )
        .with_state(beta_http_state(targets)?))
}

async fn execute(
    target: &BetaHttpTarget,
    headers: &HeaderMap,
    command: BetaHttpCommand,
) -> Result<Value, BusinessError> {
    let reply = target
        .backend
        .execute(BetaHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            command,
        })
        .await?;
    Ok(reply.data)
}

fn too_large() -> BusinessError {
    BusinessError::invalid("INPUT_TOO_LARGE", "Please shorten your request.")
}

async fn read_home(
    State(state): State<Arc<BetaHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let pairs = query_pairs(&request);
        let query = parse_home_query(&pairs)?;
        let headers = request.headers().clone();
        let data = match query {
            BetaHomeQuery::PostView(id) => {
                let view = execute(target, &headers, BetaHttpCommand::HomePostView { id }).await?;
                serde_json::json!([view])
            }
            BetaHomeQuery::Feed(filter) => {
                execute(target, &headers, BetaHttpCommand::HomeFeed { filter }).await?
            }
        };
        Ok::<Value, BusinessError>(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn read_meta(
    State(state): State<Arc<BetaHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let headers = request.headers().clone();
        let facts = execute(target, &headers, BetaHttpCommand::Meta).await?;
        Ok::<Value, BusinessError>(assemble_meta(&facts))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn read_suggestions(
    State(state): State<Arc<BetaHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let pairs = query_pairs(&request);
        let (trigger, q) = parse_suggestions_query(&pairs)?;
        let headers = request.headers().clone();
        execute(
            target,
            &headers,
            BetaHttpCommand::Suggestions { trigger, q },
        )
        .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn command_agent_reply(
    State(state): State<Arc<BetaHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        // TS order: betaBody (origin, size, JSON) before the key rule.
        ensure_origin(target, request.headers())?;
        if let Some(length) = unique_header(request.headers(), header::CONTENT_LENGTH)?
            && length.parse::<usize>().is_ok_and(|value| value > MAX_BODY)
        {
            return Err(too_large());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| too_large())?;
        // Body content is unused by agent-replies, but TS parses it first.
        let _: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let key = unique_header(&headers, KEY_HEADER)?
            .unwrap_or("")
            .to_owned();
        if !valid_command_key(&key) {
            return Err(command_key_required());
        }
        execute(
            target,
            &headers,
            BetaHttpCommand::AgentReplyRetry { id, key },
        )
        .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl BetaHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: BetaHttpRequest<'a>,
        ) -> BetaHttpFuture<'a, BetaHttpResponse> {
            Box::pin(async move {
                let seen = &self.seen;
                let data = match &request.command {
                    BetaHttpCommand::HomePostView { id } => {
                        seen.lock().unwrap().push(format!("view:{id}"));
                        serde_json::json!({"id": id, "href": "/posts/p1"})
                    }
                    BetaHttpCommand::HomeFeed { filter } => {
                        seen.lock().unwrap().push(format!(
                            "feed:{}:{}:{}",
                            filter.tag.as_deref().unwrap_or(""),
                            filter.following,
                            filter.limit.unwrap_or(0)
                        ));
                        serde_json::json!([{"id": "p1"}])
                    }
                    BetaHttpCommand::Meta => {
                        seen.lock().unwrap().push("meta".into());
                        serde_json::json!({
                            "companyId": "c1", "userId": "u1", "assignmentId": "a1", "base": "/work",
                            "people": [{"user_id": "u2", "legal_name": "Ada", "branch_id": null}],
                            "branches": [], "audiences": [], "projects": [], "drafts": [], "tasks": []
                        })
                    }
                    BetaHttpCommand::Suggestions { trigger, q } => {
                        seen.lock().unwrap().push(format!("suggest:{trigger}:{q}"));
                        serde_json::json!([{"label": "Ada"}])
                    }
                    BetaHttpCommand::AgentReplyRetry { id, key } => {
                        seen.lock().unwrap().push(format!("retry:{id}:{key}"));
                        serde_json::json!({"id": id, "state": "queued"})
                    }
                };
                Ok(BetaHttpResponse { data })
            })
        }
    }

    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        let router = beta_http_router(vec![BetaHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }
    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value) {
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
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }
    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    }
    fn post_agent(body: &str, headers: &[(&str, &str)]) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/beta/agent-replies/reply-1 HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (name, value) in headers {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[tokio::test]
    async fn home_meta_suggestions_route_and_validate() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body) = http(
            addr,
            &get("/api/v1/holdings/acme/beta/home?tag=NEWS&filter=following&limit=5"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!([{"id": "p1"}]));
        let (status, body) = http(addr, &get("/api/v1/holdings/acme/beta/home?post=p1")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["id"], "p1");
        let (status, body) = http(addr, &get("/api/v1/holdings/acme/beta/meta")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["people"][0]["name"], "Ada");
        assert_eq!(body["data"]["handoffContext"]["companyId"], "c1");
        let (status, body) = http(
            addr,
            &get("/api/v1/holdings/acme/beta/suggestions?trigger=%40&q=ad"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["label"], "Ada");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "feed:news:true:5".to_owned(),
                "view:p1".to_owned(),
                "meta".to_owned(),
                "suggest:@:ad".to_owned(),
            ]
        );
        for (path, message) in [
            (
                "/api/v1/holdings/acme/beta/home?limit=21",
                "Number must be less than or equal to 20",
            ),
            (
                "/api/v1/holdings/acme/beta/home?before=0",
                "Number must be greater than 0",
            ),
            ("/api/v1/holdings/acme/beta/suggestions?q=x", "Required"),
        ] {
            let (status, body) = http(addr, &get(path)).await;
            assert_eq!(status, 422, "{path}");
            assert_eq!(body["error"]["code"], "VALIDATION_FAILED", "{path}");
            assert_eq!(body["error"]["message"], message, "{path}");
        }
    }

    #[tokio::test]
    async fn agent_reply_body_then_key_order_matches_ts() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // Invalid JSON beats a missing key (betaBody runs first).
        let (status, body) = http(addr, &post_agent("{nope", &[])).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        assert_eq!(body["error"]["message"], "Provide a JSON request.");
        // Empty body is invalid JSON in TS (JSON.parse("")).
        let (status, body) =
            http(addr, &post_agent("", &[("Idempotency-Key", "valid-key-1")])).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        // Oversized body.
        let big = "x".repeat(MAX_BODY + 1);
        let (status, body) = http(
            addr,
            &post_agent(&big, &[("Idempotency-Key", "valid-key-1")]),
        )
        .await;
        assert_eq!(status, 413);
        assert_eq!(body["error"]["code"], "INPUT_TOO_LARGE");
        // Key rule after a valid body.
        for key in ["short", "has space!!"] {
            let (status, body) = http(addr, &post_agent("{}", &[("Idempotency-Key", key)])).await;
            assert_eq!(status, 422, "{key}");
            assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
            assert_eq!(body["error"]["message"], "Provide an Idempotency-Key.");
        }
        let (status, body) = http(
            addr,
            &post_agent("{}", &[("Idempotency-Key", "valid-key-1")]),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["state"], "queued");
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["retry:reply-1:valid-key-1".to_owned()]
        );
        // Foreign origin fails before the backend.
        let (status, body) = http(
            addr,
            &post_agent(
                "{}",
                &[
                    ("Idempotency-Key", "valid-key-1"),
                    ("Origin", "https://evil.example.test"),
                ],
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    }
}
