//! Owner-local HTTP ingress for the native Sales service-product list.
//!
//! Transport facts only: registered Host/Holding target and the exact
//! `GET /commerce/sales-service-products` route the retained Next handler
//! serves. Normal Account session resolution, current Company scope,
//! purchase admission and the Finance posting source remain composition
//! responsibilities supplied through the backend trait.
use crate::domain::sales_service_products::request_invalid;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type SalesServiceProductsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SalesServiceProductsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct SalesServiceProductsHttpResponse {
    /// Owner read data: the validated service-product rows as a JSON array.
    pub data: serde_json::Value,
    /// Composition context (currency, context key, create admission).
    pub context: serde_json::Value,
}

impl SalesServiceProductsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({ "data": self.data, "context": self.context })
    }
}

/// Composition-owned Account session, scope, purchase and owner-unit adapter.
/// The router never mints a session, actor, Company scope or purchase.
pub trait SalesServiceProductsHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsHttpFuture<'a, SalesServiceProductsHttpResponse>;
}

pub struct SalesServiceProductsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SalesServiceProductsHttpBackend>,
}

struct SalesServiceProductsHttpState {
    targets: BTreeMap<(String, String), SalesServiceProductsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SALES_SERVICE_PRODUCTS_SOURCE_INVALID",
        "The current Sales service-product source is invalid.",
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
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

pub fn sales_service_products_router(
    targets: Vec<SalesServiceProductsHttpTarget>,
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
                "SALES_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "SALES_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-service-products",
            get(list_products),
        )
        .with_state(Arc::new(SalesServiceProductsHttpState {
            targets: configured,
        })))
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({ "error": { "code": error.code, "message": error.message } })),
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

async fn list_products(
    State(state): State<Arc<SalesServiceProductsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let headers = request.headers().clone();
        let host = unique_header(&headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let reply = target
            .backend
            .read(SalesServiceProductsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await?;
        if !reply.data.is_array() || !reply.context.is_object() {
            return Err(source_changed());
        }
        Ok(reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Probe {
        reply: SalesServiceProductsHttpResponse,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl SalesServiceProductsHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: SalesServiceProductsHttpRequest<'a>,
        ) -> SalesServiceProductsHttpFuture<'a, SalesServiceProductsHttpResponse> {
            let seen = self.seen.clone();
            let reply = self.reply.clone();
            let slug = request.holding_slug.to_owned();
            Box::pin(async move {
                seen.lock().unwrap().push(slug);
                Ok(reply)
            })
        }
    }

    fn target(backend: Arc<dyn SalesServiceProductsHttpBackend>) -> SalesServiceProductsHttpTarget {
        SalesServiceProductsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn probe(data: serde_json::Value) -> Arc<Probe> {
        Arc::new(Probe {
            reply: SalesServiceProductsHttpResponse {
                data,
                context: serde_json::json!({ "currency": "USD" }),
            },
            seen: Arc::new(Mutex::new(Vec::new())),
        })
    }

    async fn serve(router: Router) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr.port(), server)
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

    fn raw(host: &str, suffix: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/commerce/sales-service-products{suffix} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        let backend: Arc<dyn SalesServiceProductsHttpBackend> =
            probe(serde_json::json!([])) as Arc<dyn SalesServiceProductsHttpBackend>;
        assert!(sales_service_products_router(vec![target(backend.clone())]).is_ok());
        assert!(
            sales_service_products_router(vec![target(backend.clone()), target(backend.clone())])
                .is_err()
        );
        assert!(sales_service_products_router(vec![]).is_err());
        let mut bad = target(backend);
        bad.origin = "http://acme.example.test".into();
        assert!(sales_service_products_router(vec![bad]).is_err());
    }

    #[tokio::test]
    async fn list_returns_envelope_and_unknown_target_404() {
        let backend = probe(serde_json::json!([{ "id": "products-1", "sku": "SVC-1" }]));
        let seen = backend.seen.clone();
        let router = sales_service_products_router(vec![target(backend)]).unwrap();
        let (port, server) = serve(router).await;
        let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();

        let ok = http(addr, raw("acme.example.test", "")).await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.1["data"][0]["sku"], "SVC-1");
        assert_eq!(ok.1["context"]["currency"], "USD");
        assert_eq!(seen.lock().unwrap()[0], "acme");

        let unknown = http(addr, raw("other.example.test", "")).await;
        assert_eq!(unknown.0, 404);

        let query = http(addr, raw("acme.example.test", "?x=1")).await;
        assert_eq!(query.0, 422);
        assert_eq!(
            query.1["error"]["code"],
            "SALES_SERVICE_PRODUCTS_REQUEST_INVALID"
        );
        server.abort();
    }

    #[tokio::test]
    async fn non_array_backend_data_fails_closed() {
        let backend = probe(serde_json::json!({ "sku": "SVC-1" }));
        let router = sales_service_products_router(vec![target(backend)]).unwrap();
        let (port, server) = serve(router).await;
        let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let response = http(addr, raw("acme.example.test", "")).await;
        assert_eq!(response.0, 503);
        assert_eq!(
            response.1["error"]["code"],
            "SALES_SERVICE_PRODUCTS_SOURCE_INVALID"
        );
        server.abort();
    }
}
