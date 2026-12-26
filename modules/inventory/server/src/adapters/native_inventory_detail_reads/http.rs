use crate::adapters::native_inventory_detail_reads::domain::{
    AVAILABILITY_PATH, MOVEMENT_PATH, invalid_request, unavailable, valid_id, valid_slug,
};
use crate::domain::availability::AvailabilityRow;
use crate::domain::movement::MovementRow;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type AvailabilityDetailHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AvailabilityRow, BusinessError>> + Send + 'a>>;
pub type MovementDetailHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<MovementRow, BusinessError>> + Send + 'a>>;

pub struct AvailabilityDetailHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub warehouse_id: &'a str,
    pub product_id: &'a str,
}

pub struct MovementDetailHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
}

pub trait InventoryDetailReadHttpBackend: Send + Sync {
    fn availability<'a>(
        &'a self,
        request: &'a AvailabilityDetailHttpRequest<'a>,
    ) -> AvailabilityDetailHttpFuture<'a>;
    fn movement<'a>(
        &'a self,
        request: &'a MovementDetailHttpRequest<'a>,
    ) -> MovementDetailHttpFuture<'a>;
}

#[derive(Clone)]
pub struct InventoryDetailReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryDetailReadHttpBackend>,
}

struct DetailState {
    targets: BTreeMap<(String, String), InventoryDetailReadTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_DETAIL_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

pub fn router(targets: Vec<InventoryDetailReadTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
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
        .route(AVAILABILITY_PATH, get(read_availability))
        .route(MOVEMENT_PATH, get(read_movement))
        .with_state(Arc::new(DetailState {
            targets: configured,
        })))
}

fn target_for<'a>(
    state: &'a DetailState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a InventoryDetailReadTarget, BusinessError> {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read_availability(
    State(state): State<Arc<DetailState>>,
    Path((slug, warehouse_id, product_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&warehouse_id) || !valid_id(&product_id) {
            return Err(invalid_request("INVENTORY_DETAIL_READ_REQUEST_INVALID"));
        }
        let target = target_for(&state, &headers, &slug)?;
        let row = target
            .backend
            .availability(&AvailabilityDetailHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                warehouse_id: &warehouse_id,
                product_id: &product_id,
            })
            .await?;
        let data = serde_json::to_value(&row).map_err(|_| unavailable())?;
        Ok(serde_json::json!({"data": data}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn read_movement(
    State(state): State<Arc<DetailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request("INVENTORY_DETAIL_READ_REQUEST_INVALID"));
        }
        let target = target_for(&state, &headers, &slug)?;
        let row = target
            .backend
            .movement(&MovementDetailHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                id: &id,
            })
            .await?;
        let data = serde_json::to_value(&row).map_err(|_| unavailable())?;
        Ok(serde_json::json!({"data": data}))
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
    use crate::adapters::native_inventory_detail_reads::domain::{
        availability_not_found, movement_not_found,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const AVAILABILITY_URL: &str =
        "/api/v1/holdings/acme/inventory/availability/warehouse-1/product-1";
    const MOVEMENT_URL: &str = "/api/v1/holdings/acme/inventory/movements/movement-1";

    #[derive(Clone)]
    enum Mode {
        Rows,
        NotFound,
    }

    struct FakeBackend {
        mode: Mode,
        seen: Arc<StdMutex<Vec<String>>>,
    }

    fn availability_row() -> AvailabilityRow {
        AvailabilityRow {
            warehouse_id: "warehouse-1".into(),
            product_id: "product-1".into(),
            sku: "SKU-1".into(),
            name: "Product".into(),
            unit: "pcs".into(),
            tracking_mode: "none".into(),
            warehouse_name: "Main".into(),
            quantity_milli: 10_000,
            reserved_milli: 1_000,
            quarantined_milli: 0,
            in_transit_milli: 0,
            value_minor: 500,
            version: 3,
            available_milli: 9_000,
        }
    }

    fn movement_row() -> MovementRow {
        MovementRow {
            id: "movement-1".into(),
            warehouse_id: "warehouse-1".into(),
            product_id: "product-1".into(),
            sku: "SKU-1".into(),
            warehouse_name: "Main".into(),
            quantity_milli: -500,
            value_minor: -250,
            movement_date: "2026-12-17".into(),
            source_type: "commerce".into(),
            source_id: "order-1".into(),
            order_number: "SO-1".into(),
            fulfillment_date: "2026-12-17".into(),
            created_at: 1_793_757_600_000,
        }
    }

    impl InventoryDetailReadHttpBackend for FakeBackend {
        fn availability<'a>(
            &'a self,
            request: &'a AvailabilityDetailHttpRequest<'a>,
        ) -> AvailabilityDetailHttpFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "availability:{}:{}:{}",
                request.host, request.warehouse_id, request.product_id
            ));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Rows => Ok(availability_row()),
                    Mode::NotFound => Err(availability_not_found()),
                }
            })
        }

        fn movement<'a>(
            &'a self,
            request: &'a MovementDetailHttpRequest<'a>,
        ) -> MovementDetailHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("movement:{}:{}", request.host, request.id));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Rows => Ok(movement_row()),
                    Mode::NotFound => Err(movement_not_found()),
                }
            })
        }
    }

    fn target(mode: Mode) -> (InventoryDetailReadTarget, Arc<StdMutex<Vec<String>>>) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            InventoryDetailReadTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                backend: Arc::new(FakeBackend {
                    mode,
                    seen: seen.clone(),
                }),
            },
            seen,
        )
    }

    async fn start(router: Router) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    struct Reply {
        status: u16,
        json: serde_json::Value,
        head: String,
    }

    async fn call(addr: SocketAddr, method: &str, path: &str, host: &str) -> Reply {
        let raw = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let (raw_head, raw_body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
        Reply {
            status: raw_head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
                .expect("status line"),
            json: serde_json::from_str(raw_body).unwrap_or(serde_json::Value::Null),
            head: raw_head.to_ascii_lowercase(),
        }
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        assert!(router(Vec::new()).is_err());
        let (first, _) = target(Mode::Rows);
        let (second, _) = target(Mode::Rows);
        assert!(router(vec![first, second]).is_err());
    }

    #[tokio::test]
    async fn availability_get_returns_data_to_registered_host_only() {
        let (target, seen) = target(Mode::Rows);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", AVAILABILITY_URL, HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(reply.json["data"]["warehouseId"], "warehouse-1");
        assert_eq!(reply.json["data"]["productId"], "product-1");
        assert_eq!(reply.json["data"]["availableMilli"], 9_000);
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!("availability:{HOST}:warehouse-1:product-1")]
        );

        let missing = call(addr, "GET", AVAILABILITY_URL, "northstar.example.test").await;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );

        let invalid = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inventory/availability/warehouse-1/bad%20id",
            HOST,
        )
        .await;
        assert_eq!(invalid.status, 422);
        assert_eq!(
            invalid.json["error"]["code"],
            "INVENTORY_DETAIL_READ_REQUEST_INVALID"
        );

        let post = call(addr, "POST", AVAILABILITY_URL, HOST).await;
        assert_eq!(post.status, 405);
    }

    #[tokio::test]
    async fn movement_get_returns_data_to_registered_host_only() {
        let (target, seen) = target(Mode::Rows);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", MOVEMENT_URL, HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(reply.json["data"]["id"], "movement-1");
        assert_eq!(reply.json["data"]["orderNumber"], "SO-1");
        assert_eq!(reply.json["data"]["quantityMilli"], -500);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!("movement:{HOST}:movement-1")]
        );

        let missing = call(addr, "GET", MOVEMENT_URL, "northstar.example.test").await;
        assert_eq!(missing.status, 404);
        assert_eq!(missing.json["error"]["code"], "NOT_FOUND");

        let post = call(addr, "POST", MOVEMENT_URL, HOST).await;
        assert_eq!(post.status, 405);
    }

    #[tokio::test]
    async fn backend_misses_keep_kind_specific_codes() {
        let (target, _) = target(Mode::NotFound);
        let addr = start(router(vec![target]).expect("router")).await;

        let availability = call(addr, "GET", AVAILABILITY_URL, HOST).await;
        assert_eq!(availability.status, 404);
        assert_eq!(
            availability.json,
            serde_json::json!({"error": {"code": "INVENTORY_AVAILABILITY_NOT_FOUND", "message": "Stock position not found in this workspace."}})
        );

        let movement = call(addr, "GET", MOVEMENT_URL, HOST).await;
        assert_eq!(movement.status, 404);
        assert_eq!(
            movement.json,
            serde_json::json!({"error": {"code": "INVENTORY_MOVEMENT_NOT_FOUND", "message": "Inventory movement not found in this workspace."}})
        );
    }
}
