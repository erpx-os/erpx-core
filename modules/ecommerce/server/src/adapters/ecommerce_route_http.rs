//! Native exact-path `GET /ecommerce` dispatch ingress.
//!
//! The retained TypeScript route dispatches one GET on the query: a bare
//! request reads the workspace (channels, listings, carts, checkouts plus
//! product/party/warehouse candidates and purchase controls) and `id=<…>`
//! reads one checkout detail merged from the native `{checkout}` reply and
//! the owner order/link parts. This router owns that exact-path dispatch:
//! the checkout core reuses `CheckoutDetailBackend`, workspace and parts
//! call the `EcommerceRouteHttpBackend` port. Session, scope, purchase
//! admission and cross-owner candidate reads stay composition duties; the
//! router never mints an actor or falls back to TypeScript.
use crate::adapters::native_checkout_detail::CheckoutDetailBackend;
use crate::domain::command::request_invalid;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const QUERY_LIMIT: usize = 4 * 1024;

pub type EcommerceRouteHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-owned workspace and checkout-parts reads. `workspace`
/// returns the exact `{data, context}` reply value; `checkout_parts`
/// returns the owner parts object (`order`, `fulfillmentLinks`,
/// `returnLinks`, optional `purchase`) merged under the native checkout.
pub trait EcommerceRouteHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> EcommerceRouteHttpFuture<'a, serde_json::Value>;

    fn checkout_parts<'a>(
        &'a self,
        headers: &'a HeaderMap,
        checkout_id: &'a str,
    ) -> EcommerceRouteHttpFuture<'a, serde_json::Value>;
}

/// One bounded dispatch of the retained `GET /ecommerce` query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EcommerceRouteQuery {
    Workspace,
    Detail(String),
}

pub struct EcommerceRouteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub route_backend: Arc<dyn EcommerceRouteHttpBackend>,
    pub checkout_backend: Arc<dyn CheckoutDetailBackend>,
}

struct EcommerceRouteHttpState {
    targets: BTreeMap<(String, String), EcommerceRouteHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_ROUTE_REQUEST_INVALID",
        "Use one bounded Ecommerce request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_ROUTE_CONFIGURATION_INVALID",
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
        .map(|value| value.to_str().map_err(|_| malformed()))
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
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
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

fn target<'a>(
    state: &'a EcommerceRouteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a EcommerceRouteHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

/// Exact retained-route dispatch. No parameter (or an empty `id`, which the
/// retained route treats as absent) reads the workspace; one bounded
/// non-empty `id` reads that checkout detail. Anything else is malformed,
/// never ignored.
fn within_query_bound(raw: &str) -> bool {
    raw.chars().count() <= QUERY_LIMIT
}

pub fn ecommerce_route_query(request: &Request) -> Result<EcommerceRouteQuery, BusinessError> {
    let raw = request.uri().query().unwrap_or("");
    if !within_query_bound(raw) {
        return Err(malformed());
    }
    let mut checkout_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            "id" if checkout_id.is_none() => {
                if valid_id(&value) {
                    checkout_id = Some(value);
                } else if !value.is_empty() {
                    return Err(malformed());
                }
            }
            _ => return Err(malformed()),
        }
    }
    Ok(match checkout_id {
        Some(id) => EcommerceRouteQuery::Detail(id),
        None => EcommerceRouteQuery::Workspace,
    })
}

/// Register one exact `host` + `holding_slug` target per registered Holding.
pub fn ecommerce_route_http_router(
    targets: Vec<EcommerceRouteHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/ecommerce",
            get(read_ecommerce_route),
        )
        .with_state(Arc::new(EcommerceRouteHttpState {
            targets: configured,
        })))
}

async fn read_ecommerce_route(
    State(state): State<Arc<EcommerceRouteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let query = ecommerce_route_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        match query {
            EcommerceRouteQuery::Detail(checkout_id) => {
                let native = found
                    .checkout_backend
                    .checkout_detail(&headers, &checkout_id)
                    .await?;
                let checkout = native
                    .get("checkout")
                    .cloned()
                    .ok_or_else(request_invalid)?;
                let parts = found
                    .route_backend
                    .checkout_parts(&headers, &checkout_id)
                    .await?;
                let serde_json::Value::Object(mut parts) = parts else {
                    return Err(request_invalid());
                };
                let mut data = serde_json::Map::new();
                data.insert("checkout".into(), checkout);
                data.append(&mut parts);
                Ok(serde_json::json!({ "data": data }))
            }
            EcommerceRouteQuery::Workspace => found.route_backend.workspace(&headers).await,
        }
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
    use crate::adapters::native_checkout_detail::CheckoutDetailFuture;
    use erpx_platform_runtime_server::public::http_support::{Body, Request as HttpRequest, serve};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl CheckoutDetailBackend for Probe {
        fn checkout_detail<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            checkout_id: &'a str,
        ) -> CheckoutDetailFuture<'a, serde_json::Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("checkout:{checkout_id}"));
            Box::pin(
                async move { Ok(json!({"checkout":{"id":"checkout-1","status":"submitted"}})) },
            )
        }
    }

    impl EcommerceRouteHttpBackend for Probe {
        fn workspace<'a>(
            &'a self,
            _headers: &'a HeaderMap,
        ) -> EcommerceRouteHttpFuture<'a, serde_json::Value> {
            self.seen.lock().unwrap().push("workspace".into());
            Box::pin(async { Ok(json!({"data":{"channels":[],"carts":[]},"context":{}})) })
        }

        fn checkout_parts<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            checkout_id: &'a str,
        ) -> EcommerceRouteHttpFuture<'a, serde_json::Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("parts:{checkout_id}"));
            Box::pin(async move {
                Ok(json!({"order":{"id":"order-1"},"fulfillmentLinks":[],"returnLinks":[]}))
            })
        }
    }

    fn target(probe: Arc<Probe>) -> EcommerceRouteHttpTarget {
        EcommerceRouteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            route_backend: probe.clone(),
            checkout_backend: probe,
        }
    }

    fn request(uri: &str) -> HttpRequest {
        HttpRequest::builder()
            .uri(uri)
            .header("host", "acme.example.test")
            .body(Body::empty())
            .expect("request")
    }

    #[test]
    fn query_bound_counts_unicode_scalars() {
        assert!(within_query_bound(&"é".repeat(QUERY_LIMIT)));
        assert!(within_query_bound(&"😀".repeat(QUERY_LIMIT)));
        assert!(!within_query_bound(&"é".repeat(QUERY_LIMIT + 1)));
        assert!(!within_query_bound(&"😀".repeat(QUERY_LIMIT + 1)));
        assert!(within_query_bound("id=checkout-1"));
    }

    #[test]
    fn identifier_bound_counts_unicode_scalars() {
        assert!(valid_id(&"é".repeat(200)));
        assert!(!valid_id(&"é".repeat(201)));
        assert!(valid_id(&"😀".repeat(200)));
        assert!(!valid_id(&"😀".repeat(201)));
        assert!(!valid_id(""));
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(ecommerce_route_http_router(vec![target(probe.clone())]).is_ok());
        assert!(ecommerce_route_http_router(vec![]).is_err());
        assert!(ecommerce_route_http_router(vec![target(probe.clone()), target(probe)]).is_err());
    }

    #[test]
    fn query_dispatch_matches_the_retained_route() {
        assert_eq!(
            ecommerce_route_query(&request("/api/v1/holdings/acme/ecommerce")).unwrap(),
            EcommerceRouteQuery::Workspace
        );
        assert_eq!(
            ecommerce_route_query(&request("/api/v1/holdings/acme/ecommerce?id=")).unwrap(),
            EcommerceRouteQuery::Workspace
        );
        assert_eq!(
            ecommerce_route_query(&request("/api/v1/holdings/acme/ecommerce?id=checkout%2D1"))
                .unwrap(),
            EcommerceRouteQuery::Detail("checkout-1".into())
        );
        for uri in [
            "/api/v1/holdings/acme/ecommerce?view=x",
            "/api/v1/holdings/acme/ecommerce?id=a&id=b",
            "/api/v1/holdings/acme/ecommerce?id=%zz",
        ] {
            assert_eq!(
                ecommerce_route_query(&request(uri)).unwrap_err().code,
                "ECOMMERCE_ROUTE_REQUEST_INVALID",
                "{uri}"
            );
        }
    }

    async fn roundtrip(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let raw =
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[tokio::test]
    async fn exact_path_dispatches_workspace_and_merged_checkout() {
        let probe = Arc::new(Probe::default());
        let router = ecommerce_route_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/ecommerce").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"channels\""), "{body}");

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/ecommerce?id=checkout-1").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"checkout\""), "{body}");
        assert!(body.contains("\"order\""), "{body}");
        assert!(body.contains("\"fulfillmentLinks\""), "{body}");

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/ecommerce?kind=cart").await;
        assert_eq!(status, 422, "{body}");
        assert!(body.contains("ECOMMERCE_ROUTE_REQUEST_INVALID"), "{body}");

        server.abort();
        assert_eq!(
            probe.seen.lock().unwrap().clone(),
            vec![
                "workspace".to_owned(),
                "checkout:checkout-1".to_owned(),
                "parts:checkout-1".to_owned(),
            ]
        );
    }
}
