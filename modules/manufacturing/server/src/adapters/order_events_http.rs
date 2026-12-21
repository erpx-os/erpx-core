//! Owner-local axum ingress for the production order-events owner read.
//!
//! Target/host isolation and error mapping follow the lane-28 owner routes and
//! the native production accounting-profiles reader. The handler never accepts
//! SQL and never falls back to a TypeScript reader: the injected owner reader
//! executes the single Manufacturing-owned SELECT and returns the complete
//! immutable history projection.

use crate::adapters::order_events_postgres::PgOrderEventsRead;
use crate::application::order_events::{OrderEventsHandler, OrderEventsQuery, OrderEventsRead};
use crate::domain::order_events::validate_order;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Exact registered Holding target for this owner route.
pub struct OrderEventsTarget {
    pub host: String,
    pub holding_slug: String,
}

struct TargetHandlers {
    events: OrderEventsHandler,
}

struct OrderEventsState {
    targets: BTreeMap<(String, String), TargetHandlers>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ORDER_EVENTS_REQUEST_INVALID",
        "Use one bounded Manufacturing order-events read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ORDER_EVENTS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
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

fn assemble(targets: BTreeMap<(String, String), TargetHandlers>) -> Result<Router, BusinessError> {
    if targets.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/production/orders/{order_id}/events",
            get(order_events),
        )
        .with_state(Arc::new(OrderEventsState { targets })))
}

fn handlers(reader: Arc<dyn OrderEventsRead>) -> TargetHandlers {
    TargetHandlers {
        events: OrderEventsHandler::new(reader),
    }
}

/// Build from one owner pool shared by all targets.
pub fn router(
    pool: DatabasePool,
    targets: Vec<OrderEventsTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

/// Build with one owner reader per target/pool, keyed by `(host, holding_slug)`.
pub fn router_for_holdings(
    targets: Vec<(OrderEventsTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    handlers(Arc::new(PgOrderEventsRead::new(pool))),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    assemble(configured)
}

/// Reader-injected variant used by unit tests and by a composition that already
/// owns the pooled reader instance.
pub fn router_with_reader(
    reader: Arc<dyn OrderEventsRead>,
    targets: Vec<OrderEventsTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    handlers(reader.clone()),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    assemble(configured)
}

fn resolve_target<'a>(
    state: &'a OrderEventsState,
    slug: &str,
    headers: &HeaderMap,
) -> Result<&'a TargetHandlers, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn order_events(
    State(state): State<Arc<OrderEventsState>>,
    Path((slug, order_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let handlers = resolve_target(&state, &slug, &headers)?;
        validate_order(&order_id).map_err(|_| invalid())?;
        let query = OrderEventsQuery::new(&order_id).map_err(|_| invalid())?;
        let rows = handlers.events.handle(query).await?;
        let body = serde_json::to_value(&rows).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "MANUFACTURING_ORDER_EVENTS_UNAVAILABLE",
                "The native Manufacturing order-events read is unavailable.",
            )
        })?;
        Ok::<_, BusinessError>(serde_json::json!({"data": body}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::order_events::OrderEventRow;
    use erpx_platform_runtime_server::public::http_support::serve;

    #[derive(Clone)]
    struct Probe;

    impl OrderEventsRead for Probe {
        fn events<'a>(
            &'a self,
            order_id: &'a str,
        ) -> crate::application::order_events::OrderEventsReadFuture<'a, Vec<OrderEventRow>>
        {
            let valid = validate_order(order_id).is_ok();
            Box::pin(async move {
                if !valid || order_id == "order-empty" {
                    return Ok(vec![]);
                }
                Ok(vec![OrderEventRow {
                    id: "event-1".into(),
                    order_id: order_id.to_owned(),
                    version: 2,
                    action: "issue".into(),
                    actor_id: "user-1".into(),
                    reason: "issued materials".into(),
                    status: "in_progress".into(),
                    details_json: "{}".into(),
                    created_at: 1_700_000_000_000,
                }])
            })
        }
    }

    #[derive(Clone)]
    struct Failing;

    impl OrderEventsRead for Failing {
        fn events<'a>(
            &'a self,
            _order_id: &'a str,
        ) -> crate::application::order_events::OrderEventsReadFuture<'a, Vec<OrderEventRow>>
        {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "MANUFACTURING_ORDER_EVENTS_UNAVAILABLE",
                    "The native Manufacturing order-events read is unavailable.",
                ))
            })
        }
    }

    fn target() -> OrderEventsTarget {
        OrderEventsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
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

    async fn serve_probe() -> (u16, tokio::task::JoinHandle<()>) {
        serve_with(Arc::new(Probe)).await
    }

    async fn serve_with(reader: Arc<dyn OrderEventsRead>) -> (u16, tokio::task::JoinHandle<()>) {
        let router = router_with_reader(reader, vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes).await;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let mut parts = text.splitn(2, "\r\n\r\n");
        let head = parts.next().unwrap_or("").to_owned();
        let body = parts.next().unwrap_or("").to_owned();
        (status, head, body)
    }

    fn request(order_id: &str, host: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/production/orders/{order_id}/events HTTP/1.1\r\n\
             Host: {host}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
        )
    }

    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const INVALID_BODY: &str = r#"{"error":{"code":"MANUFACTURING_ORDER_EVENTS_REQUEST_INVALID","message":"Use one bounded Manufacturing order-events read."}}"#;
    const UNAVAILABLE_BODY: &str = r#"{"error":{"code":"MANUFACTURING_ORDER_EVENTS_UNAVAILABLE","message":"The native Manufacturing order-events read is unavailable."}}"#;

    #[tokio::test]
    async fn order_events_payload_parity() {
        let (port, server) = serve_probe().await;
        let (status, head, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("order-1", "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"data":[{"action":"issue","actor_id":"user-1","created_at":1700000000000,"details_json":"{}","id":"event-1","order_id":"order-1","reason":"issued materials","status":"in_progress","version":2}]}"#
        );
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    }

    #[tokio::test]
    async fn empty_history_returns_empty_data() {
        let (port, server) = serve_probe().await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("order-empty", "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::json!({"data": []}));
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let (port, server) = serve_probe().await;
        let (status, _, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("order-1", "attacker.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body, NOT_FOUND_BODY);
    }

    #[tokio::test]
    async fn missing_host_fails_closed() {
        let (port, server) = serve_probe().await;
        let (status, _, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            "GET /api/v1/holdings/acme/production/orders/order-1/events HTTP/1.0\r\n\
             Connection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body, NOT_FOUND_BODY);
    }

    #[tokio::test]
    async fn duplicate_host_fails_closed() {
        let (port, server) = serve_probe().await;
        let (status, _, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            "GET /api/v1/holdings/acme/production/orders/order-1/events HTTP/1.1\r\n\
             Host: acme.example.test\r\nHost: acme.example.test\r\n\
             Connection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body, INVALID_BODY);
    }

    #[tokio::test]
    async fn invalid_order_id_fails_closed() {
        let (port, server) = serve_probe().await;
        let long_id = "x".repeat(201);
        let (status, _, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(&long_id, "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body, INVALID_BODY);
    }

    #[tokio::test]
    async fn reader_failure_fails_closed() {
        let (port, server) = serve_with(Arc::new(Failing)).await;
        let (status, _, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("order-1", "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 503);
        assert_eq!(body, UNAVAILABLE_BODY);
    }

    #[tokio::test]
    async fn non_get_method_is_not_served() {
        let (port, server) = serve_probe().await;
        let (status, head, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            "POST /api/v1/holdings/acme/production/orders/order-1/events HTTP/1.1\r\n\
             Host: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        server.abort();
        assert_eq!(status, 405);
        assert!(head.contains("allow: GET,HEAD"), "{head}");
        assert_eq!(body, "");
    }

    #[tokio::test]
    async fn transport_boundaries_have_exact_bodies() {
        let (port, server) = serve_probe().await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let wrong_slug = http_raw(
            addr,
            "GET /api/v1/holdings/other/production/orders/order-1/events HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        let unknown_path = http_raw(
            addr,
            "GET /api/v1/holdings/acme/production/orders/order-1/unknown HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        let trailing_slash = http_raw(
            addr,
            "GET /api/v1/holdings/acme/production/orders/order-1/events/ HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        let missing_segment = http_raw(
            addr,
            "GET /api/v1/holdings/acme/production/orders//events HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        let query_string = http_raw(
            addr,
            "GET /api/v1/holdings/acme/production/orders/order-1/events?ignored=1 HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        let empty_history = http_raw(addr, request("order-empty", "acme.example.test")).await;
        let control_order_id = http_raw(
            addr,
            "GET /api/v1/holdings/acme/production/orders/bad%00id/events HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        server.abort();
        assert_eq!(wrong_slug.0, 404);
        assert_eq!(wrong_slug.2, NOT_FOUND_BODY);
        assert_eq!(unknown_path.0, 404);
        assert_eq!(unknown_path.2, "");
        assert_eq!(trailing_slash.0, 404);
        assert_eq!(trailing_slash.2, "");
        assert_eq!(missing_segment.0, 422);
        assert_eq!(missing_segment.2, INVALID_BODY);
        assert_eq!(query_string.0, 200);
        assert_eq!(
            query_string.2,
            r#"{"data":[{"action":"issue","actor_id":"user-1","created_at":1700000000000,"details_json":"{}","id":"event-1","order_id":"order-1","reason":"issued materials","status":"in_progress","version":2}]}"#
        );
        assert_eq!(empty_history.0, 200);
        assert_eq!(empty_history.2, r#"{"data":[]}"#);
        assert_eq!(control_order_id.0, 422);
        assert_eq!(control_order_id.2, INVALID_BODY);
    }

    #[tokio::test]
    async fn head_request_serves_headers_without_body() {
        let (port, server) = serve_probe().await;
        let (status, head, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            "HEAD /api/v1/holdings/acme/production/orders/order-1/events HTTP/1.1\r\n\
             Host: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, "");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    }

    #[test]
    fn configuration_rejects_invalid_targets() {
        let probe = Arc::new(Probe);
        let long_slug = "a".repeat(129);
        for target in [
            OrderEventsTarget {
                host: String::new(),
                holding_slug: "acme".into(),
            },
            OrderEventsTarget {
                host: "acme.example.test".into(),
                holding_slug: String::new(),
            },
            OrderEventsTarget {
                host: "acme.example.test".into(),
                holding_slug: "Acme".into(),
            },
            OrderEventsTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme!".into(),
            },
            OrderEventsTarget {
                host: "acme.example.test".into(),
                holding_slug: long_slug,
            },
        ] {
            let error = router_with_reader(probe.clone(), vec![target]).unwrap_err();
            assert_eq!(error.code, "MANUFACTURING_ORDER_EVENTS_CONFIG_INVALID");
            assert_eq!(
                error.message,
                "Use exact distinct registered Holding targets."
            );
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        for slug in ["a".repeat(128), "acme_1-x".to_owned()] {
            assert!(
                router_with_reader(
                    probe.clone(),
                    vec![OrderEventsTarget {
                        host: "acme.example.test".into(),
                        holding_slug: slug,
                    }],
                )
                .is_ok()
            );
        }
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe = Arc::new(Probe);
        assert!(router_with_reader(probe.clone(), vec![target()]).is_ok());
        for targets in [vec![target(), target()], vec![]] {
            let error = router_with_reader(probe.clone(), targets).unwrap_err();
            assert_eq!(error.code, "MANUFACTURING_ORDER_EVENTS_CONFIG_INVALID");
            assert_eq!(
                error.message,
                "Use exact distinct registered Holding targets."
            );
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }
}
