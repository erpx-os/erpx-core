//! Native axum ingress for `GET /hospitality/setup`.
//!
//! Transport facts only: exact registered Host/Holding target (404), first
//! `branch`/`property` query values (TS `searchParams.get`), and the
//! `{data}` + `private, no-store` envelope. The TS route performs no Origin
//! check on GET. Session resolution (`requireWorkContext`) and the
//! `HospitalitySetup` application are supplied by the composition backend;
//! the router never mints an actor.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, get, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type HospitalitySetupHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct HospitalitySetupHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub branch: Option<String>,
    pub property: Option<String>,
}

/// Composition-owned session and application adapter.
pub trait HospitalitySetupHttpBackend: Send + Sync {
    fn hospitality_setup<'a>(
        &'a self,
        request: HospitalitySetupHttpRequest<'a>,
    ) -> HospitalitySetupHttpFuture<'a, Value>;
}

pub struct HospitalitySetupHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn HospitalitySetupHttpBackend>,
}

pub struct HospitalitySetupHttpState {
    targets: BTreeMap<(String, String), HospitalitySetupHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "PMS_SETUP_REQUEST_INVALID",
        "Use a valid Company and branch.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            match u8::from_str_radix(hex, 16) {
                Ok(byte) => {
                    out.push(byte);
                    index += 3;
                }
                Err(_) => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// First value wins, mirroring `searchParams.get(name)`; `?branch=` yields
/// `Some("")` exactly as the TS `?? undefined` mapping does.
fn query_value(raw: Option<&str>, wanted: &str) -> Option<String> {
    raw.and_then(|raw| {
        raw.split('&').find_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name) == wanted).then(|| percent_decode(value))
        })
    })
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
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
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

impl HospitalitySetupHttpState {
    pub fn new(targets: Vec<HospitalitySetupHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(invalid_request());
            }
        }
        if configured.is_empty() {
            return Err(invalid_request());
        }
        Ok(Self {
            targets: configured,
        })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn hospitality_setup(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .hospitality_setup_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(body) => bounded(serde_json::json!({"data": body})),
            Err(error) => error_response(error),
        }
    }

    async fn hospitality_setup_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let host = unique_header(headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        target
            .backend
            .hospitality_setup(HospitalitySetupHttpRequest {
                host,
                holding_slug: &target.holding_slug,
                headers,
                branch: query_value(query_raw, "branch"),
                property: query_value(query_raw, "property"),
            })
            .await
    }
}

async fn hospitality_setup_handler(
    State(state): State<Arc<HospitalitySetupHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    state
        .hospitality_setup(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn hospitality_setup_router(
    targets: Vec<HospitalitySetupHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = HospitalitySetupHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/hospitality/setup",
            get(hospitality_setup_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Backend {
        seen: Arc<Mutex<Vec<(Option<String>, Option<String>)>>>,
    }

    impl HospitalitySetupHttpBackend for Backend {
        fn hospitality_setup<'a>(
            &'a self,
            request: HospitalitySetupHttpRequest<'a>,
        ) -> HospitalitySetupHttpFuture<'a, Value> {
            let seen = self.seen.clone();
            let branch = request.branch.clone();
            let property = request.property.clone();
            Box::pin(async move {
                seen.lock().unwrap().push((branch, property));
                Ok(serde_json::json!({"ready": true}))
            })
        }
    }

    const HOST: &str = "acme.example.test";

    async fn serve_probe(
        seen: Arc<Mutex<Vec<(Option<String>, Option<String>)>>>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let router = hospitality_setup_router(vec![HospitalitySetupHttpTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
            backend: Arc::new(Backend { seen }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Value) {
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
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let cache = head
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("cache-control:"))
            .map(|line| line.split_once(':').unwrap().1.trim().to_owned())
            .unwrap_or_default();
        (
            status,
            cache,
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    }

    fn request(host: &str, query: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/hospitality/setup{query} HTTP/1.1\r\n\
             Host: {host}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn envelope_headers_and_first_query_values() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(seen.clone()).await;
        let (status, cache, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(HOST, "?branch=branch-1&branch=other&property=hotel-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(cache, "private, no-store");
        assert_eq!(body["data"]["ready"], true);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(Some("branch-1".to_owned()), Some("hotel-1".to_owned()))]
        );
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new()))).await;
        let (status, _, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("attacker.example.test", ""),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[test]
    fn query_value_mirrors_search_params_get() {
        assert_eq!(query_value(Some("branch="), "branch"), Some(String::new()));
        assert_eq!(query_value(Some("x=1"), "branch"), None);
        assert_eq!(query_value(None, "branch"), None);
        assert_eq!(
            query_value(Some("property=a%20b"), "property"),
            Some("a b".to_owned())
        );
    }
}
