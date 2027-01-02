//! Owner-local axum ingress for the native release-acceptance writes.
//!
//! Transport facts only: exact registered Holding Host/Origin, one bounded
//! JSON body, one strict Idempotency-Key, and business-error mapping. The
//! composition backend resolves the Account session, Company scope and the
//! serializable owner unit behind [`ReleaseAcceptanceWriteHttpBackend`];
//! this router never mints an actor and contains no SQL. Routes mirror the
//! retained Next catch-all under `business-readiness/releases`: the GET
//! status (`Status` kind) assembles over the private reads in
//! `native_release_acceptance_read`; the four POSTs are the writes.

use crate::adapters::native_release_acceptance_write::application::{
    OP_EVIDENCE, OP_REVIEW, OP_REVOKE, OP_SUBMIT,
};
use crate::adapters::native_release_acceptance_write::domain::valid_id;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::{get, post}, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const KEY_LIMIT: usize = 180;

pub type ReleaseAcceptanceWriteHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The retained status read plus the four write commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleaseAcceptanceWriteKind {
    Status,
    Submit,
    Review,
    Revoke,
    Evidence,
}

impl ReleaseAcceptanceWriteKind {
    pub fn operation(self) -> &'static str {
        match self {
            Self::Status => "release.acceptance.status",
            Self::Submit => OP_SUBMIT,
            Self::Review => OP_REVIEW,
            Self::Revoke => OP_REVOKE,
            Self::Evidence => OP_EVIDENCE,
        }
    }
}

/// One release-acceptance write command transported to the backend.
#[derive(Clone, Debug)]
pub struct ReleaseAcceptanceWriteCommand {
    pub kind: ReleaseAcceptanceWriteKind,
    /// Release id; `None` only for submit, which mints it in the backend unit.
    pub id: Option<String>,
    pub input: Value,
    pub idempotency_key: String,
}

pub struct ReleaseAcceptanceWriteHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: ReleaseAcceptanceWriteCommand,
}

#[derive(Clone, Debug, Default)]
pub struct ReleaseAcceptanceWriteHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl ReleaseAcceptanceWriteHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned session/scope/owner-unit adapter.
pub trait ReleaseAcceptanceWriteHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: ReleaseAcceptanceWriteHttpRequest<'a>,
    ) -> ReleaseAcceptanceWriteHttpFuture<'a, ReleaseAcceptanceWriteHttpResponse>;
}

pub struct ReleaseAcceptanceWriteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn ReleaseAcceptanceWriteHttpBackend>,
}

struct ReleaseAcceptanceWriteHttpState {
    targets: BTreeMap<(String, String), ReleaseAcceptanceWriteHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
/// Retained catch-all refusal for paths outside the release matches.
fn route_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Release route not found.",
    )
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "RELEASE_ACCEPTANCE_WRITE_REQUEST_INVALID",
        "Invalid release acceptance request.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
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
        "RELEASE_ACCEPTANCE_WRITE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn valid_key(key: &str) -> bool {
    (8..=KEY_LIMIT).contains(&key.chars().count())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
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
fn bounded_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}
fn respond(result: Result<ReleaseAcceptanceWriteHttpResponse, BusinessError>) -> Response {
    match result {
        Ok(response) => {
            let mut out = (StatusCode::OK, Json(response.value())).into_response();
            bounded_headers(&mut out);
            out
        }
        Err(error) => error_response(error),
    }
}
fn target<'a>(
    state: &'a ReleaseAcceptanceWriteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ReleaseAcceptanceWriteHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn require_origin(
    target: &ReleaseAcceptanceWriteHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(())
}
async fn command_body(request: Request) -> Result<(HeaderMap, String, Value), Box<Response>> {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return Err(Box::new(error_response(malformed()))),
    };
    let key = match unique_header(&headers, HeaderName::from_static("idempotency-key")) {
        Ok(Some(key)) if valid_key(key) => key.to_owned(),
        _ => return Err(Box::new(error_response(key_required()))),
    };
    match unique_header(&headers, header::CONTENT_TYPE) {
        Ok(Some(value)) if value.starts_with("application/json") => {}
        _ => return Err(Box::new(error_response(malformed()))),
    }
    let value: Value = match serde_json::from_slice::<Value>(&body) {
        Ok(value) if value.is_object() => value,
        _ => return Err(Box::new(error_response(malformed()))),
    };
    Ok((headers, key, value))
}
fn resolve<'a>(
    state: &'a ReleaseAcceptanceWriteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(&'a ReleaseAcceptanceWriteHttpTarget, String), BusinessError> {
    let found = target(state, headers, slug)?;
    require_origin(found, headers)?;
    let host = unique_header(headers, header::HOST)?.ok_or_else(missing)?.to_owned();
    Ok((found, host))
}

async fn run(
    state: &ReleaseAcceptanceWriteHttpState,
    slug: &str,
    headers: &HeaderMap,
    command: ReleaseAcceptanceWriteCommand,
) -> Result<ReleaseAcceptanceWriteHttpResponse, BusinessError> {
    if command.id.as_deref().is_some_and(|id| !valid_id(id)) {
        return Err(malformed());
    }
    let (found, host) = resolve(state, headers, slug)?;
    found
        .backend
        .execute(ReleaseAcceptanceWriteHttpRequest {
            host: &host,
            holding_slug: slug,
            headers,
            command,
        })
        .await
}

macro_rules! release_command {
    ($name:ident, $kind:expr) => {
        async fn $name(
            State(state): State<Arc<ReleaseAcceptanceWriteHttpState>>,
            Path((slug, id)): Path<(String, String)>,
            request: Request,
        ) -> Response {
            let (headers, key, value) = match command_body(request).await {
                Ok(parts) => parts,
                Err(response) => return *response,
            };
            respond(
                run(
                    &state,
                    &slug,
                    &headers,
                    ReleaseAcceptanceWriteCommand {
                        kind: $kind,
                        id: Some(id),
                        input: value,
                        idempotency_key: key,
                    },
                )
                .await,
            )
        }
    };
}

release_command!(review_release, ReleaseAcceptanceWriteKind::Review);
release_command!(revoke_release, ReleaseAcceptanceWriteKind::Revoke);
release_command!(evidence_release, ReleaseAcceptanceWriteKind::Evidence);

async fn submit_release(
    State(state): State<Arc<ReleaseAcceptanceWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (headers, key, value) = match command_body(request).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    respond(
        run(
            &state,
            &slug,
            &headers,
            ReleaseAcceptanceWriteCommand {
                kind: ReleaseAcceptanceWriteKind::Submit,
                id: None,
                input: value,
                idempotency_key: key,
            },
        )
        .await,
    )
}

fn configured_targets(
    targets: Vec<ReleaseAcceptanceWriteHttpTarget>,
) -> Result<BTreeMap<(String, String), ReleaseAcceptanceWriteHttpTarget>, BusinessError> {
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
    Ok(configured)
}

/// Router for the four retained release-acceptance write POST routes.
pub fn release_acceptance_write_router(
    targets: Vec<ReleaseAcceptanceWriteHttpTarget>,
) -> Result<Router, BusinessError> {
    let base = "/api/v1/holdings/{holding_slug}/business-readiness/releases";
    Ok(Router::new()
        .route(base, post(submit_release))
        .route(&format!("{base}/{{release_id}}/review"), post(review_release))
        .route(&format!("{base}/{{release_id}}/revoke"), post(revoke_release))
        .route(&format!("{base}/{{release_id}}/evidence"), post(evidence_release))
        .with_state(Arc::new(ReleaseAcceptanceWriteHttpState {
            targets: configured_targets(targets)?,
        })))
}

fn tail_segments(tail: &str) -> Vec<&str> {
    if tail.is_empty() {
        return Vec::new();
    }
    let mut segments: Vec<&str> = tail.split('/').collect();
    if segments.last() == Some(&"") {
        segments.pop();
    }
    segments
}

async fn get_release_tail(
    state: Arc<ReleaseAcceptanceWriteHttpState>,
    slug: String,
    tail: String,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let segments = tail_segments(&tail);
    if segments.len() > 1 {
        return error_response(route_not_found());
    }
    respond(
        run(
            &state,
            &slug,
            &headers,
            ReleaseAcceptanceWriteCommand {
                kind: ReleaseAcceptanceWriteKind::Status,
                id: segments.first().map(|id| (*id).to_owned()),
                input: serde_json::json!({}),
                idempotency_key: String::new(),
            },
        )
        .await,
    )
}

async fn get_release(
    State(state): State<Arc<ReleaseAcceptanceWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    get_release_tail(state, slug, String::new(), request).await
}

async fn get_release_rest(
    State(state): State<Arc<ReleaseAcceptanceWriteHttpState>>,
    Path((slug, tail)): Path<(String, String)>,
    request: Request,
) -> Response {
    get_release_tail(state, slug, tail, request).await
}

async fn post_release_tail(
    state: Arc<ReleaseAcceptanceWriteHttpState>,
    slug: String,
    tail: String,
    request: Request,
) -> Response {
    let (headers, key, value) = match command_body(request).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    let segments = tail_segments(&tail);
    let dispatch = match segments.as_slice() {
        [] => Some((ReleaseAcceptanceWriteKind::Submit, None)),
        [id, "review"] => Some((ReleaseAcceptanceWriteKind::Review, Some((*id).to_owned()))),
        [id, "revoke"] => Some((ReleaseAcceptanceWriteKind::Revoke, Some((*id).to_owned()))),
        [id, "evidence"] => Some((ReleaseAcceptanceWriteKind::Evidence, Some((*id).to_owned()))),
        _ => None,
    };
    let Some((kind, id)) = dispatch else {
        return respond(match resolve(&state, &headers, &slug) {
            Ok(_) => Err(route_not_found()),
            Err(error) => Err(error),
        });
    };
    respond(
        run(
            &state,
            &slug,
            &headers,
            ReleaseAcceptanceWriteCommand {
                kind,
                id,
                input: value,
                idempotency_key: key,
            },
        )
        .await,
    )
}

async fn post_release(
    State(state): State<Arc<ReleaseAcceptanceWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    post_release_tail(state, slug, String::new(), request).await
}

async fn post_release_rest(
    State(state): State<Arc<ReleaseAcceptanceWriteHttpState>>,
    Path((slug, tail)): Path<(String, String)>,
    request: Request,
) -> Response {
    post_release_tail(state, slug, tail, request).await
}

/// Exact catch-all router for the retained releases route: GET status
/// (base and one release segment) and the four POST commands, with the
/// retained route-not-found refusal for every other tail shape.
pub fn release_acceptance_router(
    targets: Vec<ReleaseAcceptanceWriteHttpTarget>,
) -> Result<Router, BusinessError> {
    let base = "/api/v1/holdings/{holding_slug}/business-readiness/releases";
    Ok(Router::new()
        .route(base, get(get_release).post(post_release))
        .route(&format!("{base}/{{*tail}}"), get(get_release_rest).post(post_release_rest))
        .with_state(Arc::new(ReleaseAcceptanceWriteHttpState {
            targets: configured_targets(targets)?,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body;
    use std::sync::{Arc, Mutex};

    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl ReleaseAcceptanceWriteHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: ReleaseAcceptanceWriteHttpRequest<'a>,
        ) -> ReleaseAcceptanceWriteHttpFuture<'a, ReleaseAcceptanceWriteHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "{}:{}:{}",
                request.command.kind.operation(),
                request.command.id.as_deref().unwrap_or("-"),
                request.command.idempotency_key
            ));
            Box::pin(async {
                Ok(ReleaseAcceptanceWriteHttpResponse {
                    data: serde_json::json!({"id": "release-1", "version": 2}),
                    context: serde_json::json!({"companyId": "c-1"}),
                })
            })
        }
    }

    fn probe_target() -> (ReleaseAcceptanceWriteHttpTarget, Arc<Probe>) {
        let probe = Arc::new(Probe {
            seen: Mutex::new(Vec::new()),
        });
        (
            ReleaseAcceptanceWriteHttpTarget {
                host: "erpx-internal.example.test".into(),
                holding_slug: "erpx".into(),
                origin: "https://erpx-internal.example.test".into(),
                backend: probe.clone(),
            },
            probe,
        )
    }

    fn target() -> ReleaseAcceptanceWriteHttpTarget {
        probe_target().0
    }

    fn state(target: ReleaseAcceptanceWriteHttpTarget) -> Arc<ReleaseAcceptanceWriteHttpState> {
        Arc::new(ReleaseAcceptanceWriteHttpState {
            targets: BTreeMap::from([(
                (target.host.clone(), target.holding_slug.clone()),
                target,
            )]),
        })
    }

    fn request(method: &str, key: Option<&str>, value: serde_json::Value) -> Request {
        let mut builder = Request::builder()
            .method(method)
            .uri("/api/v1/holdings/erpx/business-readiness/releases")
            .header("host", "erpx-internal.example.test")
            .header("origin", "https://erpx-internal.example.test");
        if key.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder
            .body(body::Body::from(serde_json::to_vec(&value).unwrap()))
            .unwrap()
    }

    async fn payload(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = body::to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_targets_are_exact_and_distinct() {
        assert!(release_acceptance_write_router(vec![target()]).is_ok());
        assert!(release_acceptance_write_router(vec![target(), target()]).is_err());
        assert!(release_acceptance_write_router(vec![]).is_err());
        assert!(release_acceptance_write_router(vec![ReleaseAcceptanceWriteHttpTarget {
            holding_slug: "Bad Slug".into(),
            ..target()
        }])
        .is_err());
        assert_eq!(ReleaseAcceptanceWriteKind::Review.operation(), "release.acceptance.review");
        assert!(release_acceptance_router(vec![target()]).is_ok());
        assert!(release_acceptance_router(vec![]).is_err());
    }

    #[tokio::test]
    async fn catch_all_get_dispatches_status_and_refuses_deep_tails() {
        let (target, probe) = probe_target();
        let state = state(target);
        let (status, value) = payload(
            get_release_rest(
                State(state.clone()),
                Path(("erpx".to_owned(), "release-1".to_owned())),
                request("GET", None, serde_json::json!({})),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "release-1");
        assert_eq!(value["context"]["companyId"], "c-1");

        let (status, _value) = payload(
            get_release(
                State(state.clone()),
                Path("erpx".to_owned()),
                request("GET", None, serde_json::json!({})),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, value) = payload(
            get_release_rest(
                State(state.clone()),
                Path(("erpx".to_owned(), "release-1/review".to_owned())),
                request("GET", None, serde_json::json!({})),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Release route not found.");
        assert_eq!(
            *probe.seen.lock().unwrap(),
            vec![
                "release.acceptance.status:release-1:".to_owned(),
                "release.acceptance.status:-:".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn catch_all_post_dispatches_commands_and_refuses_other_tails() {
        let (target, probe) = probe_target();
        let state = state(target);
        let (status, _) = payload(
            post_release_tail(
                state.clone(),
                "erpx".to_owned(),
                String::new(),
                request("POST", Some("command-key-1"), serde_json::json!({"reason": "x"})),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = payload(
            post_release_tail(
                state.clone(),
                "erpx".to_owned(),
                "release-1/review".to_owned(),
                request("POST", Some("command-key-2"), serde_json::json!({})),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        for tail in ["release-1".to_owned(), "release-1/nope".to_owned(), "a/b/c".to_owned()] {
            let (status, value) = payload(
                post_release_tail(
                    state.clone(),
                    "erpx".to_owned(),
                    tail,
                    request("POST", Some("command-key-3"), serde_json::json!({})),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(value["error"]["code"], "NOT_FOUND");
            assert_eq!(value["error"]["message"], "Release route not found.");
        }

        let (status, value) = payload(
            post_release_tail(
                state.clone(),
                "erpx".to_owned(),
                "release-1/nope".to_owned(),
                request("POST", None, serde_json::json!({})),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

        assert_eq!(
            *probe.seen.lock().unwrap(),
            vec![
                "release.acceptance.submit:-:command-key-1".to_owned(),
                "release.acceptance.review:release-1:command-key-2".to_owned(),
            ]
        );
    }
}
