//! Owner-local HTTP ingress for the native Commerce Sales service-product
//! catalogue (`sales-service-products` successor). Transport facts only:
//! exact registered Host/Holding target, exact origin, no query string, one
//! Idempotency-Key on POST, bounded exact JSON body. Session, `commerce.read`
//! / `commerce.sales` / `inventory.prepare` permission, purchased-capability
//! and Sales-posting-defaults gates plus the serializable owner unit remain
//! composition responsibilities supplied through the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type SalesServiceProductsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SalesServiceProductsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: Option<&'a Value>,
    pub key: Option<&'a CommandKey>,
}

pub trait SalesServiceProductsHttpBackend: Send + Sync {
    fn list<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsHttpFuture<'a, Value>;
    fn create<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsHttpFuture<'a, Value>;
}

pub struct SalesServiceProductsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SalesServiceProductsHttpBackend>,
}

struct State2 {
    targets: BTreeMap<(String, String), SalesServiceProductsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_SALES_SERVICE_PRODUCTS_REQUEST_INVALID",
        "Use one bounded Sales service product request.",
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
        "COMMERCE_SALES_SERVICE_PRODUCTS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first.map(|v| v.to_str().map_err(|_| malformed())).transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host.bytes().any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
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
        && slug.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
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

fn bounded(status: StatusCode, body: Value) -> Response {
    let mut response = (status, Json(serde_json::json!({"data": body}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    response
}

pub fn commerce_sales_service_products_http_router(
    targets: Vec<SalesServiceProductsHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commerce/sales-service-products",
            get(list).post(create),
        )
        .with_state(Arc::new(State2 { targets: configured })))
}

async fn list(State(state): State<Arc<State2>>, Path(slug): Path<String>, request: Request) -> Response {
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
        let origin = unique_header(&headers, ORIGIN_HEADER)?;
        if origin.is_some_and(|v| v != target.origin) {
            return Err(forbidden());
        }
        let backend = target.backend.clone();
        backend
            .list(SalesServiceProductsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: None,
                key: None,
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(StatusCode::OK, v),
        Err(e) => error_response(e),
    }
}

async fn create(State(state): State<Arc<State2>>, Path(slug): Path<String>, request: Request) -> Response {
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
        if origin.is_some_and(|v| v != target.origin) {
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
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        if !body.is_object() {
            return Err(malformed());
        }
        backend
            .create(SalesServiceProductsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: Some(&body),
                key: Some(&key),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(StatusCode::CREATED, v),
        Err(e) => error_response(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;
    impl SalesServiceProductsHttpBackend for Noop {
        fn list<'a>(&'a self, _: SalesServiceProductsHttpRequest<'a>) -> SalesServiceProductsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn create<'a>(&'a self, _: SalesServiceProductsHttpRequest<'a>) -> SalesServiceProductsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || SalesServiceProductsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_sales_service_products_http_router(vec![target()]).is_ok());
        assert!(commerce_sales_service_products_http_router(vec![target(), target()]).is_err());
        assert!(
            commerce_sales_service_products_http_router(vec![SalesServiceProductsHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    use std::sync::Mutex;

    const PATH: &str = "/api/v1/holdings/acme/commerce/sales-service-products";
    const ORIGIN: &str = "https://acme.example.test";
    const BODY: &str = r#"{"itemType":"service","sku":"SVC-1","name":"Support","price":"10.00"}"#;
    const VIEW: &str = r#"{"companyId":"co-1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":1000,"taxBps":0,"status":"active","version":1}],"unavailableReason":null}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }

    impl Probe {
        fn run(&self, op: &str, request: &SalesServiceProductsHttpRequest<'_>) -> Result<Value, BusinessError> {
            let key = request.key.map_or("-", |k| k.as_str());
            self.seen
                .lock()
                .unwrap()
                .push(format!("{op}|{}|{}|{key}", request.host, request.holding_slug));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(match op {
                "list" => serde_json::from_str(VIEW).unwrap(),
                _ => serde_json::json!({"id": format!("products-{key}"), "version": 1}),
            })
        }
    }

    impl SalesServiceProductsHttpBackend for Probe {
        fn list<'a>(&'a self, request: SalesServiceProductsHttpRequest<'a>) -> SalesServiceProductsHttpFuture<'a, Value> {
            let result = self.run("list", &request);
            Box::pin(async move { result })
        }
        fn create<'a>(&'a self, request: SalesServiceProductsHttpRequest<'a>) -> SalesServiceProductsHttpFuture<'a, Value> {
            let result = self.run("create", &request);
            Box::pin(async move { result })
        }
    }

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_sales_service_products_http_router(vec![SalesServiceProductsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(probe),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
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
        (status, serde_json::from_str(body).unwrap_or(Value::Null), text)
    }

    fn get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    fn post(path: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        let key = key.map_or_else(String::new, |v| format!("Idempotency-Key: {v}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\n{origin}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn get_success_exact_body_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe { seen: seen.clone(), fail: None }).await;
        let (status, body, headers) = http(addr, get(PATH, "acme.example.test", None)).await;
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::json!({"data": serde_json::from_str::<Value>(VIEW).unwrap()}));
        assert!(headers.contains("cache-control: private, no-store"), "{headers}");
        assert!(headers.contains("referrer-policy: no-referrer"), "{headers}");
        assert!(headers.contains("x-content-type-options: nosniff"), "{headers}");
        let (status, body, _) = http(addr, get(PATH, "acme.example.test", Some(ORIGIN))).await;
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::json!({"data": serde_json::from_str::<Value>(VIEW).unwrap()}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["list|acme.example.test|acme|-", "list|acme.example.test|acme|-"]
        );
    }

    #[tokio::test]
    async fn post_success_exact_body_absent_origin_served() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe { seen: seen.clone(), fail: None }).await;
        // TS route parity: absent Origin is served on POST too.
        let (status, body, headers) = http(addr, post(PATH, None, Some("key-0001"), BODY)).await;
        assert_eq!(status, 201);
        assert_eq!(body, serde_json::json!({"data":{"id":"products-key-0001","version":1}}));
        assert!(headers.contains("cache-control: private, no-store"), "{headers}");
        let (status, body, _) = http(addr, post(PATH, Some(ORIGIN), Some("key-0002"), BODY)).await;
        assert_eq!(status, 201);
        assert_eq!(body, serde_json::json!({"data":{"id":"products-key-0002","version":1}}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["create|acme.example.test|acme|key-0001", "create|acme.example.test|acme|key-0002"]
        );
    }

    #[tokio::test]
    async fn error_branches_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe { seen: seen.clone(), fail: None }).await;
        let forbidden = serde_json::json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}});
        let key_required = serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}});
        let malformed_body = serde_json::json!({"error":{"code":"COMMERCE_SALES_SERVICE_PRODUCTS_REQUEST_INVALID","message":"Use one bounded Sales service product request."}});
        let cases: Vec<(String, u16, Value)> = vec![
            (post(PATH, Some("https://evil.example.test"), Some("key-0001"), BODY), 403, forbidden.clone()),
            (get(PATH, "acme.example.test", Some("https://evil.example.test")), 403, forbidden),
            (post(PATH, Some(ORIGIN), None, BODY), 422, key_required.clone()),
            (post(PATH, Some(ORIGIN), Some("bad key"), BODY), 422, key_required),
        ];
        for (raw, want_status, want_body) in &cases {
            let (status, body, _) = http(addr, raw.clone()).await;
            assert_eq!(status, *want_status, "{raw}");
            assert_eq!(body, *want_body, "{raw}");
        }
        let (status, body, _) = http(addr, get(&format!("{PATH}?x=1"), "acme.example.test", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body, malformed_body);
        let (status, body, _) = http(addr, post(PATH, Some(ORIGIN), Some("key-0001"), "{")).await;
        assert_eq!(status, 422);
        assert_eq!(body, malformed_body);
        let (status, body, _) = http(addr, post(PATH, Some(ORIGIN), Some("key-0001"), "[1]")).await;
        assert_eq!(status, 422);
        assert_eq!(body, malformed_body);
        let (status, body, _) = http(addr, get(PATH, "other.example.test", None)).await;
        assert_eq!(status, 404);
        assert_eq!(body, serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}}));
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_error_passthrough_exact_body() {
        let fail = BusinessError::new(
            FailureKind::Conflict,
            "SALES_SERVICE_PRODUCT_SOURCE_CHANGED",
            "The original Sales posting, product or price source changed before completion.",
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe { seen, fail: Some(fail) }).await;
        let (status, body, _) = http(addr, get(PATH, "acme.example.test", None)).await;
        assert_eq!(status, 409);
        assert_eq!(body, serde_json::json!({"error":{"code":"SALES_SERVICE_PRODUCT_SOURCE_CHANGED","message":"The original Sales posting, product or price source changed before completion."}}));
    }
}
