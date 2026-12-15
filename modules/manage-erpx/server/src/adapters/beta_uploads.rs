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
//! the SQL); an unbound target fails closed with the same 503 instead
//! of inventing facts. Session authority stays with the gateway: the
//! validated `x-erpx-context-company`/`x-erpx-context-user` pair is
//! the only actor input, as in the sibling beta routers. Unlike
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

/// Collaboration-owned upload commands (TS `nativeCommentUploadCreate`
/// / `nativeCommentUploadCancel` / `nativeEditUploadCreate` /
/// `nativeEditUploadCancel` in `native-social-page.ts`, which transport
/// to the collaboration `/feed` upload routes). Composition binds the
/// transport or an in-process adapter; the raw `postId` coercion and
/// `expectedVersion` extraction mirror the apps route exactly.
pub trait BetaUploadsBackend: Send + Sync {
    fn comment_upload_create<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        post_id: &'a str,
        key: &'a str,
    ) -> BetaUploadsFuture<'a, Value>;
    fn comment_upload_cancel<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        draft_id: &'a str,
        key: &'a str,
    ) -> BetaUploadsFuture<'a, Value>;
    fn edit_upload_create<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        post_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> BetaUploadsFuture<'a, Value>;
    fn edit_upload_cancel<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        draft_id: &'a str,
        key: &'a str,
    ) -> BetaUploadsFuture<'a, Value>;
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
        && slug.len() <= 128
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

fn actor(headers: &HeaderMap) -> Result<(String, String), BusinessError> {
    let company = unique_header(headers, CONTEXT_COMPANY)
        .filter(|value| valid_company_id(value))
        .ok_or_else(unavailable)?
        .to_owned();
    let user = unique_header(headers, CONTEXT_USER)
        .filter(|value| valid_company_id(value))
        .ok_or_else(unavailable)?
        .to_owned();
    Ok((company, user))
}

/// TS `String(body.postId ?? '')`: strings pass through, numbers and
/// booleans stringify, missing/null become empty. Arrays/objects
/// stringify in JS (`[object Object]`); they fail closed downstream
/// at the collaboration port, so they coerce to empty here.
fn post_id_of(input: &Value) -> String {
    match input.get("postId") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

/// TS `Number(body.expectedVersion)`: integers pass through; missing,
/// non-numeric or non-finite values become `0` here (JS `NaN` reaches
/// the native transport as `null` and is refused there).
fn expected_version_of(input: &Value) -> i64 {
    input
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .unwrap_or(0)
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
        let (company, user) = actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .comment_upload_create(&company, &user, &post_id_of(&input), &key)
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
        let (company, user) = actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .comment_upload_cancel(&company, &user, &draft_id, &key)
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
        let (company, user) = actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .edit_upload_create(
                &company,
                &user,
                &post_id_of(&input),
                expected_version_of(&input),
                &key,
            )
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
        let (company, user) = actor(&headers)?;
        let backend = target.backend.as_ref().ok_or_else(unavailable)?;
        backend
            .edit_upload_cancel(&company, &user, &draft_id, &key)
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
        fn comment_upload_create<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            post_id: &'a str,
            key: &'a str,
        ) -> BetaUploadsFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("cc:{company}:{user}:{post_id}:{key}"));
            Box::pin(async move { Ok(serde_json::json!({"id": "cu-1"})) })
        }

        fn comment_upload_cancel<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            draft_id: &'a str,
            key: &'a str,
        ) -> BetaUploadsFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("cx:{company}:{user}:{draft_id}:{key}"));
            Box::pin(async move { Ok(serde_json::json!({"id": "cu-1"})) })
        }

        fn edit_upload_create<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            post_id: &'a str,
            expected_version: i64,
            key: &'a str,
        ) -> BetaUploadsFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "ec:{company}:{user}:{post_id}:{expected_version}:{key}"
            ));
            Box::pin(async move { Ok(serde_json::json!({"id": "eu-1"})) })
        }

        fn edit_upload_cancel<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            draft_id: &'a str,
            key: &'a str,
        ) -> BetaUploadsFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("ex:{company}:{user}:{draft_id}:{key}"));
            Box::pin(async move { Ok(serde_json::json!({"id": "eu-1"})) })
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
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": 3})),
            3
        );
        assert_eq!(expected_version_of(&serde_json::json!({})), 0);
        assert_eq!(
            expected_version_of(&serde_json::json!({"expectedVersion": "3"})),
            0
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
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "cc:acme:co:user-1:post-9:upload-key-1",
                "ec:acme:co:user-1:post-9:2:upload-key-2",
                "cx:acme:co:user-1:cu-1:upload-key-3",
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
}
