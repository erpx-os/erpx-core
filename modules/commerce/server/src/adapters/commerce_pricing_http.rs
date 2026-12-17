//! Owner-local HTTP ingress for the native Commerce pricing workspace
//! read (`GET /commerce/pricing` successor of the TS catch-all GET).
//! Transport facts only: exact registered Host/Holding target, exact
//! origin when present, no query string. Session, `commerce.read` /
//! `commerce.sales` permission, Company scope and purchase gates remain
//! composition responsibilities supplied through the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");

pub type CommercePricingHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CommercePricingHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub trait CommercePricingHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: CommercePricingHttpRequest<'a>,
    ) -> CommercePricingHttpFuture<'a, Value>;
}

pub struct CommercePricingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommercePricingHttpBackend>,
}

struct State2 {
    targets: BTreeMap<(String, String), CommercePricingHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_PRICING_REQUEST_INVALID",
        "Use one bounded Commerce pricing workspace read.",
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
        "COMMERCE_PRICING_CONFIGURATION_INVALID",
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

pub fn commerce_pricing_http_router(
    targets: Vec<CommercePricingHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commerce/pricing",
            get(workspace),
        )
        .with_state(Arc::new(State2 {
            targets: configured,
        })))
}

async fn workspace(
    State(state): State<Arc<State2>>,
    Path(slug): Path<String>,
    request: Request,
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
        let origin = unique_header(&headers, ORIGIN_HEADER)?;
        if origin.is_some_and(|v| v != target.origin) {
            return Err(forbidden());
        }
        let backend = target.backend.clone();
        backend
            .workspace(CommercePricingHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const PATH: &str = "/api/v1/holdings/acme/commerce/pricing";
    const ORIGIN: &str = "https://acme.example.test";
    const VIEW: &str = r#"{"lists":[],"items":[],"products":[],"customers":[],"currency":"THB","canApprove":true}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }

    impl CommercePricingHttpBackend for Probe {
        fn workspace<'a>(
            &'a self,
            request: CommercePricingHttpRequest<'a>,
        ) -> CommercePricingHttpFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{}", request.host, request.holding_slug));
            let fail = self.fail.clone();
            Box::pin(async move {
                match fail {
                    Some(error) => Err(error),
                    None => Ok(serde_json::from_str(VIEW).unwrap()),
                }
            })
        }
    }

    fn target(backend: Arc<dyn CommercePricingHttpBackend>) -> CommercePricingHttpTarget {
        CommercePricingHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    #[test]
    fn commerce_pricing_router_requires_distinct_exact_holdings() {
        let backend: Arc<dyn CommercePricingHttpBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: None,
        });
        assert!(commerce_pricing_http_router(vec![target(backend.clone())]).is_ok());
        assert!(
            commerce_pricing_http_router(vec![target(backend.clone()), target(backend)]).is_err()
        );
    }

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_pricing_http_router(vec![target(Arc::new(probe))]).unwrap();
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

    fn get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn commerce_pricing_get_success_exact_body_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;
        let (status, body, headers) = http(addr, get(PATH, "acme.example.test", None)).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data": serde_json::from_str::<Value>(VIEW).unwrap()})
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
        let (status, _, _) = http(addr, get(PATH, "acme.example.test", Some(ORIGIN))).await;
        assert_eq!(status, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme", "acme.example.test|acme"]
        );
    }

    #[tokio::test]
    async fn commerce_pricing_error_branches_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;
        let (status, body, _) = http(
            addr,
            get(PATH, "acme.example.test", Some("https://evil.example.test")),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            serde_json::json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}})
        );
        let (status, body, _) =
            http(addr, get(&format!("{PATH}?x=1"), "acme.example.test", None)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error":{"code":"COMMERCE_PRICING_REQUEST_INVALID","message":"Use one bounded Commerce pricing workspace read."}})
        );
        let (status, body, _) = http(addr, get(PATH, "other.example.test", None)).await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}})
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn commerce_pricing_backend_error_passthrough() {
        let fail = BusinessError::new(
            FailureKind::Conflict,
            "COMMERCE_SETUP_REQUIRED",
            "Configure the company posting accounts before processing orders.",
        );
        let addr = server(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: Some(fail),
        })
        .await;
        let (status, body, _) = http(addr, get(PATH, "acme.example.test", None)).await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            serde_json::json!({"error":{"code":"COMMERCE_SETUP_REQUIRED","message":"Configure the company posting accounts before processing orders."}})
        );
    }
}
