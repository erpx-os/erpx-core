//! Owner-local HTTP ingress for the native Commercial owner-write registry.
//! Transport facts only: exact registered Host/Holding target, browser Origin,
//! one Idempotency-Key, bounded exact JSON and business-error mapping.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

pub type OwnerWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct OwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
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
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCIAL_OWNER_WRITE_REQUEST_INVALID",
        "Use one bounded Commercial command.",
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
        "COMMERCIAL_OWNER_WRITE_CONFIG_INVALID",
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
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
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

pub fn commercial_owner_write_router(
    targets: Vec<OwnerWriteTarget>,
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
            "/api/v1/holdings/{holding_slug}/commercial/owner-write",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commercial/owner-write-plan",
            post(plan),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

fn resolve<'a>(
    state: &'a AppState,
    request: &Request,
    slug: &str,
) -> Result<&'a OwnerWriteTarget, BusinessError> {
    let host = unique_header(request.headers(), header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .to_owned();
    let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .or_else(|| {
            origin
                .strip_prefix("https://")
                .map(|rest| match rest.rsplit_once(':') {
                    Some((value, _)) => value,
                    None => rest,
                })
                .and_then(|value| state.targets.get(&(value.to_owned(), slug.to_owned())))
        })
        .ok_or_else(missing)?;
    if origin != target.origin {
        return Err(forbidden());
    }
    Ok(target)
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
        })
        .and_then(CommandKey::new)
}

fn caller(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, CONTEXT_USER)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in to change Company packages.",
            )
        })
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = resolve(&state, &request, &slug)?;
        let key = mutation_key(request.headers())?;
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        if !body.is_object() {
            return Err(malformed());
        }
        target
            .backend
            .write(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: &body,
                key: Some(&key),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.value()})),
        Err(error) => error_response(error),
    }
}

async fn plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = resolve(&state, &request, &slug)?;
        let _actor = caller(request.headers())?;
        let key = mutation_key(request.headers())?;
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
        body.get("companyId")
            .and_then(|value| value.as_str())
            .or_else(|| body.get("holdingId").and_then(|value| value.as_str()))
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(malformed)?;
        let reply = target
            .backend
            .write(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: &body,
                key: Some(&key),
            })
            .await?;
        Ok(reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(serde_json::json!({"data": value})),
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
        assert!(
            parse_owner_write(
                &json!({"kind":"usage.seat","recordId":"h","values":["h","2026-01","u","[]","s"]})
            )
            .is_ok()
        );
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
        assert!(commercial_owner_write_router(vec![target()]).is_ok());
        assert!(commercial_owner_write_router(vec![target(), target()]).is_err());
    }

    struct Probe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl OwnerWriteBackend for Probe {
        fn write<'a>(
            &'a self,
            request: OwnerWriteRequest<'a>,
        ) -> OwnerWriteFuture<'a, OwnerWriteResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(
                    request
                        .key
                        .map(CommandKey::as_str)
                        .unwrap_or("-")
                        .to_owned(),
                );
                Ok(OwnerWriteResponse {
                    data: serde_json::json!({"id": "company-1", "kind": "review_evidence"}),
                })
            })
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn plan_route_executes_through_registered_backend() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = commercial_owner_write_router(vec![OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen: seen.clone() }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = r#"{"kind":"review.evidence","recordId":"company-1","companyId":"company-1","values":[]}"#;
        let planned = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/owner-write-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: owner-key-1\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(planned.0, 200);
        assert_eq!(planned.1["data"]["id"], "company-1");
        assert_eq!(planned.1["data"]["kind"], "review_evidence");
        assert_eq!(seen.lock().unwrap().as_slice(), &["owner-key-1".to_owned()]);
        let forbidden = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/owner-write-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: owner-key-2\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        let missing = http(
            addr,
            format!(
                "POST /api/v1/holdings/unknown/commercial/owner-write-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: owner-key-3\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(missing.0, 404);
        let _ = server.abort();
    }
}
