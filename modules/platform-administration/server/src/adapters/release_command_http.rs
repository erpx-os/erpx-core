//! Owner-local axum ingress for native Platform Administration release commands.
//!
//! Transport facts only: exact registered Holding host/origin, one bounded
//! Idempotency-Key, a typed allow-listed command with full-parity positional
//! values and a bounded JSON body. Every statement is admitted against the
//! owner allow-list before the backend is called. The router never opens a
//! transaction, mints authority or holds caller SQL.
use crate::application::release_command::admit;
use crate::domain::release_command::ReleaseCommand;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type ReleaseCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ReleaseCommandHttpResponse, BusinessError>> + Send + 'a>>;

pub struct ReleaseCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a ReleaseCommand,
    pub key: &'a CommandKey,
}

#[derive(Clone, Debug)]
pub struct ReleaseCommandHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ReleaseCommandHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned actor/authority/transaction adapter.
pub trait ReleaseCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: ReleaseCommandHttpRequest<'a>) -> ReleaseCommandHttpFuture<'a>;
}

#[derive(Clone)]
pub struct ReleaseCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn ReleaseCommandHttpBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), ReleaseCommandHttpTarget>,
}

fn invalid() -> BusinessError {
    crate::domain::release_command::invalid()
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        "PLATFORM_RELEASE_COMMAND_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.chars().count() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ReleaseCommandHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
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

async fn bounded_body(request: Request) -> Result<ReleaseCommand, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !value.is_object() {
        return Err(invalid());
    }
    let command = ReleaseCommand::parse(&value)?;
    // Admit the whole family before any backend I/O: unknown kinds or a wrong
    // bind arity can never reach the transaction.
    admit(&command)?;
    Ok(command)
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        target
            .backend
            .execute(ReleaseCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Browser-facing router: exact registered Holding host/origin + one key.
pub fn release_command_router(
    targets: Vec<ReleaseCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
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
            "/api/v1/holdings/{holding_slug}/platform/native-command",
            post(command),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{StatusCode as Code, body::Body};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl ReleaseCommandHttpBackend for Probe {
        fn execute<'a>(&'a self, request: ReleaseCommandHttpRequest<'a>) -> ReleaseCommandHttpFuture<'a> {
            self.seen.lock().unwrap().push(request.command.kind.clone());
            Box::pin(async {
                Ok(ReleaseCommandHttpResponse {
                    data: json!({"id":"ok"}),
                    context: json!({"companyId":"c-1"}),
                })
            })
        }
    }

    fn post_request(body: &str, host: &str, origin: &str, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/platform/native-command")
            .header(header::HOST, host)
            .header(header::ORIGIN, origin)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER, key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn state(probe: Arc<Probe>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: [(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                ReleaseCommandHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: probe,
                },
            )]
            .into_iter()
            .collect(),
        })
    }

    fn body() -> String {
        json!({
            "kind":"pl_release_revoke","values":[1,2,3,"c-1","r-1"],"now":42,
            "operation":"release.acceptance.revoke","recordId":"r-1",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{"id":"r-1"},"authority":{"companyId":"c-1"}
        })
        .to_string()
    }

    #[tokio::test]
    async fn forwards_admitted_command_and_key() {
        let probe = Arc::new(Probe::default());
        let response = command(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &body(),
                "acme.example.test",
                "https://acme.example.test",
                Some("release-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(*probe.seen.lock().unwrap(), vec!["pl_release_revoke"]);
    }

    #[tokio::test]
    async fn rejects_unknown_kind_before_backend() {
        let probe = Arc::new(Probe::default());
        let mut bad = body();
        bad = bad.replace("pl_release_revoke", "not_real");
        let response = command(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &bad,
                "acme.example.test",
                "https://acme.example.test",
                Some("release-key-0002"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn requires_a_mutation_key() {
        let probe = Arc::new(Probe::default());
        let response = command(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &body(),
                "acme.example.test",
                "https://acme.example.test",
                None,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }
}
