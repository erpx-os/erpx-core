//! Owner-local HTTP ingress for the native R3 Manufacturing
//! `GET /production/posting-setup/prerequisites` branch. Transport facts only:
//! registered Host/Holding target, bounded private JSON, the retained
//! `Cache-Control` header and business-error mapping. Account session, Company
//! scope, Finance authority, purchased-package admission, locks, the
//! `contextKey` image and the owner SQL read stay behind the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type PrereqHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct PrereqHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// The retained GET returns only `{data}` plus `Cache-Control`.
#[derive(Clone, Debug)]
pub struct PrereqHttpResponse {
    pub data: Value,
}

impl PrereqHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait PrereqHttpBackend: Send + Sync {
    fn prerequisites<'a>(&'a self, request: PrereqHttpRequest<'a>) -> PrereqHttpFuture<'a, Value>;
}

pub struct PrereqHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn PrereqHttpBackend>,
}

struct PrereqHttpState {
    targets: BTreeMap<(String, String), PrereqHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_POSTING_REQUEST_INVALID",
        "Use one unambiguous Manufacturing posting prerequisites request.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

pub fn prerequisites_router(targets: Vec<PrereqHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "MANUFACTURING_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "MANUFACTURING_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/production/posting-setup/prerequisites",
            get(read_prerequisites),
        )
        .with_state(Arc::new(PrereqHttpState {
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
    let mut response = (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn bounded(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

async fn read_prerequisites(
    State(state): State<Arc<PrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let host = unique_header(request.headers(), "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let target = state.targets.get(&(host, slug)).ok_or_else(missing)?;
        target
            .backend
            .prerequisites(PrereqHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(PrereqHttpResponse { data }.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_is_exactly_data() {
        assert_eq!(
            PrereqHttpResponse {
                data: serde_json::json!({"charts":[]})
            }
            .value(),
            serde_json::json!({"data": {"charts":[]}})
        );
    }

    #[test]
    fn router_requires_exact_distinct_registered_targets() {
        let target = || PrereqHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(Noop),
        };
        assert!(prerequisites_router(vec![target()]).is_ok());
        assert!(prerequisites_router(vec![target(), target()]).is_err());
        assert!(prerequisites_router(vec![]).is_err());
        assert!(
            prerequisites_router(vec![PrereqHttpTarget {
                host: "".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn duplicate_headers_are_rejected() {
        let mut headers = HeaderMap::new();
        headers.append("host", HeaderValue::from_static("a.example"));
        headers.append("host", HeaderValue::from_static("b.example"));
        assert_eq!(
            unique_header(&headers, "host").unwrap_err().code,
            "MANUFACTURING_POSTING_REQUEST_INVALID"
        );
    }

    struct Noop;

    impl PrereqHttpBackend for Noop {
        fn prerequisites<'a>(&'a self, _: PrereqHttpRequest<'a>) -> PrereqHttpFuture<'a, Value> {
            Box::pin(async {
                Ok(serde_json::json!({"charts":[],"accounts":[],"periods":[],"rates":[]}))
            })
        }
    }

    struct Capture;

    impl PrereqHttpBackend for Capture {
        fn prerequisites<'a>(
            &'a self,
            request: PrereqHttpRequest<'a>,
        ) -> PrereqHttpFuture<'a, Value> {
            let cookie = request
                .headers
                .get("cookie")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let company = request
                .headers
                .get("x-erpx-context-company")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            Box::pin(async move { Ok(serde_json::json!({"cookie": cookie, "company": company})) })
        }
    }

    fn probe_router() -> Router {
        prerequisites_router(vec![PrereqHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(Noop),
        }])
        .unwrap()
    }

    async fn call(router: Router, raw: String) -> (u16, String, String) {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status: u16 = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body, text)
    }

    const HOST: &str = "Host: acme.example.test\r\n";
    const PATH: &str = "/api/v1/holdings/acme/production/posting-setup/prerequisites";

    #[tokio::test]
    async fn get_success_exact_body() {
        let raw = format!("GET {PATH} HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n");
        let (status, body, head) = call(probe_router(), raw).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"data":{"accounts":[],"charts":[],"periods":[],"rates":[]}}"#
        );
        assert!(
            head.to_lowercase()
                .contains("cache-control: private, no-store")
        );
    }

    #[tokio::test]
    async fn headers_reach_backend() {
        let router = prerequisites_router(vec![PrereqHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(Capture),
        }])
        .unwrap();
        let raw = format!(
            "GET {PATH} HTTP/1.1\r\n{HOST}Cookie: session=abc\r\nx-erpx-context-company: company-1\r\nConnection: close\r\n\r\n"
        );
        let (status, body, _) = call(router, raw).await;
        assert_eq!(status, 200);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            serde_json::json!({"data": {"cookie": "session=abc", "company": "company-1"}})
        );
    }

    #[tokio::test]
    async fn get_with_query_is_422_exact_body() {
        let raw = format!("GET {PATH}?x=1 HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n");
        let (status, body, _) = call(probe_router(), raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"MANUFACTURING_POSTING_REQUEST_INVALID","message":"Use one unambiguous Manufacturing posting prerequisites request."}}"#
        );
    }

    #[tokio::test]
    async fn unregistered_host_is_404_exact_body() {
        let raw = format!(
            "GET {PATH} HTTP/1.1\r\nHost: attacker.example.test\r\nConnection: close\r\n\r\n"
        );
        let (status, body, head) = call(probe_router(), raw).await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        assert!(
            head.to_lowercase()
                .contains("cache-control: private, no-store")
        );
    }
}
