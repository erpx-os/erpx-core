use crate::domain::production_order_read::validate_order_id;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type ProductionOrderReadHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProductionOrderReadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct ProductionOrderReadHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ProductionOrderReadHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait ProductionOrderReadHttpBackend: Send + Sync {
    fn list<'a>(
        &'a self,
        request: ProductionOrderReadHttpRequest<'a>,
    ) -> ProductionOrderReadHttpFuture<'a, ProductionOrderReadHttpResponse>;

    fn read<'a>(
        &'a self,
        request: ProductionOrderReadHttpRequest<'a>,
        order_id: &'a str,
    ) -> ProductionOrderReadHttpFuture<'a, ProductionOrderReadHttpResponse>;
}

pub struct ProductionOrderReadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn ProductionOrderReadHttpBackend>,
}

struct ProductionOrderReadHttpState {
    targets: BTreeMap<(String, String), ProductionOrderReadHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ORDER_READ_REQUEST_INVALID",
        "Use one bounded Manufacturing production order read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ORDER_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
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

pub fn production_order_read_router(
    targets: Vec<ProductionOrderReadHttpTarget>,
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
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/production/orders",
            get(list_orders),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/production/orders/{order_id}",
            get(read_order),
        )
        .with_state(Arc::new(ProductionOrderReadHttpState {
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
    state: &'a ProductionOrderReadHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProductionOrderReadHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn read_request<'a>(
    target: &'a ProductionOrderReadHttpTarget,
    headers: &'a HeaderMap,
) -> ProductionOrderReadHttpRequest<'a> {
    ProductionOrderReadHttpRequest {
        host: &target.host,
        holding_slug: &target.holding_slug,
        headers,
    }
}

async fn list_orders(
    State(state): State<Arc<ProductionOrderReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let found = target(&state, request.headers(), &slug)?;
        let reply = found
            .backend
            .list(read_request(found, request.headers()))
            .await?;
        Ok::<_, BusinessError>(reply)
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_order(
    State(state): State<Arc<ProductionOrderReadHttpState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let found = target(&state, request.headers(), &slug)?;
        validate_order_id(&order_id).map_err(|_| request_invalid())?;
        let reply = found
            .backend
            .read(read_request(found, request.headers()), &order_id)
            .await?;
        Ok::<_, BusinessError>(reply)
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;

    struct Fixed {
        fail: Option<BusinessError>,
    }

    fn row() -> serde_json::Value {
        serde_json::json!({
            "id": "order-1",
            "specification_id": "spec-1",
            "specification_version": 3,
            "specification_name": "Bounded assembly",
            "planned_quantity_milli": 10000,
            "status": "planned",
            "version": 1,
            "warehouse_id": "warehouse-1",
            "updated_at": 1700000000000i64,
        })
    }

    impl ProductionOrderReadHttpBackend for Fixed {
        fn list<'a>(
            &'a self,
            _request: ProductionOrderReadHttpRequest<'a>,
        ) -> ProductionOrderReadHttpFuture<'a, ProductionOrderReadHttpResponse> {
            Box::pin(async move {
                if let Some(error) = &self.fail {
                    return Err(BusinessError::new(error.kind, error.code, error.message));
                }
                Ok(ProductionOrderReadHttpResponse {
                    data: serde_json::json!([row()]),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }

        fn read<'a>(
            &'a self,
            _request: ProductionOrderReadHttpRequest<'a>,
            _order_id: &'a str,
        ) -> ProductionOrderReadHttpFuture<'a, ProductionOrderReadHttpResponse> {
            Box::pin(async move {
                if let Some(error) = &self.fail {
                    return Err(BusinessError::new(error.kind, error.code, error.message));
                }
                Ok(ProductionOrderReadHttpResponse {
                    data: row(),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }
    }

    fn fixed(fail: Option<BusinessError>) -> Arc<dyn ProductionOrderReadHttpBackend> {
        Arc::new(Fixed { fail })
    }

    async fn serve_with(
        backend: Arc<dyn ProductionOrderReadHttpBackend>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let router = production_order_read_router(vec![ProductionOrderReadHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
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

    fn request(path: &str, host: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
        )
    }

    const LIST_PATH: &str = "/api/v1/holdings/acme/production/orders";
    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const INVALID_BODY: &str = r#"{"error":{"code":"MANUFACTURING_ORDER_READ_REQUEST_INVALID","message":"Use one bounded Manufacturing production order read."}}"#;

    #[tokio::test]
    async fn list_payload_and_bounded_headers_match() {
        let (port, server) = serve_with(fixed(None)).await;
        let (status, head, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(LIST_PATH, "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["context"], serde_json::json!({"userId": "user-1"}));
        assert_eq!(parsed["data"], serde_json::json!([row()]));
    }

    #[tokio::test]
    async fn detail_payload_matches_the_port_order_shape() {
        let (port, server) = serve_with(fixed(None)).await;
        let (status, _, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(
                "/api/v1/holdings/acme/production/orders/order-1",
                "acme.example.test",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["data"], row());
    }

    #[tokio::test]
    async fn wrong_host_and_query_fail_closed() {
        let (port, server) = serve_with(fixed(None)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let (status, _, body) = http_raw(addr, request(LIST_PATH, "attacker.example.test")).await;
        assert_eq!(status, 404);
        assert_eq!(body, NOT_FOUND_BODY);
        let (status, _, body) = http_raw(
            addr,
            request(
                "/api/v1/holdings/acme/production/orders?ignored=1",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, INVALID_BODY);
        server.abort();
    }

    #[tokio::test]
    async fn invalid_order_id_and_backend_failure_fail_closed() {
        let (port, server) = serve_with(fixed(None)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let long_id = "x".repeat(201);
        let (status, _, body) = http_raw(
            addr,
            request(
                &format!("/api/v1/holdings/acme/production/orders/{long_id}"),
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, INVALID_BODY);
        server.abort();

        let down = BusinessError::new(
            FailureKind::Unavailable,
            "MANUFACTURING_ORDER_READ_SOURCE_INVALID",
            "The current manufacturing order source is invalid.",
        );
        let (port, server) = serve_with(fixed(Some(down))).await;
        let (status, _, _) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(LIST_PATH, "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 503);
    }

    #[tokio::test]
    async fn non_get_method_is_not_served() {
        let (port, server) = serve_with(fixed(None)).await;
        let (status, head, body) = http_raw(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            format!(
                "POST {LIST_PATH} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 405);
        assert!(head.contains("allow: GET,HEAD"), "{head}");
        assert_eq!(body, "");
    }
}
