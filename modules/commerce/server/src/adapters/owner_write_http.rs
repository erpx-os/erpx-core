//! Owner-local HTTP ingress for the native Commerce owner-write registry.
use crate::application::owner_write::OwnerWriteActor;
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::post, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type OwnerWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
pub struct OwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
    pub actor: OwnerWriteActor,
}
pub type OwnerWriteActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<OwnerWriteActor, BusinessError>> + Send + 'a>>;
pub trait OwnerWriteSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> OwnerWriteActorFuture<'a>;
}
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyOwnerWriteSession;
impl OwnerWriteSessionPort for DenyOwnerWriteSession {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> OwnerWriteActorFuture<'a> {
        Box::pin(async { Err(session_required()) })
    }
}
fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_OWNER_WRITE_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}
#[derive(Clone, Debug)]
pub struct OwnerWriteResponse {
    pub data: serde_json::Value,
}
impl OwnerWriteResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}
pub trait OwnerWriteBackend: Send + Sync {
    fn write<'a>(
        &'a self,
        request: OwnerWriteRequest<'a>,
    ) -> OwnerWriteFuture<'a, OwnerWriteResponse>;
}
pub struct OwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn OwnerWriteBackend>,
}
struct AppState {
    targets: BTreeMap<(String, String), OwnerWriteTarget>,
    session: Arc<dyn OwnerWriteSessionPort>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_OWNER_WRITE_REQUEST_INVALID",
        "Use one bounded Commerce command.",
    )
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_OWNER_WRITE_CONFIG_INVALID",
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
        .map(|v| v.to_str().map_err(|_| malformed()))
        .transpose()
}
fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|p| {
                (1..=5).contains(&p.chars().count())
                    && p.bytes().all(|b| b.is_ascii_digit())
                    && p.parse::<u16>().is_ok_and(|v| v > 0)
            })
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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

pub fn commerce_owner_write_router(
    targets: Vec<OwnerWriteTarget>,
) -> Result<Router, BusinessError> {
    commerce_owner_write_router_with_session(targets, Arc::new(DenyOwnerWriteSession))
}

pub fn commerce_owner_write_router_with_session(
    targets: Vec<OwnerWriteTarget>,
    session: Arc<dyn OwnerWriteSessionPort>,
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
            "/api/v1/holdings/{holding_slug}/commerce/owner-write",
            post(write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            session,
        })))
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|v| !v.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        // fetch() forbids overriding Host, so native loopback POSTs arrive with a
        // loopback Host. Fall back to the validated Origin's host before giving up;
        // the exact Origin check below still applies to the selected target.
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .or_else(|| {
                origin
                    .strip_prefix("https://")
                    .map(|rest| rest.rsplit_once(':').map_or(rest, |(host, _)| host))
                    .and_then(|h| state.targets.get(&(h.to_owned(), slug.clone())))
            })
            .ok_or_else(missing)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = unique_header(request.headers(), KEY_HEADER)?
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        if !body.is_object() {
            return Err(malformed());
        }
        let actor = state
            .session
            .resolve(&target.host, &target.holding_slug, &headers)
            .await?;
        actor.validate()?;
        target
            .backend
            .write(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: &body,
                key: Some(&key),
                actor: actor.clone(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.value()})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::owner_write::parse_owner_write;
    use serde_json::json;

    #[test]
    fn registry_and_configuration_guards() {
        assert!(parse_owner_write(&json!({"kind":"settings.initialize","recordId":"c","values":[1,2,3,4,5,6,7,8,9,10,11,12]})).is_ok());
        struct Noop;
        impl OwnerWriteBackend for Noop {
            fn write<'a>(
                &'a self,
                _: OwnerWriteRequest<'a>,
            ) -> OwnerWriteFuture<'a, OwnerWriteResponse> {
                Box::pin(async { Err(missing()) })
            }
        }
        let backend = Arc::new(Noop);
        let target = || OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_owner_write_router(vec![target()]).is_ok());
        assert!(commerce_owner_write_router(vec![target(), target()]).is_err());
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        let values = || json!([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert!(parse_owner_write(&json!({
            "kind": "settings.initialize",
            "recordId": "é".repeat(200),
            "values": values(),
        }))
        .is_ok());
        assert!(parse_owner_write(&json!({
            "kind": "settings.initialize",
            "recordId": "é".repeat(201),
            "values": values(),
        }))
        .is_err());
        assert!(parse_owner_write(&json!({
            "kind": "settings.initialize",
            "recordId": "c",
            "values": values(),
            "result": "é".repeat(65_534),
        }))
        .is_err());
    }
}
