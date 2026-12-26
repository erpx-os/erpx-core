//! Owner-local HTTP ingress for the retained Work beta upload paths
//! (apps host only in TS): `POST beta/comment-uploads`,
//! `POST beta/comment-uploads/{draft_id}`,
//! `POST beta/post-edit-uploads`, `POST
//! beta/post-edit-uploads/{draft_id}`.
//!
//! Parity source is the apps route (`products/apps`) `nativeSocialBeta`
//! interception plus its fallthrough: uploads never reach `betaHandler`,
//! a missing Idempotency-Key or unparsable JSON body skips the native
//! call and answers `503 NATIVE_SOCIAL_UNAVAILABLE`, and any native
//! failure on an upload answers the same 503. This router keeps that
//! envelope: every transport or port failure after target resolution
//! is `503 NATIVE_SOCIAL_UNAVAILABLE` (`{error:{code,message}}`).
//! The upload facts stay behind [`BetaUploadsBackend`]: composition
//! binds the collaboration social port (the `/feed` upload routes own
//! the SQL; see `beta_uploads_backend` for the production delegating
//! backend and its four granular ports); an unbound target fails
//! closed with the same 503 instead of inventing facts. Session
//! authority stays with the gateway: the validated
//! `x-erpx-context-company`/`x-erpx-context-user` pair is checked
//! here before the port runs, and the full header map travels with
//! the request so the composition adapter can derive the same
//! authorized context the collaboration command port derives from
//! headers (assignment, branch/department slugs, cookie). Unlike
//! `betaBody`, no Origin value is rejected here: the TS apps route
//! reads the upload body before `betaHandler` (and its origin check)
//! can run, and uploads never fall through to it.
use crate::adapters::native_lane_34::domain::valid_company_id;
use crate::domain::beta_feed::{MAX_BODY, valid_command_key};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::post,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

pub type BetaUploadsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Collaboration-owned upload operations (TS
/// `nativeCommentUploadCreate` / `nativeCommentUploadCancel` /
/// `nativeEditUploadCreate` / `nativeEditUploadCancel` in
/// `native-social-page.ts`, which transport to the collaboration
/// `/feed` upload routes). The raw `postId` coercion and
/// `expectedVersion` extraction mirror the apps route exactly.
#[derive(Clone, Debug)]
pub enum BetaUploadsCommand {
    CommentCreate { post_id: String },
    CommentCancel { draft_id: String },
    EditCreate { post_id: String, expected_version: i64 },
    EditCancel { draft_id: String },
}

/// One upload command with its transport context. `key` is the
/// router-validated Idempotency-Key; `headers` is the inbound header
/// map verbatim so the composition adapter derives the authorized
/// context (inbound proof, assignment, branch/department slugs)
/// exactly as the collaboration command port does for the `/feed`
/// routes — a primitives-only signature cannot bind faithfully.
pub struct BetaUploadsRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub command: BetaUploadsCommand,
}

/// Composition binds the collaboration social command execution
/// behind this port (production delegating backend:
/// `beta_uploads_backend::PgBetaUploadsBackend`). The router maps
/// every backend failure to `503 NATIVE_SOCIAL_UNAVAILABLE`, the TS
/// apps-route envelope for any native upload failure.
pub trait BetaUploadsBackend: Send + Sync {
    fn execute<'a>(&'a self, request: BetaUploadsRequest<'a>) -> BetaUploadsFuture<'a, Value>;
}

#[derive(Clone)]
pub struct BetaUploadsTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    /// `None` until composition binds the collaboration upload port;
    /// every upload then fails closed with `503
    /// NATIVE_SOCIAL_UNAVAILABLE`, mirroring the TS apps route.
    pub backend: Option<Arc<dyn BetaUploadsBackend>>,
}

struct BetaUploadsState {
    targets: BTreeMap<(String, String), BetaUploadsTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_BETA_UPLOADS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_SOCIAL_UNAVAILABLE",
        "The native Social upload service is unavailable.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::Conflict => StatusCode::CONFLICT,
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
    state: &'a BetaUploadsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a BetaUploadsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Fail closed unless the gateway context pair is present and
/// bounded. The derived actor itself travels to the port inside the
/// verbatim header map (see [`BetaUploadsRequest`]).
fn actor(headers: &HeaderMap) -> Result<(), BusinessError> {
    unique_header(headers, CONTEXT_COMPANY)
        .filter(|value| valid_company_id(value))
        .ok_or_else(unavailable)?;
    unique_header(headers, CONTEXT_USER)
        .filter(|value| valid_company_id(value))
        .ok_or_else(unavailable)?;
    Ok(())
}

/// JS `String(value)` for JSON values: primitives stringify
/// (`null`/`undefined` become empty inside arrays), arrays join with
/// `,` recursively, plain objects become `[object Object]`.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(js_string)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// TS `String(body.postId ?? '')`: `postId` stringified exactly as JS
/// would; missing/null become empty. Malformed shapes still fail
/// closed downstream at the collaboration port's id validation.
fn post_id_of(input: &Value) -> String {
    match input.get("postId") {
        Some(value) => js_string(value),
        None => String::new(),
    }
}

/// JS `Number(value)` narrowed to the integer the collaboration
/// command accepts: finite integers pass through (numeric strings,
/// hex strings and booleans included); missing, null, non-numeric,
/// non-finite or fractional values become `0` here and are refused
/// downstream (JS `NaN` reaches the native transport as `null`).
fn js_number_int(value: Option<&Value>) -> i64 {
    let int = |number: f64| {
        if number.is_finite() && number.fract() == 0.0 && number.abs() <= i64::MAX as f64 {
            number as i64
        } else {
            0
        }
    };
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .unwrap_or_else(|| number.as_f64().map(int).unwrap_or(0)),
        Some(Value::Bool(flag)) => i64::from(*flag),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                return 0;
            }
            if let Some(hex) = text
                .strip_prefix("0x")
                .or_else(|| text.strip_prefix("0X"))
            {
                return i64::from_str_radix(hex, 16).unwrap_or(0);
            }
            text.parse::<f64>().map(int).unwrap_or(0)
        }
        _ => 0,
    }
}

/// TS `Number(body.expectedVersion)`.
fn expected_version_of(input: &Value) -> i64 {
    js_number_int(input.get("expectedVersion"))
}

/// Apps-route transport order for uploads: bounded JSON body, then a
/// present, well-formed Idempotency-Key. Every failure is the same
/// 503 the TS route answers when the native call is skipped or fails.
async fn upload_body(request: Request) -> Result<(Value, String, HeaderMap), BusinessError> {
    if let Some(length) = unique_header(request.headers(), header::CONTENT_LENGTH)
        && length.parse::<usize>().is_ok_and(|value| value > MAX_BODY)
    {
        return Err(unavailable());
    }
    let headers = request.headers().clone();
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| unavailable())?;
    let input: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    let key = unique_header(&headers, KEY_HEADER).unwrap_or("").to_owned();
    if !valid_command_key(&key) {
        return Err(unavailable());
    }
    Ok((input, key, headers))
}

pub fn beta_uploads_router(targets: Vec<BetaUploadsTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_company_id(&target.holding_id)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/beta/comment-uploads",
            post(create_comment_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/comment-uploads/{draft_id}",
            post(cancel_comment_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/post-edit-uploads",
            post(create_edit_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/post-edit-uploads/{draft_id}",
            post(cancel_edit_upload),
        )
        .with_state(Arc::new(BetaUploadsState {
            targets: configured,
        })))
}

async fn create_comment_upload(
    State(state): State<Arc<BetaUploadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (input, key, headers) = upload_body(request).await?;
        actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .execute(BetaUploadsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                command: BetaUploadsCommand::CommentCreate {
                    post_id: post_id_of(&input),
                },
            })
            .await
            .map_err(|_| unavailable())
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn cancel_comment_upload(
    State(state): State<Arc<BetaUploadsState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (_input, key, headers) = upload_body(request).await?;
        actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .execute(BetaUploadsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                command: BetaUploadsCommand::CommentCancel { draft_id },
            })
            .await
            .map_err(|_| unavailable())
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn create_edit_upload(
    State(state): State<Arc<BetaUploadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (input, key, headers) = upload_body(request).await?;
        actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .execute(BetaUploadsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                command: BetaUploadsCommand::EditCreate {
                    post_id: post_id_of(&input),
                    expected_version: expected_version_of(&input),
                },
            })
            .await
            .map_err(|_| unavailable())
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn cancel_edit_upload(
    State(state): State<Arc<BetaUploadsState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (_input, key, headers) = upload_body(request).await?;
        actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .execute(BetaUploadsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                command: BetaUploadsCommand::EditCancel { draft_id },
            })
            .await
            .map_err(|_| unavailable())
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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl BetaUploadsBackend for Probe {
        fn execute<'a>(&'a self, request: BetaUploadsRequest<'a>) -> BetaUploadsFuture<'a, Value> {
            let company = request
                .headers
                .get("x-erpx-context-company")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            let user = request
                .headers
                .get("x-erpx-context-user")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            let entry = match &request.command {
                BetaUploadsCommand::CommentCreate { post_id } => {
                    format!("cc:{company}:{user}:{post_id}:{}", request.key)
                }
                BetaUploadsCommand::CommentCancel { draft_id } => {
                    format!("cx:{company}:{user}:{draft_id}:{}", request.key)
                }
                BetaUploadsCommand::EditCreate {
                    post_id,
                    expected_version,
                } => format!(
                    "ec:{company}:{user}:{post_id}:{expected_version}:{}",
                    request.key
                ),
                BetaUploadsCommand::EditCancel { draft_id } => {
                    format!("ex:{company}:{user}:{draft_id}:{}", request.key)
                }
            };
            self.seen.lock().unwrap().push(entry);
            let id = match &request.command {
                BetaUploadsCommand::CommentCreate { .. }
                | BetaUploadsCommand::CommentCancel { .. } => "cu-1",
                _ => "eu-1",
            };
            Box::pin(async move { Ok(serde_json::json!({"id": id})) })
        }
    }

    fn target(backend: Option<Arc<dyn BetaUploadsBackend>>) -> BetaUploadsTarget {
        BetaUploadsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            backend,
        }
    }

    async fn start(router: Router) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: &str, raw: &str) -> (u16, Value) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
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

    fn post(path: &str, body: &str, key: Option<&str>) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[test]
    fn coercions_mirror_apps_route() {
        assert_eq!(post_id_of(&serde_json::json!({"postId": "p1"})), "p1");
        assert_eq!(post_id_of(&serde_json::json!({"postId": 7})), "7");
        assert_eq!(post_id_of(&serde_json::json!({"postId": true})), "true");
        assert_eq!(post_id_of(&serde_json::json!({})), "");
        assert_eq!(post_id_of(&serde_json::json!({"postId": null})), "");
        // JS String(array/object) semantics.
        assert_eq!(post_id_of(&serde_json::json!({"postId": ["a"]})), "a");
        assert_eq!(post_id_of(&serde_json::json!({"postId": [1, null, "x"]})), "1,,x");
        assert_eq!(
            post_id_of(&serde_json::json!({"postId": {"id": 1}})),
            "[object Object]"
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": 3})),
            3
        );
        assert_eq!(expected_version_of(&serde_json::json!({})), 0);
        // JS Number("3") === 3; Number(true) === 1; Number(null) === 0.
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": "3"})),
            3
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": " 4 "})),
            4
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": "0x10"})),
            16
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": true})),
            1
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": null})),
            0
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": "abc"})),
            0
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": 2.5})),
            0
        );
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": 2.0})),
            2
        );
    }

    #[tokio::test]
    async fn uploads_route_and_fail_closed_without_key_or_port() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe: Arc<dyn BetaUploadsBackend> = Arc::new(Probe { seen: seen.clone() });
        let router = beta_uploads_router(vec![target(Some(probe))]).unwrap();
        let addr = start(router).await;
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/comment-uploads",
                "{\"postId\":\"post-9\"}",
                Some("upload-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!({"id": "cu-1"}));
        let (status, _) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/post-edit-uploads",
                "{\"postId\":\"post-9\",\"expectedVersion\":2}",
                Some("upload-key-2"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/comment-uploads/cu-1",
                "{}",
                Some("upload-key-3"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["id"], "cu-1");
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/post-edit-uploads/eu-1",
                "{}",
                Some("upload-key-4"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["id"], "eu-1");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "cc:acme:co:user-1:post-9:upload-key-1",
                "ec:acme:co:user-1:post-9:2:upload-key-2",
                "cx:acme:co:user-1:cu-1:upload-key-3",
                "ex:acme:co:user-1:eu-1:upload-key-4",
            ]
        );
        // TS apps route: a missing key skips the native call to 503.
        let (status, body) = http(
            &addr,
            &post("/api/v1/holdings/acme/beta/comment-uploads", "{}", None),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_SOCIAL_UNAVAILABLE");

        let router = beta_uploads_router(vec![target(None)]).unwrap();
        let addr = start(router).await;
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/comment-uploads",
                "{\"postId\":\"post-9\"}",
                Some("upload-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_SOCIAL_UNAVAILABLE");
    }

    #[tokio::test]
    async fn uploads_transport_failures_stay_503_and_unknown_target_404() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe: Arc<dyn BetaUploadsBackend> = Arc::new(Probe { seen: seen.clone() });
        let router = beta_uploads_router(vec![target(Some(probe))]).unwrap();
        let addr = start(router).await;
        // Unparsable JSON: the TS route skips the native call to 503.
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/comment-uploads",
                "{nope",
                Some("upload-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_SOCIAL_UNAVAILABLE");
        // Oversized body (declared length over the beta cap).
        let big = "x".repeat(MAX_BODY + 1);
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/comment-uploads",
                &big,
                Some("upload-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_SOCIAL_UNAVAILABLE");
        // Missing gateway context headers fail closed before the port.
        let raw = "POST /api/v1/holdings/acme/beta/comment-uploads HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\nIdempotency-Key: upload-key-1\r\nConnection: close\r\n\r\n{}";
        let (status, body) = http(&addr, raw).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_SOCIAL_UNAVAILABLE");
        // Unknown holding slug is not a registered target.
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/other/beta/comment-uploads",
                "{}",
                Some("upload-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }
}
