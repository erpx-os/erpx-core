use crate::domain::sales_today::{SalesTodayQuery, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type SalesTodayHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SalesTodayHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub query: &'a SalesTodayQuery,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct SalesTodayHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl SalesTodayHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait SalesTodayHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SalesTodayHttpRequest<'a>,
    ) -> SalesTodayHttpFuture<'a, SalesTodayHttpResponse>;
}

pub struct SalesTodayHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SalesTodayHttpBackend>,
}

struct SalesTodayHttpState {
    targets: BTreeMap<(String, String), SalesTodayHttpTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "SALES_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

pub fn sales_today_router(targets: Vec<SalesTodayHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.holding_slug.chars().count() > 128
            || !target.holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            })
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/sales/today",
            get(read_today),
        )
        .with_state(Arc::new(SalesTodayHttpState {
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
    state: &'a SalesTodayHttpState,
    headers: &'a HeaderMap,
    slug: &str,
) -> Result<&'a SalesTodayHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_component(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .copied()
                    .and_then(hex)
                    .ok_or_else(request_invalid)?;
                let low = bytes
                    .get(index + 2)
                    .copied()
                    .and_then(hex)
                    .ok_or_else(request_invalid)?;
                decoded.push(high * 16 + low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| request_invalid())
}

fn query(raw: Option<&str>) -> Result<SalesTodayQuery, BusinessError> {
    let mut parsed: BTreeMap<String, String> = BTreeMap::new();
    if let Some(raw) = raw {
        for pair in raw.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = decode_component(key)?;
            let value = decode_component(value)?;
            if !matches!(key.as_str(), "kind" | "owner" | "status" | "q" | "orderId")
                || parsed.insert(key, value).is_some()
            {
                return Err(request_invalid());
            }
        }
    }
    Ok(SalesTodayQuery {
        kind: parsed
            .get("kind")
            .cloned()
            .unwrap_or_else(|| "all".to_owned()),
        owner: parsed.get("owner").cloned().unwrap_or_default(),
        status: parsed.get("status").cloned().unwrap_or_default(),
        search: parsed.get("q").cloned().unwrap_or_default(),
        order_id: parsed.get("orderId").cloned(),
    })
}

async fn read_today(
    State(state): State<Arc<SalesTodayHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let query = query(request.uri().query())?;
        let target = target(&state, request.headers(), &slug)?;
        target
            .backend
            .read(SalesTodayHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                query: &query,
                headers: request.headers(),
            })
            .await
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
    use crate::domain::sales_today::access_denied;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        deny: bool,
    }

    impl SalesTodayHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: SalesTodayHttpRequest<'a>,
        ) -> SalesTodayHttpFuture<'a, SalesTodayHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.query.kind,
                request.query.owner,
                request.query.status,
                request.query.search,
                request.query.order_id.as_deref().unwrap_or("-"),
            ));
            let deny = self.deny;
            Box::pin(async move {
                if deny {
                    return Err(access_denied());
                }
                Ok(SalesTodayHttpResponse {
                    data: serde_json::json!({"items":[],"unavailable":[],"observedAt":250,"canCreateFollowup":true,"canReadCrm":true,"canReadDocuments":true}),
                    context: serde_json::json!({"companyId":"co1"}),
                })
            })
        }
    }

    fn probe(deny: bool) -> (Arc<Probe>, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            Arc::new(Probe {
                seen: seen.clone(),
                deny,
            }),
            seen,
        )
    }

    fn probe_target(backend: Arc<Probe>) -> SalesTodayHttpTarget {
        SalesTodayHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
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

    async fn serve_router(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, server)
    }

    fn get(host: &str, suffix: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/sales/today{suffix} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn today_read_echoes_envelope_and_backend_query() {
        let (backend, seen) = probe(false);
        let router = sales_today_router(vec![probe_target(backend)]).unwrap();
        let (addr, server) = serve_router(router).await;
        let (status, value) = http(
            addr,
            get(
                "acme.example.test",
                "?kind=all&owner=team&status=open&q=north&orderId=o1",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(value["data"]["observedAt"], 250);
        assert_eq!(value["context"]["companyId"], "co1");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|all|team|open|north|o1"]
        );
        let (status, _) = http(addr, get("acme.example.test", "")).await;
        assert_eq!(status, 200);
        assert_eq!(
            seen.lock().unwrap()[1].as_str(),
            "acme.example.test|acme|all||||-"
        );
        server.abort();
    }

    #[tokio::test]
    async fn today_read_rejects_unknown_host_and_malformed_query_before_backend() {
        let (backend, seen) = probe(false);
        let router = sales_today_router(vec![probe_target(backend)]).unwrap();
        let (addr, server) = serve_router(router).await;
        let (status, value) = http(addr, get("other.example.test", "?kind=all")).await;
        assert_eq!(status, 404);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        for suffix in ["?kind=all&kind=crm", "?bogus=1", "?q=%zz", "?q=%ff"] {
            let (status, value) = http(addr, get("acme.example.test", suffix)).await;
            assert_eq!(status, 422, "{suffix}");
            assert_eq!(value["error"]["code"], "SALES_TODAY_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn today_read_passes_backend_denial_through() {
        let (backend, seen) = probe(true);
        let router = sales_today_router(vec![probe_target(backend)]).unwrap();
        let (addr, server) = serve_router(router).await;
        let (status, value) = http(addr, get("acme.example.test", "?kind=documents")).await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "SALES_TASK_ACCESS_DENIED");
        assert_eq!(seen.lock().unwrap().len(), 1);
        server.abort();
    }

    #[test]
    fn duplicate_targets_fail_configuration() {
        let (backend, _) = probe(false);
        let again = probe_target(backend);
        let error = sales_today_router(vec![again, sales_today_router_target()]).unwrap_err();
        assert_eq!(error.code, "SALES_CONFIGURATION_INVALID");
    }

    fn sales_today_router_target() -> SalesTodayHttpTarget {
        let (backend, _) = probe(false);
        probe_target(backend)
    }
}
