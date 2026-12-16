//! Native HTTP ingress for `POST posts/{post_id}/ai-drafts` (R3 slice).
//!
//! The exact browser path the retained TS route
//! `products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/posts/[id]/ai-drafts/route.ts`
//! serves as `POST = betaHandler("ai-drafts")`. Transport mirrors TS in
//! order: registered-target lookup (404 `NOT_FOUND`), `betaBody`
//! origin-if-present (403 `ORIGIN_FORBIDDEN`), 24000-byte cap
//! (413 `INPUT_TOO_LARGE`, Content-Length pre-check included), JSON
//! parse (422 `INVALID_JSON`), then the domain command rule
//! (Idempotency-Key 422 `COMMAND_KEY_REQUIRED`, `aiRequestSchema` 422
//! `VALIDATION_FAILED`; see [`crate::domain::native_r3_post_ai_drafts`]).
//! Success answers the `{data}` envelope with `private, no-store` after
//! the same `canonicalDestinationLinks` rewriting as the TS wrapper.
//!
//! Execution stays behind the landed orchestration: the backend is the
//! existing [`BetaBackend`] trait, whose `ai_draft` the Postgres owner
//! (`PgBetaBackend`) implements (source snapshot SQL, prior-draft
//! replay, roster probe) and whose default port stays fail-closed 503
//! `SOCIAL_AI_DRAFT_PORT_UNAVAILABLE` until composition binds the agent
//! provider port. This router never reserves usage or calls a provider.
use crate::adapters::beta_http::{BetaAiDraftRequest, BetaBackend};
use crate::adapters::beta_pg::{BetaAiDraftPort, BetaTaskCreator, PgBetaBackend};
use crate::adapters::collaboration_work_http::canonical_destination_links;
use crate::adapters::http_ingress::{bounded, error_response, unique_header, valid_origin};
use crate::domain::native_r3_post_ai_drafts::{
    MAX_BODY, parse_command, port_unavailable, status_for_code,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

#[derive(Clone)]
pub struct PostAiDraftsTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BetaBackend>,
}

impl PostAiDraftsTarget {
    /// Seam preparation for composition: build the Postgres backend
    /// with the agent ai-draft port bound. The task creator attaches
    /// first (`with_task_creator(...).ai_port(...)`) so binding the
    /// port never resets it to `None` the way the
    /// `PgBetaBackend::with_ai_port` constructor does; pass `None`
    /// only when no task route shares this backend instance.
    pub fn with_ai_port(
        host: String,
        holding_slug: String,
        origin: String,
        pool: DatabasePool,
        task_creator: Option<Arc<dyn BetaTaskCreator>>,
        ai_port: Arc<dyn BetaAiDraftPort>,
    ) -> Self {
        let backend = match task_creator {
            Some(creator) => PgBetaBackend::with_task_creator(pool, creator).ai_port(ai_port),
            None => PgBetaBackend::with_ai_port(pool, ai_port),
        };
        Self {
            host,
            holding_slug,
            origin,
            backend: Arc::new(backend),
        }
    }
}

pub struct PostAiDraftsState {
    targets: BTreeMap<(String, String), PostAiDraftsTarget>,
}

impl PostAiDraftsState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<PostAiDraftsTarget>) -> Result<Self, BusinessError> {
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
                    "POST_AI_DRAFTS_CONFIGURATION_INVALID",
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
    state: &'a PostAiDraftsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PostAiDraftsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// TS `betaBody` origin rule: absent is allowed, present must match.
fn ensure_origin(target: &PostAiDraftsTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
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

fn ai_draft_error(error: BusinessError) -> Response {
    if let Some(status) = status_for_code(error.code) {
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY);
        return (
            status,
            Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
        )
            .into_response();
    }
    error_response(error)
}

pub fn post_ai_drafts_router(targets: Vec<PostAiDraftsTarget>) -> Result<Router, BusinessError> {
    let state = PostAiDraftsState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/ai-drafts",
            post(create_ai_draft),
        )
        .with_state(Arc::new(state)))
}

fn too_large() -> BusinessError {
    BusinessError::invalid("INPUT_TOO_LARGE", "Please shorten your request.")
}

/// AI draft creation. Mirrors the TS `betaHandler("ai-drafts")` order:
/// `betaBody` (origin-if-present, 24000-byte cap, JSON) first, then the
/// Idempotency-Key rule and `aiRequestSchema` parse (domain), then the
/// backend. The trait default keeps the unbound port fail-closed.
async fn create_ai_draft(
    State(state): State<Arc<PostAiDraftsState>>,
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
        let command = parse_command(&post_id, &key, &raw)?;
        target
            .backend
            .ai_draft(BetaAiDraftRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &command.post_id,
                key: &command.key,
                input: command.request,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => ai_draft_error(error),
    }
}

/// The fail-closed port shape this router inherits from [`BetaBackend`]
/// while composition has not bound the agent provider port; named here
/// so the mount wiring can assert it stays unavailable, never fake.
pub fn unbound_port_error() -> BusinessError {
    port_unavailable()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::beta_http::{
        BetaFuture, BetaHomeRequest, BetaTaskRequest, BetaTaskSourceRequest,
    };
    use crate::domain::beta_reads::AiDraftKind;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::Value as JsonValue;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    fn unimplemented<'a>() -> BetaFuture<'a, JsonValue> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PROBE_UNIMPLEMENTED",
                "Probe route not used.",
            ))
        })
    }

    impl BetaBackend for Probe {
        fn home<'a>(&'a self, _request: BetaHomeRequest<'a>) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn task_source<'a>(
            &'a self,
            _request: BetaTaskSourceRequest<'a>,
        ) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn task<'a>(&'a self, _request: BetaTaskRequest<'a>) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn ai_draft<'a>(&'a self, request: BetaAiDraftRequest<'a>) -> BetaFuture<'a, JsonValue> {
            let seen = self.seen.clone();
            Box::pin(async move {
                let kind = match request.input.kind {
                    AiDraftKind::Summary => "summary",
                    AiDraftKind::Task => "task",
                };
                seen.lock().unwrap().push(format!(
                    "ai:{}:{}:{}:{}",
                    request.post_id,
                    kind,
                    request.input.comment_ids.len(),
                    request.key
                ));
                Ok(serde_json::json!({
                    "id": "d1",
                    "kind": kind,
                    "result": {"summary": "s", "citations": ["p1"]},
                }))
            })
        }
    }

    /// Implements only the required siblings: `ai_draft` keeps the trait
    /// fail-closed default.
    struct FailClosed;

    impl BetaBackend for FailClosed {
        fn home<'a>(&'a self, _request: BetaHomeRequest<'a>) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn task_source<'a>(
            &'a self,
            _request: BetaTaskSourceRequest<'a>,
        ) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn task<'a>(&'a self, _request: BetaTaskRequest<'a>) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }
    }

    /// Reserve phase exhausted: answers the TS `429 AI_LIMIT` shape.
    struct Limited;

    impl BetaBackend for Limited {
        fn home<'a>(&'a self, _request: BetaHomeRequest<'a>) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn task_source<'a>(
            &'a self,
            _request: BetaTaskSourceRequest<'a>,
        ) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn task<'a>(&'a self, _request: BetaTaskRequest<'a>) -> BetaFuture<'a, JsonValue> {
            unimplemented()
        }

        fn ai_draft<'a>(&'a self, _request: BetaAiDraftRequest<'a>) -> BetaFuture<'a, JsonValue> {
            Box::pin(async { Err(crate::adapters::wave2_posts_collab::social_ai::reserve_failure()) })
        }
    }

    async fn start_backend(backend: Arc<dyn BetaBackend>) -> std::net::SocketAddr {
        let router = post_ai_drafts_router(vec![PostAiDraftsTarget {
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

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, JsonValue, String) {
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
            serde_json::from_str(body).unwrap_or(JsonValue::Null),
            text,
        )
    }

    fn post(body: &str, key: Option<&str>) -> String {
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
    async fn creates_draft_through_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start_backend(Arc::new(Probe { seen: seen.clone() })).await;
        let (status, body, text) = http(
            addr,
            &post(
                "{\"kind\":\"summary\",\"commentIds\":[\"c1\"]}",
                Some("draft-key-0001"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body["data"]["id"], "d1");
        assert_eq!(body["data"]["kind"], "summary");
        assert!(text.contains("private, no-store"));
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["ai:p1:summary:1:draft-key-0001".to_owned()]
        );
    }

    #[tokio::test]
    async fn body_then_key_then_schema_order() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start_backend(Arc::new(Probe { seen: seen.clone() })).await;
        // Malformed JSON before the key rule (betaBody order).
        let (status, body, _) = http(addr, &post("not-json", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        // Key rule before the schema parse.
        let (status, body, _) = http(addr, &post("{\"kind\":\"bogus\"}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        // Schema parse after a valid key.
        let (status, body, _) =
            http(addr, &post("{\"kind\":\"bogus\"}", Some("draft-key-0001"))).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        // Oversize fails 413 before the key rule.
        let oversize = format!("{{\"a\":\"{}\"}}", "x".repeat(23_995));
        assert_eq!(oversize.len(), 24_003);
        let (status, body, _) = http(addr, &post(&oversize, None)).await;
        assert_eq!(status, 413);
        assert_eq!(body["error"]["code"], "INPUT_TOO_LARGE");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn origin_unknown_holding_and_unbound_port_fail_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start_backend(Arc::new(Probe { seen: seen.clone() })).await;
        let raw = "POST /api/v1/holdings/acme/posts/p1/ai-drafts HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\nIdempotency-Key: draft-key-0001\r\nConnection: close\r\n\r\n{}";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let raw = "POST /api/v1/holdings/other/posts/p1/ai-drafts HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\nIdempotency-Key: draft-key-0001\r\nConnection: close\r\n\r\n{}";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());

        // Without the agent provider port bound the route answers the
        // closed 503, never a fabricated draft.
        let closed = start_backend(Arc::new(FailClosed)).await;
        let (status, body, _) =
            http(closed, &post("{\"kind\":\"task\"}", Some("draft-key-0001"))).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE");
        assert_eq!(
            unbound_port_error().code,
            "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn reserve_limit_maps_to_429() {
        // The reserve phase carries AI_LIMIT as InvalidInput (422 by
        // kind); the router remaps it to the TS 429 like beta_http.
        let addr = start_backend(Arc::new(Limited)).await;
        let (status, body, _) =
            http(addr, &post("{\"kind\":\"task\"}", Some("draft-key-0001"))).await;
        assert_eq!(status, 429);
        assert_eq!(body["error"]["code"], "AI_LIMIT");
        assert_eq!(
            body["error"]["message"],
            "AI quota or request limit reached, or the source changed. \
             Continue manually or try again later."
        );
    }
}
