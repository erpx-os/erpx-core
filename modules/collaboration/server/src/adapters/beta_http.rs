//! Native HTTP ingress for the retained beta reads: `GET home`,
//! `GET posts/{id}/task-source`, `POST posts/{id}/task` and
//! `POST posts/{id}/ai-drafts`.
//!
//! Routes are the exact browser paths the TS `betaHandler` still serves
//! (`beta/[[...path]]` plus `posts/[id]/task-source`, `posts/[id]/task`
//! and `posts/[id]/ai-drafts`).
//! Transport mirrors TS: GETs read the query with first-value semantics;
//! the POST runs the `betaBody` order first (origin-if-present, 24000-byte
//! cap with `413 INPUT_TOO_LARGE`, `422 INVALID_JSON`), then the
//! Idempotency-Key rule, then the backend. The envelope is `{data}` with
//! `private, no-store` like the TS wrapper, and success payloads pass
//! through the same `canonicalDestinationLinks` rewriting. Session and actor facts stay
//! behind [`BetaBackend`]; [`crate::adapters::beta_pg::PgBetaBackend`] is
//! the Postgres owner implementation. The `ai-drafts` port keeps the
//! fail-closed default until composition binds the agent provider port
//! (provider capture plus usage reservation are cross-owner).
use crate::adapters::collaboration_work_http::canonical_destination_links;
use crate::adapters::http_ingress::{bounded, error_response, unique_header, valid_origin};
use crate::domain::beta_reads::{
    AiDraftRequest, BetaHomeQuery, MAX_BODY, command_key_required, parse_ai_request,
    parse_home_query, parse_task_source_query, valid_command_key,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type BetaFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Actor facts the gateway injects for one registered Holding. The router
/// never mints a Company, user or assignment from wire data alone beyond
/// these explicit context headers (see the Postgres backend).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BetaActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub struct BetaHomeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: BetaHomeQuery,
}

pub struct BetaTaskSourceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub comment_ids: Vec<String>,
}

pub struct BetaTaskRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub key: &'a str,
    pub input: Value,
}

/// One AI draft creation (`POST posts/{post_id}/ai-drafts`). `input` is the
/// already-validated [`AiDraftRequest`], mirroring the TS application order
/// (key rule, then schema parse, then the service call).
pub struct BetaAiDraftRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub key: &'a str,
    pub input: AiDraftRequest,
}

/// Composition-owned session, scope and owner-unit adapter. The router
/// never resolves a session or invents Company/member authority.
pub trait BetaBackend: Send + Sync {
    fn home<'a>(&'a self, request: BetaHomeRequest<'a>) -> BetaFuture<'a, Value>;
    fn task_source<'a>(&'a self, request: BetaTaskSourceRequest<'a>) -> BetaFuture<'a, Value>;
    fn task<'a>(&'a self, request: BetaTaskRequest<'a>) -> BetaFuture<'a, Value>;

    /// AI draft creation for `POST posts/{post_id}/ai-drafts`. The default
    /// stays fail-closed: provider capture and usage reservation belong to
    /// the agent owner port, which composition binds before this can serve.
    fn ai_draft<'a>(&'a self, _request: BetaAiDraftRequest<'a>) -> BetaFuture<'a, Value> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE",
                "The native Social AI draft service is unavailable.",
            ))
        })
    }
}

#[derive(Clone)]
pub struct BetaHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BetaBackend>,
}

pub struct BetaHttpState {
    targets: BTreeMap<(String, String), BetaHttpTarget>,
}

impl BetaHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<BetaHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "BETA_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

/// TS `betaBody` origin rule: absent is allowed, present must match.
fn ensure_origin(target: &BetaHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

fn beta_error(error: BusinessError) -> Response {
    // TS betaBody answers 413 INPUT_TOO_LARGE; no FailureKind maps to 413.
    // TS reserve phase answers 429 AI_LIMIT (social-ai.ts); reserve_failure
    // carries it as InvalidInput, which would otherwise map to 422.
    let status = match error.code {
        "INPUT_TOO_LARGE" => Some(StatusCode::PAYLOAD_TOO_LARGE),
        "AI_LIMIT" => Some(StatusCode::TOO_MANY_REQUESTS),
        _ => None,
    };
    if let Some(status) = status {
        return (
            status,
            Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
        )
            .into_response();
    }
    error_response(error)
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
                // Match URLSearchParams: only a valid hex pair decodes;
                // an invalid sequence such as "%zz" stays literal.
                let hex = |at: usize| (bytes[at] as char).to_digit(16);
                match (hex(index + 1), hex(index + 2)) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi as u8 * 16 + lo as u8);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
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

pub fn beta_router(targets: Vec<BetaHttpTarget>) -> Result<Router, BusinessError> {
    let state = BetaHttpState::new(targets)?;
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/beta/home", get(read_home))
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/task-source",
            get(read_task_source),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/task",
            post(create_task),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/ai-drafts",
            post(create_ai_draft),
        )
        .with_state(Arc::new(state)))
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
        let query = parse_home_query(&query_pairs(&request))?;
        let headers = request.headers().clone();
        target
            .backend
            .home(BetaHomeRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => beta_error(error),
    }
}

async fn read_task_source(
    State(state): State<Arc<BetaHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let comment_ids = parse_task_source_query(&query_pairs(&request));
        let headers = request.headers().clone();
        target
            .backend
            .task_source(BetaTaskSourceRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
                comment_ids,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => beta_error(error),
    }
}

async fn create_task(
    State(state): State<Arc<BetaHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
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
        let input: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let key = unique_header(&headers, KEY_HEADER)?
            .unwrap_or("")
            .to_owned();
        if !valid_command_key(&key) {
            return Err(command_key_required());
        }
        target
            .backend
            .task(BetaTaskRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
                key: &key,
                input,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => beta_error(error),
    }
}

/// AI draft creation. Mirrors the TS `betaHandler("ai-drafts")` order:
/// `betaBody` (origin-if-present, 24000-byte cap, JSON) first, then the
/// Idempotency-Key rule, then the `aiRequestSchema` parse, then the port.
async fn create_ai_draft(
    State(state): State<Arc<BetaHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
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
        let raw: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let key = unique_header(&headers, KEY_HEADER)?
            .unwrap_or("")
            .to_owned();
        if !valid_command_key(&key) {
            return Err(command_key_required());
        }
        let input = parse_ai_request(&raw)?;
        target
            .backend
            .ai_draft(BetaAiDraftRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
                key: &key,
                input,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => beta_error(error),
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

    impl BetaBackend for Probe {
        fn home<'a>(&'a self, request: BetaHomeRequest<'a>) -> BetaFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                let data = match &request.query {
                    BetaHomeQuery::PostView(id) => {
                        seen.lock().unwrap().push(format!("view:{id}"));
                        serde_json::json!([{"id": id}])
                    }
                    BetaHomeQuery::Feed(filter) => {
                        seen.lock().unwrap().push(format!(
                            "feed:{}:{}:{}",
                            filter.tag.as_deref().unwrap_or(""),
                            filter.following,
                            filter.limit.unwrap_or(0)
                        ));
                        serde_json::json!([{"id": "p1"}])
                    }
                };
                Ok(data)
            })
        }

        fn task_source<'a>(&'a self, request: BetaTaskSourceRequest<'a>) -> BetaFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!(
                    "source:{}:{}",
                    request.post_id,
                    request.comment_ids.len()
                ));
                Ok(serde_json::json!({"post": {"id": request.post_id}, "hash": "h"}))
            })
        }

        fn task<'a>(&'a self, request: BetaTaskRequest<'a>) -> BetaFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock()
                    .unwrap()
                    .push(format!("task:{}:{}", request.post_id, request.key));
                Ok(serde_json::json!({"id": "t1", "state": "open", "existing": true}))
            })
        }

        fn ai_draft<'a>(&'a self, request: BetaAiDraftRequest<'a>) -> BetaFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                let kind = match request.input.kind {
                    crate::domain::beta_reads::AiDraftKind::Summary => "summary",
                    crate::domain::beta_reads::AiDraftKind::Task => "task",
                };
                seen.lock().unwrap().push(format!(
                    "ai:{}:{}:{}:{}",
                    request.post_id,
                    kind,
                    request.input.comment_ids.len(),
                    request.key
                ));
                Ok(serde_json::json!({"id": "d1", "state": "ready", "kind": kind}))
            })
        }
    }

    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        start_backend(Arc::new(Probe { seen })).await
    }

    async fn start_backend(backend: Arc<dyn BetaBackend>) -> std::net::SocketAddr {
        let router = beta_router(vec![BetaHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value, String) {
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
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    }

    fn post_task(body: &str, key: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/posts/p1/task HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[tokio::test]
    async fn home_task_source_and_task_route() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, _) = http(
            addr,
            &get("/api/v1/holdings/acme/beta/home?tag=NEWS&filter=following&limit=5"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!([{"id": "p1"}]));
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/beta/home?post=p9")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!([{"id": "p9"}]));
        let (status, body, _) = http(
            addr,
            &get("/api/v1/holdings/acme/posts/p1/task-source?commentId=c2&commentId=c1"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["hash"], "h");
        let (status, body, text) = http(addr, &post_task("{}", Some("task-key-0001"))).await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body["data"]["existing"], true);
        assert!(text.contains("private, no-store"));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "feed:news:true:5".to_owned(),
                "view:p9".to_owned(),
                "source:p1:2".to_owned(),
                "task:p1:task-key-0001".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn task_post_validates_body_before_key() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, _) = http(addr, &post_task("not-json", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        let (status, body, _) = http(addr, &post_task("{}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(body["error"]["message"], "Provide an Idempotency-Key.");
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/beta/home?limit=21")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn origin_mismatch_and_unknown_holding_fail_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let raw = "GET /api/v1/holdings/acme/beta/home HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let raw = "GET /api/v1/holdings/other/beta/home HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
        assert!(
            beta_router(vec![BetaHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "http://acme.example.test".into(),
                backend: Arc::new(Probe {
                    seen: Arc::new(Mutex::new(Vec::new()))
                }),
            }])
            .is_err()
        );
    }

    #[test]
    fn percent_decode_keeps_invalid_sequences_literal() {
        // URLSearchParams leaves "%zz", "%2z" and a trailing "%2" as-is,
        // decodes valid hex pairs, and turns '+' into a space.
        assert_eq!(percent_decode("%zz%2z%2%41a+b"), "%zz%2z%2Aa b");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("%74ag"), "tag");
    }

    fn raw_body(text: &str) -> &str {
        text.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    #[tokio::test]
    async fn exact_success_error_bodies_and_size_boundary() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;

        let (status, _, text) = http(
            addr,
            &get("/api/v1/holdings/acme/beta/home?tag=NEWS&filter=following&limit=5"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(raw_body(&text), "{\"data\":[{\"id\":\"p1\"}]}");
        let (status, _, text) = http(addr, &get("/api/v1/holdings/acme/beta/home?post=p9")).await;
        assert_eq!(status, 200);
        assert_eq!(raw_body(&text), "{\"data\":[{\"id\":\"p9\"}]}");
        let (status, body, _) = http(
            addr,
            &get("/api/v1/holdings/acme/posts/p1/task-source?commentId=c2&commentId=c1"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"post": {"id": "p1"}, "hash": "h"}})
        );
        let (status, body, _) = http(addr, &post_task("{}", Some("task-key-0001"))).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"id": "t1", "state": "open", "existing": true}})
        );

        // betaBody order: size and JSON run before the Idempotency-Key rule.
        let (status, _, text) = http(addr, &post_task("not-json", None)).await;
        assert_eq!(status, 422);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"INVALID_JSON\",\"message\":\"Provide a JSON request.\"}}"
        );
        let (status, _, text) = http(addr, &post_task("", Some("task-key-0001"))).await;
        assert_eq!(status, 422);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"INVALID_JSON\",\"message\":\"Provide a JSON request.\"}}"
        );
        let (status, _, text) = http(addr, &post_task("{}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Provide an Idempotency-Key.\"}}"
        );
        // 24001 bytes with no key still fails 413 first (TS `> 24000`).
        let oversize = format!("{{\"a\":\"{}\"}}", "x".repeat(23_995));
        assert_eq!(oversize.len(), 24_003);
        let (status, _, text) = http(addr, &post_task(&oversize, None)).await;
        assert_eq!(status, 413);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"INPUT_TOO_LARGE\",\"message\":\"Please shorten your request.\"}}"
        );
        // Exactly 24000 bytes is accepted.
        let exact = format!("{{\"a\":\"{}\"}}", "x".repeat(23_992));
        assert_eq!(exact.len(), MAX_BODY);
        let (status, body, _) = http(addr, &post_task(&exact, Some("task-key-0001"))).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["existing"], true);

        // Origin is checked before the body and the key, as in betaBody.
        let raw = "POST /api/v1/holdings/acme/posts/p1/task HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Type: application/json\r\nContent-Length: 8\r\nConnection: close\r\n\r\nnot-json";
        let (status, _, text) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}"
        );

        let (status, _, text) = http(addr, &get("/api/v1/holdings/other/beta/home")).await;
        assert_eq!(status, 404);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}"
        );

        for (query, message) in [
            ("limit=21", "Number must be less than or equal to 20"),
            ("limit=0", "Number must be greater than or equal to 1"),
            ("limit=abc", "Expected number, received nan"),
        ] {
            let (status, _, text) = http(
                addr,
                &get(&format!("/api/v1/holdings/acme/beta/home?{query}")),
            )
            .await;
            assert_eq!(status, 422, "{query}");
            assert_eq!(
                raw_body(&text),
                format!(
                    "{{\"error\":{{\"code\":\"VALIDATION_FAILED\",\"message\":\"{message}\"}}}}"
                ),
                "{query}"
            );
        }

        // First-value query reads; invalid percent sequences stay literal.
        for path in [
            "/api/v1/holdings/acme/beta/home?tag=%zz&limit=1",
            "/api/v1/holdings/acme/beta/home?tag=ONE&tag=two&limit=1",
            "/api/v1/holdings/acme/beta/home?tag=caf%C3%A9&limit=1",
        ] {
            let (status, _, _) = http(addr, &get(path)).await;
            assert_eq!(status, 200, "{path}");
        }

        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "feed:news:true:5".to_owned(),
                "view:p9".to_owned(),
                "source:p1:2".to_owned(),
                "task:p1:task-key-0001".to_owned(),
                "task:p1:task-key-0001".to_owned(),
                "feed:%zz:false:1".to_owned(),
                "feed:one:false:1".to_owned(),
                "feed:café:false:1".to_owned(),
            ]
        );
    }

    struct LinkBackend;

    impl BetaBackend for LinkBackend {
        fn home<'a>(&'a self, _request: BetaHomeRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move {
                Ok(serde_json::json!([{
                    "id": "p9",
                    "title": "/staff-tasks/t1",
                    "linkedSources": [
                        {"kind": "staff_task", "href": "/staff-tasks/t1"},
                        {"kind": "staff_project", "href": "/projects/p9"},
                        {"kind": "staff_project", "href": "/projects/p%209"},
                    ],
                    "source_href": "/staff-tasks/t2?x=1#frag",
                    "apiHref": "/api/v1/holdings/acme/beta/home",
                }]))
            })
        }

        fn task_source<'a>(&'a self, request: BetaTaskSourceRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move {
                Ok(serde_json::json!({
                    "post": {"id": request.post_id, "href": "/projects/p9"},
                    "sources": [],
                    "hash": "h",
                    "commentIds": [],
                }))
            })
        }

        fn task<'a>(&'a self, _request: BetaTaskRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move {
                Ok(serde_json::json!({"id": "t1", "state": "open", "existing": true}))
            })
        }
    }

    #[tokio::test]
    async fn success_hrefs_are_canonicalized_like_beta_handler() {
        // TS `betaHandler` wraps every payload in
        // `canonicalDestinationLinks({ data })`: only string values under
        // href-like keys change, and the owner record paths the Postgres
        // backend emits gain their routed prefix and default section.
        let addr = start_backend(Arc::new(LinkBackend)).await;
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/beta/home?post=p9")).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": [{
                "id": "p9",
                "title": "/staff-tasks/t1",
                "linkedSources": [
                    {"kind": "staff_task", "href": "/projects-routines/tasks/t1/overview"},
                    {"kind": "staff_project", "href": "/projects-routines/projects/p9/overview"},
                    {"kind": "staff_project", "href": "/projects-routines/projects/p%209/overview"},
                ],
                "source_href": "/projects-routines/tasks/t2/overview?x=1#frag",
                "apiHref": "/api/v1/holdings/acme/beta/home",
            }]})
        );
        let (status, body, _) =
            http(addr, &get("/api/v1/holdings/acme/posts/p1/task-source")).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {
                "post": {"id": "p1", "href": "/projects-routines/projects/p9/overview"},
                "sources": [],
                "hash": "h",
                "commentIds": [],
            }})
        );
        let (status, body, _) = http(addr, &post_task("{}", Some("task-key-0001"))).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": {"id": "t1", "state": "open", "existing": true}})
        );
    }

    struct ConflictBackend;

    impl BetaBackend for ConflictBackend {
        fn home<'a>(&'a self, _request: BetaHomeRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(conflict()) })
        }

        fn task_source<'a>(&'a self, _request: BetaTaskSourceRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(conflict()) })
        }

        fn task<'a>(&'a self, _request: BetaTaskRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(conflict()) })
        }
    }

    fn conflict() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "SOURCE_CHANGED",
            "A selected comment is unavailable. Review the conversation again.",
        )
    }

    #[tokio::test]
    async fn backend_conflict_error_body_is_exact() {
        let addr = start_backend(Arc::new(ConflictBackend)).await;
        let (status, _, text) = http(
            addr,
            &get("/api/v1/holdings/acme/posts/p1/task-source?commentId=c1"),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"SOURCE_CHANGED\",\"message\":\"A selected comment is unavailable. Review the conversation again.\"}}"
        );
    }

    fn post_ai(body: &str, key: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/posts/p1/ai-drafts HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[tokio::test]
    async fn ai_draft_route_validates_body_then_key_then_schema() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // Invalid JSON wins over the missing key (betaBody order).
        let (status, body, _) = http(addr, &post_ai("not-json", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        // Valid JSON without a key: the key rule fires before the schema.
        let (status, body, _) = http(addr, &post_ai("{\"kind\":\"bogus\"}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        // With a key, the schema decides.
        let (status, body, _) =
            http(addr, &post_ai("{\"kind\":\"bogus\"}", Some("ai-key-00001"))).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(
            body["error"]["message"],
            "Invalid enum value. Expected 'summary' | 'task'."
        );
        let payload = "{\"kind\":\"task\",\"commentIds\":[\"c2\",\"c1\"]}";
        let (status, body, text) = http(addr, &post_ai(payload, Some("ai-key-00001"))).await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body["data"]["state"], "ready");
        assert_eq!(body["data"]["kind"], "task");
        assert!(text.contains("private, no-store"));
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["ai:p1:task:2:ai-key-00001".to_owned()]
        );
    }

    #[tokio::test]
    async fn ai_draft_default_port_fails_closed() {
        let addr = start_backend(Arc::new(ConflictBackend)).await;
        let payload = "{\"kind\":\"summary\"}";
        let (status, body, _) = http(addr, &post_ai(payload, Some("ai-key-00001"))).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE");
    }

    struct LimitBackend;

    impl BetaBackend for LimitBackend {
        fn home<'a>(&'a self, _request: BetaHomeRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(crate::public::social_ai::reserve_failure()) })
        }

        fn task_source<'a>(&'a self, _request: BetaTaskSourceRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(crate::public::social_ai::reserve_failure()) })
        }

        fn task<'a>(&'a self, _request: BetaTaskRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(crate::public::social_ai::reserve_failure()) })
        }

        fn ai_draft<'a>(&'a self, _request: BetaAiDraftRequest<'a>) -> BetaFuture<'a, Value> {
            Box::pin(async move { Err(crate::public::social_ai::reserve_failure()) })
        }
    }

    #[tokio::test]
    async fn ai_draft_limit_error_maps_to_429() {
        // TS reserve phase: BusinessRuleError(429, "AI_LIMIT", ...). The
        // Rust reserve_failure carries InvalidInput, so beta_error must
        // map the code to 429 instead of the InvalidInput 422.
        let addr = start_backend(Arc::new(LimitBackend)).await;
        let payload = "{\"kind\":\"summary\"}";
        let (status, body, text) = http(addr, &post_ai(payload, Some("ai-key-00001"))).await;
        assert_eq!(status, 429);
        assert_eq!(body["error"]["code"], "AI_LIMIT");
        assert_eq!(
            raw_body(&text),
            "{\"error\":{\"code\":\"AI_LIMIT\",\"message\":\"AI quota or request limit reached, or the source changed. Continue manually or try again later.\"}}"
        );
    }
}
