//! Owner-local HTTP ingress for the native Commercial wave2 grant-save command.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin for the mutation, one Idempotency-Key, a bounded exact JSON body and
//! business-error mapping. Account session resolution, selected Company and the
//! serializable Holding transaction are composition responsibilities behind
//! [`GrantSaveHttpBackend`]. The router never executes SQL itself.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

pub type GrantSaveHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct GrantSaveHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct GrantSaveHttpResponse {
    pub data: serde_json::Value,
}

impl GrantSaveHttpResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}

/// Composition-owned session/scope/transaction adapter. The router never mints
/// a session, resolves an identity, or opens a transaction.
pub trait GrantSaveHttpBackend: Send + Sync {
    fn save<'a>(
        &'a self,
        request: GrantSaveHttpRequest<'a>,
    ) -> GrantSaveHttpFuture<'a, GrantSaveHttpResponse>;

    fn plan<'a>(
        &'a self,
        request: GrantSaveHttpRequest<'a>,
    ) -> GrantSaveHttpFuture<'a, GrantSaveHttpResponse> {
        Box::pin(async move {
            let input = crate::domain::wave2::GrantSaveInput::parse(request.body)?;
            let actor = caller(request.headers)?;
            bind(&actor, request.headers, request.key, &input)?;
            let plan = input.plan()?;
            Ok(GrantSaveHttpResponse {
                data: serde_json::json!({
                    "companyId": input.company_id,
                    "packageId": input.package_id,
                    "expectedVersion": plan.expected_version,
                    "nextVersion": plan.next_version,
                }),
            })
        })
    }
}

pub struct GrantSaveHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn GrantSaveHttpBackend>,
}

struct GrantSaveHttpState {
    targets: BTreeMap<(String, String), GrantSaveHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCIAL_WAVE2_REQUEST_INVALID",
        "Use one bounded Commercial grant command.",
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
        "COMMERCIAL_WAVE2_CONFIGURATION_INVALID",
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
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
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

fn target<'a>(
    state: &'a GrantSaveHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a GrantSaveHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn commercial_grant_save_router(
    targets: Vec<GrantSaveHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commercial/grant-save",
            post(save),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commercial/grant-save-plan",
            post(plan),
        )
        .with_state(Arc::new(GrantSaveHttpState {
            targets: configured,
        })))
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

async fn bounded_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

async fn save(
    State(state): State<Arc<GrantSaveHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = mutation_key(request.headers())?;
        let headers = request.headers().clone();
        let body = bounded_body(request).await?;
        target
            .backend
            .save(GrantSaveHttpRequest {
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

fn scope(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Forbidden,
                "COMMERCIAL_WAVE2_SCOPE_REQUIRED",
                "Use a current Company package assignment.",
            )
        })
}

fn bind(
    actor: &str,
    headers: &HeaderMap,
    key: Option<&CommandKey>,
    input: &crate::domain::wave2::GrantSaveInput,
) -> Result<(), BusinessError> {
    if scope(headers)? != input.company_id {
        return Err(malformed());
    }
    let key = key.ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })?;
    if actor != input.actor_id || key.as_str() != input.idempotency_key {
        return Err(crate::domain::wave2::invalid());
    }
    Ok(())
}

async fn plan(
    State(state): State<Arc<GrantSaveHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let actor = caller(request.headers())?;
        let key = mutation_key(request.headers())?;
        let headers = request.headers().clone();
        let body = bounded_body(request).await?;
        let input = crate::domain::wave2::GrantSaveInput::parse(&body)?;
        bind(&actor, &headers, Some(&key), &input)?;
        let reply = target
            .backend
            .plan(GrantSaveHttpRequest {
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
    use std::sync::Mutex;

    struct Noop;
    impl GrantSaveHttpBackend for Noop {
        fn save<'a>(
            &'a self,
            _: GrantSaveHttpRequest<'a>,
        ) -> GrantSaveHttpFuture<'a, GrantSaveHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || GrantSaveHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commercial_grant_save_router(vec![target()]).is_ok());
        assert!(commercial_grant_save_router(vec![target(), target()]).is_err());
        assert!(
            commercial_grant_save_router(vec![GrantSaveHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl GrantSaveHttpBackend for Probe {
        fn save<'a>(
            &'a self,
            request: GrantSaveHttpRequest<'a>,
        ) -> GrantSaveHttpFuture<'a, GrantSaveHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(
                    request
                        .key
                        .map(CommandKey::as_str)
                        .unwrap_or("-")
                        .to_owned(),
                );
                Ok(GrantSaveHttpResponse {
                    data: serde_json::json!({"version": 1}),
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
    async fn actual_router_retains_target_origin_key_and_error_mapping() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commercial_grant_save_router(vec![GrantSaveHttpTarget {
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
        let body = r#"{"companyId":"c","packageId":"p"}"#;
        let response = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(response.1["data"]["version"], 1);
        assert_eq!(seen.lock().unwrap().as_slice(), &["grant-key-1".to_owned()]);
        let forbidden = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: grant-key-2\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        let plan_body = r#"{"companyId":"c","packageId":"p","packageVersion":1,"state":"active","startsAt":1000,"endsAt":null,"version":2,"reason":"grant","evidence":"reviewed","updatedAt":1001,"actorId":"user-1","idempotencyKey":"grant-save-key-0123456789","requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","beforeJson":null,"afterJson":"{\"state\":\"active\"}"}"#;
        let planned = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-save-key-0123456789\r\nx-erpx-context-user: user-1\r\nx-erpx-context-company: c\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{plan_body}",
                plan_body.len()
            ),
        )
        .await;
        assert_eq!(planned.0, 200);
        assert_eq!(planned.1["data"]["companyId"], "c");
        assert_eq!(planned.1["data"]["packageId"], "p");
        assert_eq!(planned.1["data"]["expectedVersion"], 1);
        assert_eq!(planned.1["data"]["nextVersion"], 2);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["grant-key-1".to_owned()]
        );
        let actor_mismatch = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-save-key-0123456789\r\nx-erpx-context-user: user-2\r\nx-erpx-context-company: c\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{plan_body}",
                plan_body.len()
            ),
        )
        .await;
        assert_eq!(actor_mismatch.0, 422);
        assert_eq!(
            actor_mismatch.1["error"]["code"],
            "COMMERCIAL_GRANT_SAVE_INVALID"
        );
        let key_mismatch = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-key-9\r\nx-erpx-context-user: user-1\r\nx-erpx-context-company: c\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{plan_body}",
                plan_body.len()
            ),
        )
        .await;
        assert_eq!(key_mismatch.0, 422);
        assert_eq!(
            key_mismatch.1["error"]["code"],
            "COMMERCIAL_GRANT_SAVE_INVALID"
        );
        let scope_mismatch = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-save-key-0123456789\r\nx-erpx-context-user: user-1\r\nx-erpx-context-company: other\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{plan_body}",
                plan_body.len()
            ),
        )
        .await;
        assert_eq!(scope_mismatch.0, 422);
        assert_eq!(
            scope_mismatch.1["error"]["code"],
            "COMMERCIAL_WAVE2_REQUEST_INVALID"
        );
        let scope_missing = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-save-key-0123456789\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{plan_body}",
                plan_body.len()
            ),
        )
        .await;
        assert_eq!(scope_missing.0, 403);
        assert_eq!(
            scope_missing.1["error"]["code"],
            "COMMERCIAL_WAVE2_SCOPE_REQUIRED"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["grant-key-1".to_owned()]
        );
        let saved_after_plan = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: grant-key-5\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(saved_after_plan.0, 200);
        assert_eq!(saved_after_plan.1["data"]["version"], 1);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["grant-key-1".to_owned(), "grant-key-5".to_owned()]
        );
        let planned_forbidden = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/commercial/grant-save-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: grant-key-4\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(planned_forbidden.0, 403);
        server.abort();
    }
}
