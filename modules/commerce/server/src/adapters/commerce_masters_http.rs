//! Owner-local HTTP ingress for native Commerce product/party/warehouse
//! masters (`saveMaster('products'|'parties'|'warehouses', …)` successor).
//! Transport facts
//! only: exact registered Host/Holding target, exact origin, no query
//! string, one Idempotency-Key, bounded exact JSON body. Session,
//! `inventory.prepare` / sales-or-purchase permission, money snapshots
//! and the serializable owner unit remain composition responsibilities.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type CommerceMastersHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CommerceMastersHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: Option<&'a Value>,
    pub key: Option<&'a CommandKey>,
    pub id: Option<&'a str>,
}

pub trait CommerceMastersHttpBackend: Send + Sync {
    fn save_product<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value>;
    fn save_party<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value>;
    fn save_warehouse<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value>;
}

#[derive(Clone, Copy)]
enum MasterKind {
    Product,
    Party,
    Warehouse,
}

pub struct CommerceMastersHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommerceMastersHttpBackend>,
}

struct State2 {
    targets: BTreeMap<(String, String), CommerceMastersHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_MASTER_REQUEST_INVALID",
        "Use one bounded master request.",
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
        "COMMERCE_MASTER_CONFIGURATION_INVALID",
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

pub fn commerce_masters_http_router(
    targets: Vec<CommerceMastersHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commerce/products",
            post(create_product),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/products/{id}",
            post(update_product),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/parties",
            post(create_party),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/parties/{id}",
            post(update_party),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/warehouses",
            post(create_warehouse),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/warehouses/{id}",
            post(update_warehouse),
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
    kind: MasterKind,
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
        let req = CommerceMastersHttpRequest {
            host: &host_owned,
            holding_slug: &slug_owned,
            headers: &headers,
            body: Some(&body),
            key: Some(&key),
            id: id.as_deref(),
        };
        match kind {
            MasterKind::Product => backend.save_product(req).await,
            MasterKind::Party => backend.save_party(req).await,
            MasterKind::Warehouse => backend.save_warehouse(req).await,
        }
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

async fn create_product(
    State(state): State<Arc<State2>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    run(state, slug, None, request, MasterKind::Product).await
}
async fn update_product(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, Some(id), request, MasterKind::Product).await
}
async fn create_party(
    State(state): State<Arc<State2>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    run(state, slug, None, request, MasterKind::Party).await
}
async fn update_party(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, Some(id), request, MasterKind::Party).await
}
async fn create_warehouse(
    State(state): State<Arc<State2>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    run(state, slug, None, request, MasterKind::Warehouse).await
}
async fn update_warehouse(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, Some(id), request, MasterKind::Warehouse).await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;
    impl CommerceMastersHttpBackend for Noop {
        fn save_product<'a>(
            &'a self,
            _: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn save_party<'a>(
            &'a self,
            _: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn save_warehouse<'a>(
            &'a self,
            _: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
    }

    use std::sync::Mutex;

    const CREATE_PRODUCT: &str = "/api/v1/holdings/acme/commerce/products";
    const UPDATE_PRODUCT: &str = "/api/v1/holdings/acme/commerce/products/product-1";
    const CREATE_PARTY: &str = "/api/v1/holdings/acme/commerce/parties";
    const UPDATE_PARTY: &str = "/api/v1/holdings/acme/commerce/parties/party-1";
    const CREATE_WAREHOUSE: &str = "/api/v1/holdings/acme/commerce/warehouses";
    const UPDATE_WAREHOUSE: &str = "/api/v1/holdings/acme/commerce/warehouses/warehouse-1";
    const PRODUCT_BODY: &str = r#"{"sku":"AB-1","name":"Widget","price":"9.90"}"#;
    const PRODUCT_UPDATE_BODY: &str =
        r#"{"sku":"AB-1","name":"Widget","price":"9.90","expectedVersion":1}"#;
    const PARTY_BODY: &str = r#"{"kind":"customer","code":"C1","name":"Acme"}"#;
    const PARTY_UPDATE_BODY: &str =
        r#"{"kind":"customer","code":"C1","name":"Acme","expectedVersion":1}"#;
    const WAREHOUSE_BODY: &str = r#"{"code":"WH1","name":"Main","branchId":"branch-1"}"#;
    const WAREHOUSE_UPDATE_BODY: &str =
        r#"{"code":"WH1","name":"Main","branchId":"branch-1","expectedVersion":1}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }

    impl Probe {
        fn call(&self, op: &str, request: &CommerceMastersHttpRequest<'_>) {
            let key = request.key.map_or("", |k| k.as_str());
            self.seen.lock().unwrap().push(format!(
                "{op}|{}|{}|{}|{key}",
                request.host,
                request.holding_slug,
                request.id.unwrap_or("-"),
            ));
        }
        fn result(
            &self,
            kind: &str,
            request: &CommerceMastersHttpRequest<'_>,
        ) -> Result<Value, BusinessError> {
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            let key = request.key.map_or("", |k| k.as_str());
            let (id, version) = match request.id {
                Some(id) => (id.to_owned(), 2),
                None => (format!("{kind}-{key}"), 1),
            };
            Ok(serde_json::json!({"id": id, "version": version}))
        }
    }

    impl CommerceMastersHttpBackend for Probe {
        fn save_product<'a>(
            &'a self,
            request: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersHttpFuture<'a, Value> {
            self.call("product", &request);
            let result = self.result("products", &request);
            Box::pin(async move { result })
        }
        fn save_party<'a>(
            &'a self,
            request: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersHttpFuture<'a, Value> {
            self.call("party", &request);
            let result = self.result("parties", &request);
            Box::pin(async move { result })
        }
        fn save_warehouse<'a>(
            &'a self,
            request: CommerceMastersHttpRequest<'a>,
        ) -> CommerceMastersHttpFuture<'a, Value> {
            self.call("warehouse", &request);
            let result = self.result("warehouses", &request);
            Box::pin(async move { result })
        }
    }

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_masters_http_router(vec![CommerceMastersHttpTarget {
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

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value, String) {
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
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        let key = key.map_or_else(String::new, |v| format!("Idempotency-Key: {v}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{origin}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn CommerceMastersHttpBackend> = Arc::new(Noop);
        let target = || CommerceMastersHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_masters_http_router(vec![target()]).is_ok());
        assert!(commerce_masters_http_router(vec![target(), target()]).is_err());
        assert!(
            commerce_masters_http_router(vec![CommerceMastersHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn create_and_update_success_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;
        // TS route parity: absent Origin is served; present Origin must be exact.
        let (status, body, headers) = http(
            addr,
            post(
                CREATE_PRODUCT,
                "acme.example.test",
                None,
                Some("prod-key-0001"),
                PRODUCT_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"products-prod-key-0001","version":1}})
        );
        assert!(
            headers.contains("cache-control: private, no-store"),
            "{headers}"
        );
        assert!(
            headers.contains("referrer-policy: no-referrer"),
            "{headers}"
        );
        assert!(
            headers.contains("x-content-type-options: nosniff"),
            "{headers}"
        );
        let (status, body, _) = http(
            addr,
            post(
                UPDATE_PRODUCT,
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("prod-key-0002"),
                PRODUCT_UPDATE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"product-1","version":2}})
        );
        let (status, body, _) = http(
            addr,
            post(
                CREATE_PARTY,
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("party-key-0001"),
                PARTY_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"parties-party-key-0001","version":1}})
        );
        let (status, body, _) = http(
            addr,
            post(
                UPDATE_PARTY,
                "acme.example.test",
                None,
                Some("party-key-0002"),
                PARTY_UPDATE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"party-1","version":2}})
        );
        let (status, body, _) = http(
            addr,
            post(
                CREATE_WAREHOUSE,
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("warehouse-key-0001"),
                WAREHOUSE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"warehouses-warehouse-key-0001","version":1}})
        );
        let (status, body, _) = http(
            addr,
            post(
                UPDATE_WAREHOUSE,
                "acme.example.test",
                None,
                Some("warehouse-key-0002"),
                WAREHOUSE_UPDATE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"warehouse-1","version":2}})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "product|acme.example.test|acme|-|prod-key-0001",
                "product|acme.example.test|acme|product-1|prod-key-0002",
                "party|acme.example.test|acme|-|party-key-0001",
                "party|acme.example.test|acme|party-1|party-key-0002",
                "warehouse|acme.example.test|acme|-|warehouse-key-0001",
                "warehouse|acme.example.test|acme|warehouse-1|warehouse-key-0002",
            ]
        );
    }

    #[tokio::test]
    async fn transport_rejections_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;
        let malformed = serde_json::json!({
            "error":{"code":"COMMERCE_MASTER_REQUEST_INVALID","message":"Use one bounded master request."}
        });
        let oversized = format!("{{\"sku\":\"{}\"}}", "a".repeat(9000));
        for (request, expected_status, expected_body) in [
            (
                post(
                    CREATE_PRODUCT,
                    "evil.example.test",
                    Some("https://acme.example.test"),
                    Some("prod-key-0001"),
                    PRODUCT_BODY,
                ),
                404,
                serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}}),
            ),
            (
                post(
                    "/api/v1/holdings/other/commerce/products",
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("prod-key-0001"),
                    PRODUCT_BODY,
                ),
                404,
                serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}}),
            ),
            (
                post(
                    CREATE_PRODUCT,
                    "acme.example.test",
                    Some("https://evil.example.test"),
                    Some("prod-key-0001"),
                    PRODUCT_BODY,
                ),
                403,
                serde_json::json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}),
            ),
            (
                post(
                    &format!("{CREATE_PRODUCT}?print=1"),
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("prod-key-0001"),
                    PRODUCT_BODY,
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    CREATE_PARTY,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    None,
                    PARTY_BODY,
                ),
                422,
                serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}),
            ),
            (
                post(
                    CREATE_PARTY,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("bad key"),
                    PARTY_BODY,
                ),
                422,
                serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}),
            ),
            (
                post(
                    CREATE_WAREHOUSE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    None,
                    WAREHOUSE_BODY,
                ),
                422,
                serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}),
            ),
            (
                post(
                    UPDATE_WAREHOUSE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("warehouse-key-0002"),
                    "[1,2]",
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    CREATE_PRODUCT,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("prod-key-0001"),
                    "not-json",
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    UPDATE_PARTY,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("party-key-0002"),
                    "[1,2]",
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    CREATE_PRODUCT,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("prod-key-0001"),
                    &oversized,
                ),
                422,
                malformed,
            ),
        ] {
            let (status, body, _) = http(addr, request).await;
            assert_eq!(status, expected_status, "{body}");
            assert_eq!(body, expected_body);
        }
        let (status, _, _) = http(addr, format!("GET {CREATE_PRODUCT} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")).await;
        assert_eq!(status, 405);
        assert_eq!(seen.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn backend_error_branches_exact_bodies() {
        // Codes/messages sourced from adapters/commerce_masters.rs,
        // domain/commerce_masters.rs and the TS ITEM_TYPE_LOCKED wrapper.
        for (error, route, body, key, expected_status) in [
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "VERSION_CONFLICT",
                    "The master record changed. Refresh and try again.",
                ),
                UPDATE_PRODUCT,
                PRODUCT_UPDATE_BODY,
                "prod-key-0002",
                409,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "ITEM_TYPE_LOCKED",
                    "This item has document or stock history. Create a new catalogue item to use a different type.",
                ),
                UPDATE_PRODUCT,
                PRODUCT_UPDATE_BODY,
                "prod-key-0002",
                409,
            ),
            (
                BusinessError::invalid("COMMERCE_PRODUCT_INVALID", "Use a valid master record."),
                CREATE_PRODUCT,
                PRODUCT_BODY,
                "prod-key-0001",
                422,
            ),
            (
                BusinessError::invalid("COMMERCE_PARTY_INVALID", "Use a valid master record."),
                CREATE_PARTY,
                PARTY_BODY,
                "party-key-0001",
                422,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "MASTER_SOURCE_CHANGED",
                    "The original master record changed before completion.",
                ),
                CREATE_PARTY,
                PARTY_BODY,
                "party-key-0001",
                409,
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "COMMERCE_MASTER_UNAVAILABLE",
                    "The Commerce master catalogue is unavailable.",
                ),
                UPDATE_PARTY,
                PARTY_UPDATE_BODY,
                "party-key-0002",
                503,
            ),
            (
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."),
                UPDATE_PRODUCT,
                PRODUCT_UPDATE_BODY,
                "prod-key-0002",
                404,
            ),
            (
                BusinessError::invalid("COMMERCE_WAREHOUSE_INVALID", "Use a valid master record."),
                CREATE_WAREHOUSE,
                WAREHOUSE_BODY,
                "warehouse-key-0001",
                422,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "VERSION_CONFLICT",
                    "The master record changed. Refresh and try again.",
                ),
                UPDATE_WAREHOUSE,
                WAREHOUSE_UPDATE_BODY,
                "warehouse-key-0002",
                409,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "WAREHOUSE_BRANCH_INVALID",
                    "Choose an active branch in this company.",
                ),
                CREATE_WAREHOUSE,
                WAREHOUSE_BODY,
                "warehouse-key-0001",
                409,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "WAREHOUSE_STOCK_NOT_EMPTY",
                    "Empty the warehouse stock before archiving it.",
                ),
                UPDATE_WAREHOUSE,
                WAREHOUSE_UPDATE_BODY,
                "warehouse-key-0002",
                409,
            ),
        ] {
            let expected = serde_json::json!({"error":{"code":error.code,"message":error.message}});
            let addr = server(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
                fail: Some(error),
            })
            .await;
            let (status, body, _) = http(
                addr,
                post(
                    route,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some(key),
                    body,
                ),
            )
            .await;
            assert_eq!(status, expected_status, "{body}");
            assert_eq!(body, expected);
        }
    }
}
