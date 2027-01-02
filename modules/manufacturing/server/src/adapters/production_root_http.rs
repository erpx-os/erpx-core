//! Owner-local HTTP ingress for the native Manufacturing production root
//! (`POST /api/v1/holdings/{holdingSlug}/production`).
//!
//! Transport facts only: registered Host/Holding target, the retained exact
//! browser-origin guard (absent or empty allowed, present must equal), the
//! retained `Idempotency-Key` guard, bounded private JSON, and the `{data}`
//! envelope at 200. The body then dispatches in retained route order
//! (see `domain::production_root`): Planning entities, the Manufacturing
//! specification and the native order actions forward through the one
//! native-command port; the accounting entity forwards through the wave-3
//! accounting port; everything else parses as the retained order command
//! and reaches the order backend. Session, Company/branch scope, purchased
//! admission, replay/commit and the forwarded transports remain composition
//! responsibilities supplied through the backend trait; this router never
//! mints or executes any of those facts. A `None` port result means the
//! native transport is not configured, which the retained route surfaces as
//! the branch-exact 503 below. The initial-physical-stock and posting-setup
//! subtrees are separate slices and are not served here.
use crate::domain::production_order_command::{OrderCommand, parse_order_command, request_invalid};
use crate::domain::production_root::{RootDispatch, classify};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const MAX_KEY: usize = 200;

pub type ProductionRootFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct ProductionRootHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    /// Inbound headers so the backend can resolve the Account session proof
    /// and Holding workspace scope (precedent `ProductionOrderHttpRequest`).
    pub headers: &'a HeaderMap,
}

/// The retained route returns only `{data}` (plus `Cache-Control`), wrapped
/// in `canonicalDestinationLinks`, which rewrites only href-like string
/// values; no forwarded or order payload here carries one.
#[derive(Clone, Debug)]
pub struct ProductionRootHttpResponse {
    pub data: Value,
}

impl ProductionRootHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait ProductionRootBackend: Send + Sync {
    /// The one native transport the retained route calls for Planning,
    /// specification and native-order forwards. `Ok(None)` means no native
    /// transport is configured (the retained `undefined` result).
    fn native_command<'a>(
        &'a self,
        request: ProductionRootHttpRequest<'a>,
        path: &'a str,
        input: &'a Value,
        key: &'a str,
    ) -> ProductionRootFuture<'a, Option<Value>>;

    /// The wave-3 accounting-profile transport. `review_id` is the retained
    /// `{review: id}` kind when the body carried a string `id`, else the
    /// `{create: true}` kind. `Ok(None)` means unconfigured.
    fn accounting_command<'a>(
        &'a self,
        request: ProductionRootHttpRequest<'a>,
        review_id: Option<&'a str>,
        input: &'a Value,
        key: &'a str,
    ) -> ProductionRootFuture<'a, Option<Value>>;

    /// The retained order command (`reserve`, `report`, `fail-qc`, `rework`,
    /// `complete-operation`), already parsed from `input`.
    fn change_order<'a>(
        &'a self,
        request: ProductionRootHttpRequest<'a>,
        command: &'a OrderCommand,
        input: Value,
        key: &'a str,
    ) -> ProductionRootFuture<'a, Value>;
}

pub struct ProductionRootHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn ProductionRootBackend>,
}

struct ProductionRootHttpState {
    targets: BTreeMap<(String, String), ProductionRootHttpTarget>,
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

fn planning_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PLANNING_UNAVAILABLE",
        "The native Planning service is unavailable.",
    )
}

fn manufacturing_unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_MANUFACTURING_UNAVAILABLE",
        message,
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
/// present one must equal the registered public origin.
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

pub fn production_root_router(
    targets: Vec<ProductionRootHttpTarget>,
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
            post(change_production),
        )
        .with_state(Arc::new(ProductionRootHttpState {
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
    state: &'a ProductionRootHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProductionRootHttpTarget, BusinessError> {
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

async fn change_production(
    State(state): State<Arc<ProductionRootHttpState>>,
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
        let backend = &state
            .targets
            .get(&(host.clone(), slug.clone()))
            .ok_or_else(missing)?
            .backend;
        let request = ProductionRootHttpRequest {
            host: &host,
            holding_slug: &holding_slug,
            headers: &headers,
        };
        match classify(&body) {
            RootDispatch::Planning(path) => backend
                .native_command(request, &path, &body, &key)
                .await?
                .ok_or_else(planning_unavailable),
            RootDispatch::Specification(path) => backend
                .native_command(request, &path, &body, &key)
                .await?
                .ok_or_else(|| {
                    manufacturing_unavailable("The native Manufacturing service is unavailable.")
                }),
            RootDispatch::NativeOrder(path) => backend
                .native_command(request, &path, &body, &key)
                .await?
                .ok_or_else(|| {
                    manufacturing_unavailable(
                        "The native Manufacturing order command is unavailable.",
                    )
                }),
            RootDispatch::Accounting(review_id) => backend
                .accounting_command(request, review_id.as_deref(), &body, &key)
                .await?
                .ok_or_else(|| {
                    manufacturing_unavailable(
                        "The native Manufacturing accounting command is unavailable.",
                    )
                }),
            RootDispatch::Order => {
                let command = parse_order_command(&body)?;
                backend.change_order(request, &command, body, &key).await
            }
        }
    }
    .await;
    match result {
        Ok(data) => bounded(ProductionRootHttpResponse { data }.value(), StatusCode::OK),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Forward,
        Unavailable,
        Conflict,
    }

    #[derive(Default)]
    struct Probe {
        mode: Mode,
        native_paths: Mutex<Vec<String>>,
        reviews: Mutex<Vec<Option<String>>>,
        orders: Mutex<Vec<String>>,
    }

    impl Probe {
        fn new(mode: Mode) -> Self {
            Self {
                mode,
                ..Self::default()
            }
        }

        fn outcome(&self, data: Value) -> Result<Option<Value>, BusinessError> {
            match self.mode {
                Mode::Forward => Ok(Some(data)),
                Mode::Unavailable => Ok(None),
                Mode::Conflict => Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Order changed. Reload and retry.",
                )),
            }
        }
    }

    impl ProductionRootBackend for Probe {
        fn native_command<'a>(
            &'a self,
            _: ProductionRootHttpRequest<'a>,
            path: &'a str,
            _: &'a Value,
            key: &'a str,
        ) -> ProductionRootFuture<'a, Option<Value>> {
            self.native_paths.lock().unwrap().push(path.to_owned());
            let data = json!({"path": path, "key": key});
            Box::pin(async move { self.outcome(data) })
        }

        fn accounting_command<'a>(
            &'a self,
            _: ProductionRootHttpRequest<'a>,
            review_id: Option<&'a str>,
            _: &'a Value,
            _: &'a str,
        ) -> ProductionRootFuture<'a, Option<Value>> {
            self.reviews
                .lock()
                .unwrap()
                .push(review_id.map(ToOwned::to_owned));
            let data =
                json!({"id": review_id.unwrap_or("new-profile"), "status": "draft", "version": 1});
            Box::pin(async move { self.outcome(data) })
        }

        fn change_order<'a>(
            &'a self,
            _: ProductionRootHttpRequest<'a>,
            command: &'a OrderCommand,
            _: Value,
            key: &'a str,
        ) -> ProductionRootFuture<'a, Value> {
            self.orders
                .lock()
                .unwrap()
                .push(command.action.as_str().to_owned());
            let action = command.action.as_str();
            Box::pin(async move {
                Ok(
                    json!({"id": "order-1", "status": "reserved", "version": 3, "journalId": null, "action": action, "key": key}),
                )
            })
        }
    }

    impl Default for Mode {
        fn default() -> Self {
            Self::Forward
        }
    }

    fn target(probe: Arc<Probe>) -> ProductionRootHttpTarget {
        ProductionRootHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe,
        }
    }

    async fn serve_probe(
        mode: Mode,
    ) -> (
        Arc<Probe>,
        std::net::SocketAddr,
        tokio::task::JoinHandle<()>,
    ) {
        let probe = Arc::new(Probe::new(mode));
        let router = production_root_router(vec![target(probe.clone())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (
            probe,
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
    const KEY: &str = "Idempotency-Key: root-key-1\r\n";

    fn post(body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}{ORIGIN}{KEY}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn order_action_reaches_the_order_backend() {
        let (probe, addr, server) = serve_probe(Mode::Forward).await;
        let body = "{\"id\":\"order-1\",\"action\":\"reserve\",\"expectedVersion\":2,\"expiresAt\":1900000000000,\"reason\":\"reserve materials for the run\"}";
        let result = call(addr, post(body)).await;
        server.abort();
        assert_eq!(
            result,
            (200, "{\"data\":{\"action\":\"reserve\",\"id\":\"order-1\",\"journalId\":null,\"key\":\"root-key-1\",\"status\":\"reserved\",\"version\":3}}".to_owned())
        );
        assert_eq!(*probe.orders.lock().unwrap(), vec!["reserve".to_owned()]);
        assert!(probe.native_paths.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn planning_entities_forward_with_route_paths() {
        let (probe, addr, server) = serve_probe(Mode::Forward).await;
        for body in [
            "{\"entity\":\"resource\"}",
            "{\"entity\":\"resource\",\"id\":\"res 1\"}",
            "{\"entity\":\"resource-calendar\"}",
            "{\"entity\":\"scenario\",\"id\":\"sc-1\"}",
            "{\"entity\":\"recommendation\",\"id\":\"rec-1\"}",
        ] {
            let (status, _) = call(addr, post(body)).await;
            assert_eq!(status, 200, "{body}");
        }
        server.abort();
        assert_eq!(
            *probe.native_paths.lock().unwrap(),
            vec![
                "/planning/resources".to_owned(),
                "/planning/resources/res%201".to_owned(),
                "/planning/resources/undefined/calendar".to_owned(),
                "/planning/scenarios/sc-1".to_owned(),
                "/planning/recommendations/rec-1".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn specification_and_native_actions_forward_with_route_paths() {
        let (probe, addr, server) = serve_probe(Mode::Forward).await;
        for body in [
            "{\"entity\":\"specification\"}",
            "{\"entity\":\"specification\",\"id\":\"spec-1\"}",
            "{\"id\":\"order-1\",\"action\":\"issue\"}",
            "{\"id\":\"order-1\",\"action\":\"pass-qc\"}",
            "{\"id\":\"order-1\",\"action\":\"cancel\"}",
            "{\"id\":\"order-1\",\"action\":\"scrap\"}",
        ] {
            let (status, _) = call(addr, post(body)).await;
            assert_eq!(status, 200, "{body}");
        }
        server.abort();
        assert_eq!(
            *probe.native_paths.lock().unwrap(),
            vec![
                "/manufacturing/specifications".to_owned(),
                "/manufacturing/specifications/spec-1".to_owned(),
                "/manufacturing/orders/order-1/issue".to_owned(),
                "/manufacturing/orders/order-1/pass-qc".to_owned(),
                "/manufacturing/orders/order-1/cancel".to_owned(),
                "/manufacturing/orders/order-1/scrap".to_owned(),
            ]
        );
        assert!(probe.orders.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn accounting_forwards_create_and_review_kinds() {
        let (probe, addr, server) = serve_probe(Mode::Forward).await;
        let created = call(addr, post("{\"entity\":\"accounting\"}")).await;
        let reviewed = call(addr, post("{\"entity\":\"accounting\",\"id\":\"prof-1\"}")).await;
        server.abort();
        assert_eq!(created.0, 200);
        assert_eq!(reviewed.0, 200);
        assert_eq!(
            *probe.reviews.lock().unwrap(),
            vec![None, Some("prof-1".to_owned())]
        );
    }

    #[tokio::test]
    async fn unconfigured_transports_are_branch_exact_503s() {
        let (_, addr, server) = serve_probe(Mode::Unavailable).await;
        let planning = call(addr, post("{\"entity\":\"scenario\"}")).await;
        let specification = call(addr, post("{\"entity\":\"specification\"}")).await;
        let order = call(addr, post("{\"id\":\"order-1\",\"action\":\"issue\"}")).await;
        let accounting = call(addr, post("{\"entity\":\"accounting\"}")).await;
        server.abort();
        assert_eq!(
            planning,
            (503, "{\"error\":{\"code\":\"NATIVE_PLANNING_UNAVAILABLE\",\"message\":\"The native Planning service is unavailable.\"}}".to_owned())
        );
        assert_eq!(
            specification,
            (503, "{\"error\":{\"code\":\"NATIVE_MANUFACTURING_UNAVAILABLE\",\"message\":\"The native Manufacturing service is unavailable.\"}}".to_owned())
        );
        assert_eq!(
            order,
            (503, "{\"error\":{\"code\":\"NATIVE_MANUFACTURING_UNAVAILABLE\",\"message\":\"The native Manufacturing order command is unavailable.\"}}".to_owned())
        );
        assert_eq!(
            accounting,
            (503, "{\"error\":{\"code\":\"NATIVE_MANUFACTURING_UNAVAILABLE\",\"message\":\"The native Manufacturing accounting command is unavailable.\"}}".to_owned())
        );
    }

    #[tokio::test]
    async fn guards_run_before_any_dispatch() {
        let (probe, addr, server) = serve_probe(Mode::Forward).await;
        let body = "{\"entity\":\"scenario\"}";
        let missing_key = call(
            addr,
            format!(
                "POST /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}{ORIGIN}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        let foreign_origin = call(
            addr,
            post(body).replace(
                "Origin: https://acme.example.test",
                "Origin: https://evil.example.test",
            ),
        )
        .await;
        let unknown_host = call(
            addr,
            post(body).replace("Host: acme.example.test", "Host: attacker.example.test"),
        )
        .await;
        let malformed = call(addr, post("not-json")).await;
        let bad_action = call(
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
        assert_eq!(malformed, (422, invalid.clone()));
        assert_eq!(bad_action, (422, invalid));
        assert!(probe.native_paths.lock().unwrap().is_empty());
        assert!(probe.orders.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_errors_propagate_with_exact_body() {
        let (_, addr, server) = serve_probe(Mode::Conflict).await;
        let result = call(addr, post("{\"entity\":\"scenario\"}")).await;
        let get = call(
            addr,
            format!(
                "GET /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n"
            ),
        )
        .await;
        server.abort();
        assert_eq!(
            result,
            (409, "{\"error\":{\"code\":\"CONFLICT\",\"message\":\"Order changed. Reload and retry.\"}}".to_owned())
        );
        assert_eq!(get, (405, String::new()));
    }

    #[test]
    fn duplicate_targets_are_rejected() {
        let probe = Arc::new(Probe::new(Mode::Forward));
        assert!(production_root_router(vec![target(probe.clone()), target(probe)]).is_err());
    }
}
