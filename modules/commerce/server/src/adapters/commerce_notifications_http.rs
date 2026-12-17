//! Owner-local HTTP ingress for native Commerce customer-notification commands
//! (`POST /commerce/fulfillments/{id}/notify`,
//! `/commerce/customer-notifications/settings`,
//! `/commerce/customer-notifications/{id}/reconcile|retry`, successor
//! of the TS catch-all notification POST branches). Body limit
//! mirrors the Sales notification routers (16 KiB). Transport facts only: exact registered
//! Host/Holding target, exact origin, no query string, one
//! Idempotency-Key, bounded exact JSON body. Session, shipment permission, context
//! binding and the serializable notification unit remain composition
//! responsibilities; the composed backend forwards to the native
//! Sales notification backends, which execute the owner SQL in Rust.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type CommerceNotificationsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CommerceNotificationsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: Option<&'a Value>,
    pub key: Option<&'a CommandKey>,
    pub id: Option<&'a str>,
}

pub trait CommerceNotificationsHttpBackend: Send + Sync {
    fn notify<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value>;
    fn update_settings<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value>;
    fn reconcile<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value>;
    fn retry<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value>;
}

pub struct CommerceNotificationsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommerceNotificationsHttpBackend>,
}

struct State2 {
    targets: BTreeMap<(String, String), CommerceNotificationsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_NOTIFICATION_REQUEST_INVALID",
        "Use one bounded notification request.",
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
        "COMMERCE_NOTIFICATION_CONFIGURATION_INVALID",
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

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": body}))).into_response();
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

#[derive(Clone, Copy)]
enum Command {
    Notify,
    Settings,
    Reconcile,
    Retry,
}

pub fn commerce_notifications_http_router(
    targets: Vec<CommerceNotificationsHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commerce/fulfillments/{id}/notify",
            post(notify_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/customer-notifications/settings",
            post(settings_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/customer-notifications/{id}/reconcile",
            post(reconcile_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/customer-notifications/{id}/retry",
            post(retry_handler),
        )
        .with_state(Arc::new(State2 {
            targets: configured,
        })))
}

async fn run(
    state: Arc<State2>,
    slug: String,
    id: Option<String>,
    request: Request,
    command: Command,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let host = unique_header(&headers, header::HOST)?
            .filter(|v| !v.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .ok_or_else(missing)?;
        // TS route parity (commerce [...path] route): absent Origin is
        // served; a present Origin must be the exact registered origin.
        let origin = unique_header(&headers, ORIGIN_HEADER)?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(forbidden());
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                )
            })
            .and_then(CommandKey::new)?;
        let backend = target.backend.clone();
        let host_owned = target.host.clone();
        let slug_owned = target.holding_slug.clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        if !body.is_object() {
            return Err(malformed());
        }
        let req = CommerceNotificationsHttpRequest {
            host: &host_owned,
            holding_slug: &slug_owned,
            headers: &headers,
            body: Some(&body),
            key: Some(&key),
            id: id.as_deref(),
        };
        match command {
            Command::Notify => backend.notify(req).await,
            Command::Settings => backend.update_settings(req).await,
            Command::Reconcile => backend.reconcile(req).await,
            Command::Retry => backend.retry(req).await,
        }
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

async fn notify_handler(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, Some(id), request, Command::Notify).await
}
async fn settings_handler(
    State(state): State<Arc<State2>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    run(state, slug, None, request, Command::Settings).await
}
async fn reconcile_handler(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, Some(id), request, Command::Reconcile).await
}
async fn retry_handler(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, Some(id), request, Command::Retry).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Noop;
    impl CommerceNotificationsHttpBackend for Noop {
        fn notify<'a>(
            &'a self,
            _: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn update_settings<'a>(
            &'a self,
            _: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn reconcile<'a>(
            &'a self,
            _: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn retry<'a>(
            &'a self,
            _: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl Probe {
        fn record(&self, op: &str, request: &CommerceNotificationsHttpRequest<'_>) -> String {
            let id = request.id.unwrap_or("-").to_owned();
            self.seen.lock().unwrap().push(format!(
                "{op}|{}|{}|{id}|{}",
                request.host,
                request.holding_slug,
                request.key.map_or("", |k| k.as_str())
            ));
            id
        }
    }
    impl CommerceNotificationsHttpBackend for Probe {
        fn notify<'a>(
            &'a self,
            request: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            let id = self.record("notify", &request);
            Box::pin(async move { Ok(serde_json::json!({"fulfillmentId":id,"queued":true})) })
        }
        fn update_settings<'a>(
            &'a self,
            request: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            self.record("settings", &request);
            Box::pin(async { Ok(serde_json::json!({"updated":true})) })
        }
        fn reconcile<'a>(
            &'a self,
            request: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            let id = self.record("reconcile", &request);
            Box::pin(async move { Ok(serde_json::json!({"notificationId":id,"reconciled":true})) })
        }
        fn retry<'a>(
            &'a self,
            request: CommerceNotificationsHttpRequest<'a>,
        ) -> CommerceNotificationsHttpFuture<'a, Value> {
            let id = self.record("retry", &request);
            Box::pin(async move { Ok(serde_json::json!({"notificationId":id,"retried":true})) })
        }
    }

    const NOTIFY: &str = "/api/v1/holdings/acme/commerce/fulfillments/ful-1/notify";
    const SETTINGS: &str = "/api/v1/holdings/acme/commerce/customer-notifications/settings";
    const RECONCILE: &str =
        "/api/v1/holdings/acme/commerce/customer-notifications/ntf-1/reconcile";
    const RETRY: &str = "/api/v1/holdings/acme/commerce/customer-notifications/ntf-1/retry";
    const BODY: &str = r#"{"locale":"en"}"#;

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_notifications_http_router(vec![CommerceNotificationsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(probe),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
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
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(path: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        let key = key.map_or_else(String::new, |v| format!("Idempotency-Key: {v}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\n{origin}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn CommerceNotificationsHttpBackend> = Arc::new(Noop);
        let target = || CommerceNotificationsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_notifications_http_router(vec![]).is_err());
        assert!(commerce_notifications_http_router(vec![target(), target()]).is_err());
    }

    #[tokio::test]
    async fn notify_settings_reconcile_retry_reach_backend_with_key_and_id() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: Arc::clone(&seen),
        })
        .await;
        for (path, key) in [
            (NOTIFY, "key-0001"),
            (SETTINGS, "key-0002"),
            (RECONCILE, "key-0003"),
            (RETRY, "key-0004"),
        ] {
            let (status, body) = http(
                addr,
                post(
                    path,
                    Some("https://acme.example.test"),
                    Some(key),
                    BODY,
                ),
            )
            .await;
            assert_eq!(status, 200, "{path}: {body}");
            assert!(body["data"].is_object());
        }
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "notify|acme.example.test|acme|ful-1|key-0001",
                "settings|acme.example.test|acme|-|key-0002",
                "reconcile|acme.example.test|acme|ntf-1|key-0003",
                "retry|acme.example.test|acme|ntf-1|key-0004",
            ]
        );
    }

    #[tokio::test]
    async fn rejects_missing_key_wrong_origin_and_unknown_holding() {
        let addr = server(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        })
        .await;
        let (status, body) = http(addr, post(NOTIFY, None, None, BODY)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, body) = http(
            addr,
            post(NOTIFY, Some("https://evil.example.test"), Some("key-0001"), BODY),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let unknown = post(NOTIFY, None, Some("key-0001"), BODY).replace("acme", "other");
        let (status, _) = http(addr, unknown).await;
        assert_eq!(status, 404);
    }
}

