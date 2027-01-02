//! HTTP ingress for the retained beta settings/feedback browser paths.
//!
//! Transport order mirrors `betaHandler("beta")`: target resolution,
//! origin-if-present, then for POST the `betaBody` sequence (24000-byte
//! cap with `413 INPUT_TOO_LARGE`, `422 INVALID_JSON`) before the
//! Idempotency-Key rule and zod body validation. GET settings derives
//! its month from the system clock exactly as TS derives it from
//! `ports.clock.now()`. Session authority stays with the gateway: the
//! validated `x-erpx-context-company`/`x-erpx-context-user` pair is the
//! only actor input, as in the sibling beta routers.
use crate::adapters::beta_catchall::application::{BetaCatchallBackend, BetaInvitationRequest};
use crate::adapters::beta_catchall::domain::{
    action_unavailable, configuration_invalid, ensure_not_self_revoke, invalid_request, missing,
    month_of, parse_billing_action, parse_branch_name, parse_feedback_body, parse_invitation,
    parse_revoke_user, resource_unavailable,
};
use crate::adapters::native_lane_34::domain::valid_company_id;
use crate::domain::beta_feed::{MAX_BODY, command_key_required, valid_command_key};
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
use std::sync::Arc;

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

#[derive(Clone)]
pub struct BetaCatchallTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BetaCatchallBackend>,
}

struct BetaCatchallState {
    targets: BTreeMap<(String, String), BetaCatchallTarget>,
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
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
    // TS betaBody answers 413 INPUT_TOO_LARGE; no FailureKind maps to 413.
    let code_status = if error.code == "INPUT_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status(error.kind)
    };
    (
        code_status,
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
    state: &'a BetaCatchallState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a BetaCatchallTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn ensure_origin(target: &BetaCatchallTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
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

fn actor(headers: &HeaderMap) -> Result<(String, String), BusinessError> {
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_company_id(value))
        .ok_or_else(invalid_request)?
        .to_owned();
    let user = unique_header(headers, CONTEXT_USER)?
        .filter(|value| valid_company_id(value))
        .ok_or_else(invalid_request)?
        .to_owned();
    Ok((company, user))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

pub fn beta_catchall_router(targets: Vec<BetaCatchallTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_company_id(&target.holding_id)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    // Wave 4: the TS dispatch is method-first (`application/api.ts`
    // GET block, then POST block), so the wrong method on a known
    // sub-path falls through to the same 404s as an unknown sub-path
    // rather than Axum's 405. Each exact path therefore also registers
    // the opposite-method fallback, and a wildcard + bare-path pair
    // covers every other `/beta` sub-path.
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/beta/settings",
            get(read_settings).post(post_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/feedback",
            post(create_feedback).get(get_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/branches",
            post(create_branch).get(get_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/invitations",
            post(create_invitation).get(get_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/revoke",
            post(revoke_member).get(get_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/billing",
            post(create_billing).get(get_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta",
            get(get_fallback_path).post(post_fallback_path),
        )
        // `{*path}` never matches the empty rest of the bare trailing
        // slash (calendar router precedent), so `/beta/` needs its own.
        .route(
            "/api/v1/holdings/{holding_slug}/beta/",
            get(get_fallback_path).post(post_fallback_path),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/{*path}",
            get(get_fallback_wildcard).post(post_fallback_wildcard),
        )
        .with_state(Arc::new(BetaCatchallState {
            targets: configured,
        })))
}

fn too_large() -> BusinessError {
    BusinessError::invalid("INPUT_TOO_LARGE", "Please shorten your request.")
}

async fn read_settings(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let (company, user) = actor(request.headers())?;
        target
            .backend
            .ensure_holding_owner(&company, &user, now_ms())
            .await?;
        let month = month_of(now_ms());
        target
            .backend
            .settings(&company, &user, &target.holding_id, &month)
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn create_feedback(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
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
        let body = parse_feedback_body(&input)?;
        let (company, user) = actor(&headers)?;
        target
            .backend
            .insert_feedback(&company, &user, &key, &body, now_ms())
            .await
            .map(|id| serde_json::json!({"id": id}))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

/// Shared `betaBody` sequence for the wave-3 POST paths: size cap,
/// `INVALID_JSON`, then the Idempotency-Key rule. Origin-if-present is
/// checked by each handler before this runs, mirroring TS order.
async fn beta_post(request: Request) -> Result<(Value, String, HeaderMap), BusinessError> {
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
    Ok((input, key, headers))
}

async fn create_branch(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let (input, key, headers) = beta_post(request).await?;
        let (company, user) = actor(&headers)?;
        target
            .backend
            .ensure_holding_owner(&company, &user, now_ms())
            .await?;
        let name = parse_branch_name(&input)?;
        target
            .backend
            .create_branch(&company, &user, &key, &name)
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn create_invitation(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let (input, key, headers) = beta_post(request).await?;
        let parsed = parse_invitation(&input)?;
        let (company, user) = actor(&headers)?;
        target
            .backend
            .ensure_holding_owner(&company, &user, now_ms())
            .await?;
        target
            .backend
            .create_invitation(BetaInvitationRequest {
                company: &company,
                user: &user,
                holding_id: &target.holding_id,
                holding_slug: &slug,
                key: &key,
                email: &parsed.email,
                branch_id: &parsed.branch_id,
                role: &parsed.role,
                now_ms: now_ms(),
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn revoke_member(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let (input, key, headers) = beta_post(request).await?;
        let (company, user) = actor(&headers)?;
        target
            .backend
            .ensure_holding_owner(&company, &user, now_ms())
            .await?;
        let revoke_user = parse_revoke_user(&input)?;
        ensure_not_self_revoke(&revoke_user, &user)?;
        target
            .backend
            .revoke_member(&company, &user, &key, &revoke_user, now_ms())
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn create_billing(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let (input, _key, headers) = beta_post(request).await?;
        let (company, user) = actor(&headers)?;
        target
            .backend
            .ensure_holding_owner(&company, &user, now_ms())
            .await?;
        let action = parse_billing_action(&input)?;
        target
            .backend
            .create_billing_link(&company, &user, &target.holding_id, &slug, action)
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

/// TS GET fallthrough: target and origin (mirroring `read_settings`),
/// then the actor, then 404 `Resource unavailable.`
async fn get_fallback(state: &BetaCatchallState, slug: &str, headers: &HeaderMap) -> Response {
    let result = async {
        let target = target(state, headers, slug)?;
        ensure_origin(target, headers)?;
        actor(headers)?;
        Err::<(), BusinessError>(resource_unavailable())
    }
    .await;
    match result {
        Ok(()) => unreachable!(),
        Err(error) => error_response(error),
    }
}

async fn get_fallback_path(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    get_fallback(&state, &slug, request.headers()).await
}

async fn get_fallback_wildcard(
    State(state): State<Arc<BetaCatchallState>>,
    Path((slug, _path)): Path<(String, String)>,
    request: Request,
) -> Response {
    get_fallback(&state, &slug, request.headers()).await
}

/// TS POST fallthrough: `betaBody` (origin, size, JSON) and the
/// Idempotency-Key rule run before dispatch, so they win over the
/// 404 `Action unavailable.`; the actor check follows like the other
/// POST handlers.
async fn post_fallback(state: &BetaCatchallState, slug: &str, request: Request) -> Response {
    let result = async move {
        let target = target(state, request.headers(), slug)?;
        ensure_origin(target, request.headers())?;
        let (_input, _key, headers) = beta_post(request).await?;
        actor(&headers)?;
        Err::<(), BusinessError>(action_unavailable())
    }
    .await;
    match result {
        Ok(()) => unreachable!(),
        Err(error) => error_response(error),
    }
}

async fn post_fallback_path(
    State(state): State<Arc<BetaCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    post_fallback(&state, &slug, request).await
}

async fn post_fallback_wildcard(
    State(state): State<Arc<BetaCatchallState>>,
    Path((slug, _path)): Path<(String, String)>,
    request: Request,
) -> Response {
    post_fallback(&state, &slug, request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::beta_catchall::application::BetaCatchallFuture;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl BetaCatchallBackend for Probe {
        fn ensure_holding_owner<'a>(
            &'a self,
            _company: &'a str,
            user: &'a str,
            _now_ms: i64,
        ) -> BetaCatchallFuture<'a, ()> {
            Box::pin(async move {
                if user == "user-1" {
                    Ok(())
                } else {
                    Err(crate::adapters::beta_catchall::domain::company_authority_required())
                }
            })
        }

        fn settings<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            holding_id: &'a str,
            month: &'a str,
        ) -> BetaCatchallFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("settings:{company}:{user}:{holding_id}:{month}"));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "policy": null, "usage": null, "files": {"bytes": 1},
                    "invites": [], "feedback": [], "reports": [], "billing": null,
                }))
            })
        }

        fn insert_feedback<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            key: &'a str,
            body: &'a str,
            _now_ms: i64,
        ) -> BetaCatchallFuture<'a, String> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("feedback:{company}:{user}:{key}:{body}"));
            let key = key.to_owned();
            Box::pin(async move { Ok(key) })
        }

        fn create_branch<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            key: &'a str,
            name: &'a str,
        ) -> BetaCatchallFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("branch:{company}:{user}:{key}:{name}"));
            let id = format!("branch-{key}");
            Box::pin(async move { Ok(serde_json::json!({"id": id})) })
        }

        fn create_invitation<'a>(
            &'a self,
            invitation: BetaInvitationRequest<'a>,
        ) -> BetaCatchallFuture<'a, Value> {
            let BetaInvitationRequest {
                company,
                user,
                holding_id,
                holding_slug,
                key,
                email,
                branch_id,
                role,
                ..
            } = invitation;
            self.seen.lock().unwrap().push(format!(
                "invite:{company}:{user}:{holding_id}:{holding_slug}:{key}:{email}:{branch_id}:{role}"
            ));
            let id = format!("invite-{key}");
            Box::pin(async move { Ok(serde_json::json!({"invitationId": id})) })
        }

        fn revoke_member<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            key: &'a str,
            target: &'a str,
            _now_ms: i64,
        ) -> BetaCatchallFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("revoke:{company}:{user}:{key}:{target}"));
            let target = target.to_owned();
            Box::pin(async move { Ok(serde_json::json!({"id": target})) })
        }

        fn create_billing_link<'a>(
            &'a self,
            company: &'a str,
            user: &'a str,
            holding_id: &'a str,
            slug: &'a str,
            action: &'a str,
        ) -> BetaCatchallFuture<'a, Value> {
            // Mirror the Pg backend: checkout is refused before the port.
            if action == "checkout" {
                return Box::pin(async move {
                    Err(crate::adapters::beta_catchall::domain::legacy_checkout_disabled())
                });
            }
            self.seen.lock().unwrap().push(format!(
                "billing:{company}:{user}:{holding_id}:{slug}:{action}"
            ));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "url": "https://billing.stripe.com/p/session_1",
                    "testMode": true,
                }))
            })
        }
    }

    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        let router = beta_catchall_router(vec![BetaCatchallTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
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

    fn get_settings(extra: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/beta/settings HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\n{extra}Connection: close\r\n\r\n"
        )
    }

    fn post_feedback(body: &str, key: Option<&str>, extra: &str) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/beta/feedback HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n",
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
    async fn settings_and_feedback_route() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, text) = http(addr, &get_settings("")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["files"]["bytes"], 1);
        assert!(text.contains("private, no-store"));
        let (status, body, _) = http(
            addr,
            &post_feedback("{\"body\":\"  hello  \"}", Some("feedback-key-1"), ""),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!({"id": "feedback-key-1"}));
        let seen = seen.lock().unwrap();
        assert!(seen[0].starts_with("settings:acme:co:user-1:holding-1:"));
        assert_eq!(seen[0].split(':').count(), 6);
        assert_eq!(
            seen[1].as_str(),
            "feedback:acme:co:user-1:feedback-key-1:hello"
        );
    }

    #[tokio::test]
    async fn feedback_validates_body_before_key() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // Invalid JSON wins over the missing key (betaBody order).
        let (status, body, _) = http(addr, &post_feedback("not-json", None, "")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        // Valid JSON without a key hits the command-key rule.
        let (status, body, _) = http(addr, &post_feedback("{}", None, "")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        // With a valid key the zod body rule applies.
        let (status, body, _) = http(
            addr,
            &post_feedback("{\"body\":\"  \"}", Some("feedback-key-1"), ""),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(
            body["error"]["message"],
            "String must contain at least 1 character(s)"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn origin_and_target_fail_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, _) =
            http(addr, &get_settings("Origin: https://evil.example.test\r\n")).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let raw = "GET /api/v1/holdings/other/beta/settings HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn router_rejects_duplicate_or_malformed_targets() {
        let backend: Arc<dyn BetaCatchallBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let target = || BetaCatchallTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(beta_catchall_router(vec![target(), target()]).is_err());
        let mut bad_slug = target();
        bad_slug.holding_slug = "Bad Slug".into();
        assert!(beta_catchall_router(vec![bad_slug]).is_err());
        let mut bad_origin = target();
        bad_origin.origin = "http://acme.example.test".into();
        assert!(beta_catchall_router(vec![bad_origin]).is_err());
    }

    fn post_to(path: &str, body: &str, key: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/beta/{path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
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
    async fn branches_invitations_revoke_route() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, _) = http(
            addr,
            &post_to("branches", "{\"name\":\"  North  \"}", Some("branch-key-1")),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"],
            serde_json::json!({"id": "branch-branch-key-1"})
        );
        let (status, body, _) = http(
            addr,
            &post_to(
                "invitations",
                "{\"email\":\"New@Example.TEST\",\"branchId\":\"branch-1\"}",
                Some("invite-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"],
            serde_json::json!({"invitationId": "invite-invite-key-1"})
        );
        let (status, body, _) = http(
            addr,
            &post_to("revoke", "{\"userId\":\"user-2\"}", Some("revoke-key-1")),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!({"id": "user-2"}));
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].as_str(), "branch:acme:co:user-1:branch-key-1:North");
        assert_eq!(
            seen[1].as_str(),
            "invite:acme:co:user-1:holding-1:acme:invite-key-1:new@example.test:branch-1:employee"
        );
        assert_eq!(
            seen[2].as_str(),
            "revoke:acme:co:user-1:revoke-key-1:user-2"
        );
    }

    #[tokio::test]
    async fn wave3_validates_before_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, _) = http(
            addr,
            &post_to("revoke", "{\"userId\":\"user-1\"}", Some("revoke-key-1")),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SELF_REVOKE");
        let (status, body, _) = http(
            addr,
            &post_to("branches", "{\"name\":\" x \"}", Some("branch-key-1")),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body["error"]["message"],
            "String must contain at least 2 character(s)"
        );
        let (status, body, _) = http(
            addr,
            &post_to(
                "invitations",
                "{\"email\":\"nope\",\"branchId\":\"b\"}",
                Some("invite-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["message"], "Invalid email address");
        let (status, body, _) = http(addr, &post_to("branches", "{}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert!(seen.lock().unwrap().is_empty());
    }

    fn get_to(path: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/beta/{path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nConnection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn billing_routes_portal_and_refuses_checkout() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, _) = http(
            addr,
            &post_to("billing", "{\"action\":\"portal\"}", Some("billing-key-1")),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"],
            serde_json::json!({
                "url": "https://billing.stripe.com/p/session_1",
                "testMode": true,
            })
        );
        let (status, body, _) = http(
            addr,
            &post_to(
                "billing",
                "{\"action\":\"checkout\"}",
                Some("billing-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "LEGACY_CHECKOUT_DISABLED");
        let (status, body, _) = http(
            addr,
            &post_to(
                "billing",
                "{\"action\":\"subscribe\"}",
                Some("billing-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body["error"]["message"],
            "Invalid option: expected one of \"checkout\"|\"portal\""
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0].as_str(),
            "billing:acme:co:user-1:holding-1:acme:portal"
        );
    }

    #[tokio::test]
    async fn fallback_mirrors_ts_dispatch_404s() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // Unknown GET sub-path and bare /beta: 404 Resource unavailable.
        let bare = "GET /api/v1/holdings/acme/beta HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nConnection: close\r\n\r\n";
        for raw in [get_to("nope"), bare.to_owned(), get_to("drafts/42")] {
            let (status, body, _) = http(addr, &raw).await;
            assert_eq!(status, 404, "{raw}");
            assert_eq!(
                (
                    body["error"]["code"].as_str(),
                    body["error"]["message"].as_str()
                ),
                (Some("NOT_FOUND"), Some("Resource unavailable."))
            );
        }
        // Wrong method on a known GET path falls through the same way.
        let (status, body, _) = http(addr, &get_to("feedback")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["message"], "Resource unavailable.");
        // Unknown POST sub-path: key rule first, then 404 Action unavailable.
        let (status, body, _) = http(addr, &post_to("nope", "not-json", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        let (status, body, _) = http(addr, &post_to("nope", "{}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, body, _) =
            http(addr, &post_to("nope/deep", "{}", Some("fallback-key-1"))).await;
        assert_eq!(status, 404);
        assert_eq!(
            (
                body["error"]["code"].as_str(),
                body["error"]["message"].as_str()
            ),
            (Some("NOT_FOUND"), Some("Action unavailable."))
        );
        // POST on the GET-only settings path also falls through.
        let (status, body, _) =
            http(addr, &post_to("settings", "{}", Some("fallback-key-1"))).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["message"], "Action unavailable.");
        // Exact routes still win over the fallback registrations.
        let (status, _, _) = http(addr, &get_settings("")).await;
        assert_eq!(status, 200);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].starts_with("settings:"));
    }

    fn post_as(user: &str, path: &str, body: &str, key: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/beta/{path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: {user}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: {key}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn holding_owner_gate_refuses_non_owner_but_feedback_stays_open() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let raw = "GET /api/v1/holdings/acme/beta/settings HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: intruder-1\r\nConnection: close\r\n\r\n";
        for request in [
            raw.to_owned(),
            post_as(
                "intruder-1",
                "branches",
                "{\"name\":\"North\"}",
                "branch-key-1",
            ),
            post_as(
                "intruder-1",
                "invitations",
                "{\"email\":\"new@example.test\",\"branchId\":\"branch-1\"}",
                "invite-key-1",
            ),
            post_as(
                "intruder-1",
                "revoke",
                "{\"userId\":\"user-2\"}",
                "revoke-key-1",
            ),
            post_as(
                "intruder-1",
                "billing",
                "{\"action\":\"portal\"}",
                "billing-key-1",
            ),
        ] {
            let (status, body, _) = http(addr, &request).await;
            assert_eq!(status, 403, "{request}");
            assert_eq!(body["error"]["code"], "COMPANY_AUTHORITY_REQUIRED");
            assert_eq!(
                body["error"]["message"],
                "A company-authorized HR administrator or owner is required."
            );
        }
        assert!(seen.lock().unwrap().is_empty());
        let (status, body, _) = http(
            addr,
            &post_as(
                "intruder-1",
                "feedback",
                "{\"body\":\"hello\"}",
                "feedback-key-1",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::json!({"id": "feedback-key-1"}));
        let (status, _, _) = http(addr, &get_settings("")).await;
        assert_eq!(status, 200);
    }
}
