//! Owner-local HTTP ingress for the native Manufacturing production order
//! command route (`POST /production`).
//!
//! Transport facts only: registered Host/Holding target, the retained exact
//! browser-origin guard (absent allowed, present must equal), the retained
//! `Idempotency-Key` guard, bounded private JSON, the `{data}` envelope at
//! 200 and business-error mapping. Account session, Company/branch scope,
//! purchased-package admission, replay/commit, posting preparation and the
//! owner writes remain composition responsibilities supplied through the
//! backend trait. The router never mints or executes any of those facts.
//!
//! The retained route dispatches `issue`/`pass-qc`/`cancel`/`scrap` and the
//! planning/specification/accounting entities to other native owners before
//! this command; composition keeps that dispatch. This router owns the
//! retained TypeScript application actions (`reserve`, `report`, `fail-qc`,
//! `rework`, `complete-operation`) and fails native-owned actions closed in
//! the application layer, exactly as the retained application does.
use crate::domain::production_order_command::{OrderCommand, parse_order_command, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const MAX_KEY: usize = 200;

pub type ProductionOrderHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct ProductionOrderHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    /// Inbound headers so the backend can resolve the Account session proof
    /// and Holding workspace scope (precedent `PrereqHttpRequest`).
    pub headers: &'a HeaderMap,
}

/// The retained route returns only `{data}` (plus `Cache-Control`). The
/// retained `canonicalDestinationLinks` wrapper rewrites only href-like
/// string values, which the order-command result never carries.
#[derive(Clone, Debug)]
pub struct ProductionOrderHttpResponse {
    pub data: Value,
}

impl ProductionOrderHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait ProductionOrderHttpBackend: Send + Sync {
    fn change_order<'a>(
        &'a self,
        request: ProductionOrderHttpRequest<'a>,
        command: &'a OrderCommand,
        input: Value,
        key: &'a str,
    ) -> ProductionOrderHttpFuture<'a, Value>;
}

pub struct ProductionOrderHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn ProductionOrderHttpBackend>,
}

struct ProductionOrderHttpState {
    targets: BTreeMap<(String, String), ProductionOrderHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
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

/// Exact TS POST origin guard: an absent (or empty) origin is allowed, a
/// present one must equal the registered public origin. The retained route
/// tests the header with TS truthiness, so an empty value counts as absent.
fn check_origin(headers: &HeaderMap, expected: &str) -> Result<(), BusinessError> {
    match unique_header(headers, "origin")? {
        Some(origin) if !origin.is_empty() && origin != expected => Err(origin_forbidden()),
        _ => Ok(()),
    }
}

fn require_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, "idempotency-key")?
        .filter(|value| !value.is_empty())
        .ok_or_else(command_key_required)?;
    if key.chars().count() > MAX_KEY {
        return Err(request_invalid());
    }
    Ok(key.to_owned())
}

pub fn production_order_command_router(
    targets: Vec<ProductionOrderHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "MANUFACTURING_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/production",
            post(change_order),
        )
        .with_state(Arc::new(ProductionOrderHttpState {
            targets: configured,
        })))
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
    let mut response = (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn bounded(value: Value, status: StatusCode) -> Response {
    let mut response = (status, Json(value)).into_response();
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
    state: &'a ProductionOrderHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProductionOrderHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn input(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| request_invalid())
}

async fn change_order(
    State(state): State<Arc<ProductionOrderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (host, origin, holding_slug) = (
            target.host.clone(),
            target.origin.clone(),
            target.holding_slug.clone(),
        );
        check_origin(request.headers(), &origin)?;
        let key = require_key(request.headers())?;
        let headers = request.headers().clone();
        let body = input(request).await?;
        let command = parse_order_command(&body)?;
        let backend = state
            .targets
            .get(&(host.clone(), slug.clone()))
            .ok_or_else(missing)?;
        backend
            .backend
            .change_order(
                ProductionOrderHttpRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers: &headers,
                },
                &command,
                body,
                &key,
            )
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(ProductionOrderHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;

    #[test]
    fn envelope_is_exactly_data() {
        assert_eq!(
            ProductionOrderHttpResponse {
                data: json!({"id": "order-1"})
            }
            .value(),
            json!({"data": {"id": "order-1"}})
        );
    }

    #[test]
    fn origin_and_key_guards_match_the_retained_route() {
        let headers = HeaderMap::new();
        assert!(check_origin(&headers, "https://acme.jesadakorn.com").is_ok());
        assert_eq!(
            require_key(&headers).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
        let mut headers = HeaderMap::new();
        headers.insert("origin", HeaderValue::from_static("https://evil.example"));
        assert_eq!(
            check_origin(&headers, "https://acme.jesadakorn.com")
                .unwrap_err()
                .code,
            "ORIGIN_FORBIDDEN"
        );
        // The retained route tests the header with TS truthiness, so an
        // empty Origin value is allowed exactly like an absent one.
        let mut headers = HeaderMap::new();
        headers.insert("origin", HeaderValue::from_static(""));
        assert!(check_origin(&headers, "https://acme.jesadakorn.com").is_ok());
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(valid_origin("https://acme.jesadakorn.com"));
    }

    /// Fake backend in the retained external-test style: `rework` conflicts,
    /// native-owned `issue` fails closed, everything else commits the
    /// retained `{id,status,version,journalId}` result shape.
    struct Probe;

    impl ProductionOrderHttpBackend for Probe {
        fn change_order<'a>(
            &'a self,
            _: ProductionOrderHttpRequest<'a>,
            command: &'a OrderCommand,
            input: Value,
            key: &'a str,
        ) -> ProductionOrderHttpFuture<'a, Value> {
            let action = command.action.as_str();
            Box::pin(async move {
                match action {
                    "rework" => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "CONFLICT",
                        "Order changed. Reload and retry.",
                    )),
                    "issue" => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "NATIVE_MANUFACTURING_REQUIRED",
                        "The native production command is unavailable.",
                    )),
                    _ => Ok(json!({
                        "id": input.get("id").cloned().unwrap_or(Value::Null),
                        "status": "reserved",
                        "version": 3,
                        "journalId": Value::Null,
                        "key": key,
                    })),
                }
            })
        }
    }

    async fn serve_probe() -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = production_order_command_router(vec![ProductionOrderHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (
            addr,
            tokio::spawn(async move {
                let _ = serve(listener, router).await;
            }),
        )
    }

    async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status: u16 = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (
            status,
            text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned(),
        )
    }

    const HOST: &str = "Host: acme.example.test\r\n";
    const ORIGIN: &str = "Origin: https://acme.example.test\r\n";
    const KEY: &str = "Idempotency-Key: order-key-1\r\n";
    const RESERVE_BODY: &str = "{\"id\":\"order-1\",\"action\":\"reserve\",\"expectedVersion\":2,\"expiresAt\":1900000000000,\"reason\":\"reserve materials for the run\"}";
    const SUCCESS_BODY: &str = "{\"data\":{\"id\":\"order-1\",\"journalId\":null,\"key\":\"order-key-1\",\"status\":\"reserved\",\"version\":3}}";

    fn post(body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}{ORIGIN}{KEY}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn reserve_success_is_200_with_exact_data_bytes() {
        let (addr, server) = serve_probe().await;
        let result = call(addr, post(RESERVE_BODY)).await;
        server.abort();
        assert_eq!(result, (200, SUCCESS_BODY.to_owned()));
    }

    #[tokio::test]
    async fn absent_and_empty_origins_are_allowed_like_the_retained_route() {
        let (addr, server) = serve_probe().await;
        let absent = call(
            addr,
            post(RESERVE_BODY).replace("Origin: https://acme.example.test\r\n", ""),
        )
        .await;
        let empty = call(
            addr,
            post(RESERVE_BODY).replace("Origin: https://acme.example.test", "Origin:"),
        )
        .await;
        server.abort();
        assert_eq!(absent, (200, SUCCESS_BODY.to_owned()));
        assert_eq!(empty, (200, SUCCESS_BODY.to_owned()));
    }

    #[tokio::test]
    async fn guard_and_schema_errors_have_exact_bodies() {
        let (addr, server) = serve_probe().await;
        let missing_key = call(
            addr,
            format!(
                "POST /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}{ORIGIN}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{RESERVE_BODY}",
                RESERVE_BODY.len()
            ),
        )
        .await;
        let foreign_origin = call(
            addr,
            post(RESERVE_BODY).replace(
                "Origin: https://acme.example.test",
                "Origin: https://evil.example.test",
            ),
        )
        .await;
        let unknown_host = call(
            addr,
            post(RESERVE_BODY).replace("Host: acme.example.test", "Host: attacker.example.test"),
        )
        .await;
        let malformed_json = call(addr, post("not-json")).await;
        let schema_violation = call(
            addr,
            post("{\"id\":\"order-1\",\"action\":\"explode\",\"expectedVersion\":1,\"reason\":\"long enough reason\"}"),
        )
        .await;
        server.abort();
        assert_eq!(
            missing_key,
            (422, "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Idempotency-Key is required.\"}}".to_owned())
        );
        assert_eq!(
            foreign_origin,
            (403, "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}".to_owned())
        );
        assert_eq!(
            unknown_host,
            (
                404,
                "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}".to_owned()
            )
        );
        let invalid = "{\"error\":{\"code\":\"MANUFACTURING_ORDER_REQUEST_INVALID\",\"message\":\"Review the production order command details.\"}}".to_owned();
        assert_eq!(malformed_json, (422, invalid.clone()));
        assert_eq!(schema_violation, (422, invalid));
    }

    #[tokio::test]
    async fn backend_errors_have_exact_bodies() {
        let (addr, server) = serve_probe().await;
        let conflict = call(
            addr,
            post("{\"id\":\"order-1\",\"action\":\"rework\",\"expectedVersion\":2,\"reason\":\"send failed output back to work\"}"),
        )
        .await;
        let native_owned = call(
            addr,
            post("{\"id\":\"order-1\",\"action\":\"issue\",\"expectedVersion\":2,\"reason\":\"issue materials to the run\"}"),
        )
        .await;
        let get = call(
            addr,
            format!(
                "GET /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n"
            ),
        )
        .await;
        server.abort();
        assert_eq!(
            conflict,
            (409, "{\"error\":{\"code\":\"CONFLICT\",\"message\":\"Order changed. Reload and retry.\"}}".to_owned())
        );
        assert_eq!(
            native_owned,
            (
                503,
                "{\"error\":{\"code\":\"NATIVE_MANUFACTURING_REQUIRED\",\"message\":\"The native production command is unavailable.\"}}".to_owned()
            )
        );
        assert_eq!(get, (405, String::new()));
    }

    #[tokio::test]
    async fn transport_boundaries_have_exact_bodies() {
        let (addr, server) = serve_probe().await;
        let invalid =
            "{\"error\":{\"code\":\"MANUFACTURING_ORDER_REQUEST_INVALID\",\"message\":\"Review the production order command details.\"}}".to_owned();
        let empty_key = call(
            addr,
            post(RESERVE_BODY).replace(KEY, "Idempotency-Key:\r\n"),
        )
        .await;
        let duplicate_key = call(
            addr,
            post(RESERVE_BODY).replace(KEY, &format!("{KEY}{KEY}")),
        )
        .await;
        let duplicate_origin = call(
            addr,
            post(RESERVE_BODY).replace(ORIGIN, &format!("{ORIGIN}{ORIGIN}")),
        )
        .await;
        let long_key = call(
            addr,
            post(RESERVE_BODY).replace(
                KEY,
                &format!("Idempotency-Key: {}\r\n", "k".repeat(MAX_KEY + 1)),
            ),
        )
        .await;
        let oversized_body = call(addr, post(&" ".repeat(BODY_LIMIT + 1))).await;
        let wrong_slug = call(
            addr,
            post(RESERVE_BODY).replace("/holdings/acme/production", "/holdings/other/production"),
        )
        .await;
        server.abort();
        assert_eq!(
            empty_key,
            (422, "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Idempotency-Key is required.\"}}".to_owned())
        );
        assert_eq!(duplicate_key, (422, invalid.clone()));
        assert_eq!(duplicate_origin, (422, invalid.clone()));
        assert_eq!(long_key, (422, invalid.clone()));
        assert_eq!(oversized_body, (422, invalid));
        assert_eq!(
            wrong_slug,
            (
                404,
                "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}".to_owned()
            )
        );
    }
}
