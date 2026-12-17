//! Owner-local HTTP ingress for the native Billing evidence scan-drain.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! bounded exact JSON body (`limit`, `offlineMigration`). The session,
//! Platform authority and Control persistence are composition backend
//! responsibilities (nearest patterns: `evidence_transfer_http.rs` /
//! `retry_job_http.rs`). The retained TS drain is a trusted worker call
//! with no user auth; this route exposes the same drain only to a
//! verified Platform-administrator session, mirroring evidence upload.
use crate::domain::command::request_invalid;
use crate::domain::evidence_scan::DrainEvidenceScans;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingEvidenceScanHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingEvidenceScanHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: DrainEvidenceScans,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingEvidenceScanHttpResponse {
    pub processed: u32,
    pub context: Value,
}

/// Composition owns the session, authority and Control persistence.
pub trait BillingEvidenceScanHttpBackend: Send + Sync {
    fn drain<'a>(
        &'a self,
        request: BillingEvidenceScanHttpRequest<'a>,
    ) -> BillingEvidenceScanHttpFuture<'a, BillingEvidenceScanHttpResponse>;
}

pub struct BillingEvidenceScanHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn BillingEvidenceScanHttpBackend>,
}

pub struct BillingEvidenceScanHttpState {
    targets: BTreeMap<(String, String), BillingEvidenceScanHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingEvidenceScanHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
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
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DrainBody {
    limit: Option<u32>,
    offline_migration: Option<bool>,
}

impl BillingEvidenceScanHttpState {
    pub fn new(targets: Vec<BillingEvidenceScanHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "BILLING_EVIDENCE_SCAN_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self { targets: configured })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    pub async fn drain(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.drain_inner(headers, holding_slug, query, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn drain_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let command = if body.is_empty() {
            DrainEvidenceScans::default()
        } else {
            let content_type = unique_header(headers, "content-type")?
                .unwrap_or_default()
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if content_type != "application/json" {
                return Err(request_invalid());
            }
            let parsed: DrainBody =
                serde_json::from_slice(body).map_err(|_| request_invalid())?;
            DrainEvidenceScans {
                limit: parsed.limit.unwrap_or(crate::domain::evidence_scan::DEFAULT_DRAIN_LIMIT),
                offline_migration: parsed.offline_migration.unwrap_or(false),
            }
        };
        let command = command.validate()?;
        let response = target
            .target
            .backend
            .drain(BillingEvidenceScanHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command,
                headers,
            })
            .await?;
        Ok(json_response(
            StatusCode::OK,
            json!({
                "data": {"processed": response.processed},
                "context": response.context,
            }),
        ))
    }
}

async fn drain_handler(
    State(state): State<Arc<BillingEvidenceScanHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .drain(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_evidence_scan_router(
    targets: Vec<BillingEvidenceScanHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingEvidenceScanHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/evidence/scans/drain",
            post(drain_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence_scan::DEFAULT_DRAIN_LIMIT;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        processed: u32,
        error: Mutex<Option<BusinessError>>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                processed: 3,
                error: Mutex::new(None),
            }
        }
    }

    impl BillingEvidenceScanHttpBackend for Fake {
        fn drain<'a>(
            &'a self,
            request: BillingEvidenceScanHttpRequest<'a>,
        ) -> BillingEvidenceScanHttpFuture<'a, BillingEvidenceScanHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "drain:{}:{}:{}",
                    request.holding_slug,
                    request.command.limit,
                    request.command.offline_migration
                ));
                if let Some(error) = self.error.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(BillingEvidenceScanHttpResponse {
                    processed: self.processed,
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    fn state_with(fake: Arc<Fake>) -> BillingEvidenceScanHttpState {
        BillingEvidenceScanHttpState::new(vec![BillingEvidenceScanHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake,
        }])
        .unwrap()
    }

    fn headers(origin: Option<&str>, content_type: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        if let Some(content_type) = content_type {
            headers.insert("content-type", content_type.parse().unwrap());
        }
        headers
    }

    fn json_headers() -> HeaderMap {
        headers(Some("http://127.0.0.1:3102"), Some("application/json"))
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    #[test]
    fn drain_forwards_limit_and_returns_processed() {
        let fake = Arc::new(Fake::default());
        let state = state_with(fake.clone());
        let response = block_on(state.drain(
            &json_headers(),
            "acme",
            None,
            br#"{"limit":10,"offlineMigration":true}"#,
        ));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["drain:acme:10:true"]
        );
    }

    #[test]
    fn empty_body_uses_retained_defaults_and_zero_is_empty_drain() {
        let fake = Arc::new(Fake { processed: 0, ..Fake::default() });
        let state = state_with(fake.clone());
        let response = block_on(state.drain(&json_headers(), "acme", None, b""));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [format!("drain:acme:{DEFAULT_DRAIN_LIMIT}:false")]
        );
    }

    #[test]
    fn backend_forbidden_maps_to_403_and_bad_origin_is_denied() {
        let fake = Arc::new(Fake {
            error: Mutex::new(Some(BusinessError::new(
                FailureKind::Forbidden,
                "FORBIDDEN",
                "Platform billing write permission required.",
            ))),
            ..Fake::default()
        });
        let state = state_with(fake.clone());
        let denied = block_on(state.drain(&json_headers(), "acme", None, b"{}"));
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let bad_origin = block_on(state.drain(
            &headers(Some("https://evil.example"), Some("application/json")),
            "acme",
            None,
            b"{}",
        ));
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);
        // Origin denial happens before the backend (auth) is reached.
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn malformed_inputs_are_422_before_backend() {
        let fake = Arc::new(Fake::default());
        let state = state_with(fake.clone());
        let bodies: [&[u8]; 6] = [
            br#"{"limit":0}"#,
            br#"{"limit":101}"#,
            br#"{"limit":1.5}"#,
            br#"{"limit":"10"}"#,
            br#"{"unknown":1}"#,
            br#"not-json"#,
        ];
        for body in bodies {
            let response = block_on(state.drain(&json_headers(), "acme", None, body));
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "body: {}",
                String::from_utf8_lossy(body)
            );
        }
        let queried = block_on(state.drain(&json_headers(), "acme", Some("limit=10"), b"{}"));
        assert_eq!(queried.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let wrong_type = block_on(state.drain(
            &headers(Some("http://127.0.0.1:3102"), Some("text/plain")),
            "acme",
            None,
            b"{}",
        ));
        assert_eq!(wrong_type.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn unknown_target_is_404() {
        let state = state_with(Arc::new(Fake::default()));
        let response = block_on(state.drain(&json_headers(), "other", None, b"{}"));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");

    fn exact_error(code: &str, message: &str) -> String {
        format!("{{\"error\":{{\"code\":\"{code}\",\"message\":\"{message}\"}}}}")
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    // Wire passthrough the retained TS client depends on: 4xx keeps the
    // native status/code/message; the offline-freeze conflict and the
    // fail-closed unavailable backend keep their exact envelopes.
    #[test]
    fn backend_conflict_and_unavailable_keep_exact_envelopes() {
        let conflict = Arc::new(Fake {
            error: Mutex::new(Some(
                crate::domain::evidence_scan::offline_scan_requires_freeze(),
            )),
            ..Fake::default()
        });
        let state = state_with(conflict);
        let response = block_on(state.drain(&json_headers(), "acme", None, b"{}"));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(response.headers().get("content-type").unwrap(), "application/json");
        assert_eq!(
            block_on(body_text(response)),
            exact_error(
                "OFFLINE_BILLING_SCAN_REQUIRES_UPLOAD_FREEZE",
                "Offline Billing evidence scans require frozen uploads."
            )
        );

        let unavailable = Arc::new(Fake {
            error: Mutex::new(Some(BusinessError::new(
                FailureKind::Unavailable,
                "BILLING_EVIDENCE_SCAN_BACKEND_UNAVAILABLE",
                "The native Billing evidence scan backend is unavailable.",
            ))),
            ..Fake::default()
        });
        let state = state_with(unavailable);
        let response = block_on(state.drain(&json_headers(), "acme", None, b"{}"));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            block_on(body_text(response)),
            exact_error(
                "BILLING_EVIDENCE_SCAN_BACKEND_UNAVAILABLE",
                "The native Billing evidence scan backend is unavailable."
            )
        );

        // No Host header at all: the registered target cannot be selected.
        let state = state_with(Arc::new(Fake::default()));
        let response = block_on(state.drain(&HeaderMap::new(), "acme", None, b"{}"));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            block_on(body_text(response)),
            exact_error(NOT_FOUND.0, NOT_FOUND.1)
        );
    }

    const ROUTER_HOST: &str = "acme.example.test";
    const ROUTER_ORIGIN: &str = "https://acme.example.test";
    const DRAIN_ROUTE: &str = "/api/v1/holdings/acme/billing/evidence/scans/drain";
    const DRAIN_OK: &str = "{\"context\":{\"companyId\":\"acme-co\"},\"data\":{\"processed\":3}}";

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = billing_evidence_scan_router(vec![BillingEvidenceScanHttpTarget {
            host: ROUTER_HOST.into(),
            holding_slug: "acme".into(),
            origin: ROUTER_ORIGIN.into(),
            backend: fake,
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

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, head, body)
    }

    fn raw_get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    fn raw_post(
        path: &str,
        host: &str,
        origin: Option<&str>,
        content_type: Option<&str>,
        body: &str,
    ) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let content_type =
            content_type.map_or_else(String::new, |value| format!("Content-Type: {value}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{origin}{content_type}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    // TS-shaped wire: the retained client POSTs Host + Origin
    // https://{host} + Content-Type application/json with a compact
    // {limit?, offlineMigration?} body ({} for the jobs drain) and reads
    // {data:{processed}} from the 200 reply.
    #[tokio::test]
    async fn router_serves_ts_shaped_drain_and_rejects_edges_exact() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let json = Some("application/json");

        let (status, head, text) = http_raw(
            addr,
            raw_post(
                DRAIN_ROUTE,
                ROUTER_HOST,
                Some(ROUTER_ORIGIN),
                json,
                "{\"limit\":10,\"offlineMigration\":true}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, DRAIN_OK);
        let head = head.to_ascii_lowercase();
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(
            head.contains("x-content-type-options: nosniff"),
            "{head}"
        );

        // Worker shape: empty JSON object uses the retained defaults.
        let (status, _, text) = http_raw(
            addr,
            raw_post(DRAIN_ROUTE, ROUTER_HOST, Some(ROUTER_ORIGIN), json, "{}"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, DRAIN_OK);

        // Partial bodies: each field defaults independently.
        for body in ["{\"limit\":5}", "{\"offlineMigration\":true}"] {
            let (status, _, text) = http_raw(
                addr,
                raw_post(DRAIN_ROUTE, ROUTER_HOST, Some(ROUTER_ORIGIN), json, body),
            )
            .await;
            assert_eq!(status, 200, "{body}");
            assert_eq!(text, DRAIN_OK, "{body}");
        }

        // House convention: absent Origin is served, present must be exact.
        let (status, _, text) =
            http_raw(addr, raw_post(DRAIN_ROUTE, ROUTER_HOST, None, json, "{}")).await;
        assert_eq!(status, 200);
        assert_eq!(text, DRAIN_OK);

        let (status, head, text) = http_raw(
            addr,
            raw_post(
                DRAIN_ROUTE,
                ROUTER_HOST,
                Some("https://evil.example"),
                json,
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );

        let (status, _, text) = http_raw(
            addr,
            raw_post(DRAIN_ROUTE, "evil.example.test", None, json, "{}"),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/other/billing/evidence/scans/drain",
                ROUTER_HOST,
                Some(ROUTER_ORIGIN),
                json,
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        for (path, ct, body) in [
            (format!("{DRAIN_ROUTE}?limit=10"), json, "{}"),
            (DRAIN_ROUTE.to_owned(), Some("text/plain"), "{}"),
            (DRAIN_ROUTE.to_owned(), None, "{}"),
            (DRAIN_ROUTE.to_owned(), json, "{\"limit\":0}"),
            (DRAIN_ROUTE.to_owned(), json, "{\"limit\":101}"),
            (DRAIN_ROUTE.to_owned(), json, "{\"limit\":-1}"),
            (DRAIN_ROUTE.to_owned(), json, "{\"offlineMigration\":\"true\"}"),
            (DRAIN_ROUTE.to_owned(), json, "not-json"),
        ] {
            let (status, _, text) = http_raw(
                addr,
                raw_post(&path, ROUTER_HOST, Some(ROUTER_ORIGIN), ct, body),
            )
            .await;
            assert_eq!(status, 422, "{path} {body}");
            assert_eq!(
                text,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "{path} {body}"
            );
        }

        // A charset parameter keeps the media type application/json.
        let (status, _, text) = http_raw(
            addr,
            raw_post(
                DRAIN_ROUTE,
                ROUTER_HOST,
                Some(ROUTER_ORIGIN),
                Some("application/json; charset=utf-8"),
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, DRAIN_OK);

        let duplicate_origin = format!(
            "POST {DRAIN_ROUTE} HTTP/1.1\r\nHost: {ROUTER_HOST}\r\nContent-Type: application/json\r\nOrigin: {ROUTER_ORIGIN}\r\nOrigin: {ROUTER_ORIGIN}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let oversized = "x".repeat(BODY_LIMIT + 1);
        let (status, _, text) = http_raw(
            addr,
            raw_post(DRAIN_ROUTE, ROUTER_HOST, Some(ROUTER_ORIGIN), json, &oversized),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let (status, _, text) =
            http_raw(addr, raw_get(DRAIN_ROUTE, ROUTER_HOST, Some(ROUTER_ORIGIN))).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        for path in [
            "/api/v1/holdings/acme/billing/evidence/scans",
            "/api/v1/holdings/acme/billing/evidence/scans/drain/",
        ] {
            let (status, _, text) = http_raw(
                addr,
                raw_post(path, ROUTER_HOST, Some(ROUTER_ORIGIN), json, "{}"),
            )
            .await;
            assert_eq!(status, 404, "{path}");
            assert_eq!(text, "", "{path}");
        }

        let expected: Vec<String> = vec![
            "drain:acme:10:true".into(),
            format!("drain:acme:{DEFAULT_DRAIN_LIMIT}:false"),
            "drain:acme:5:false".into(),
            format!("drain:acme:{DEFAULT_DRAIN_LIMIT}:true"),
            format!("drain:acme:{DEFAULT_DRAIN_LIMIT}:false"),
            format!("drain:acme:{DEFAULT_DRAIN_LIMIT}:false"),
        ];
        assert_eq!(fake.seen.lock().unwrap().as_slice(), expected.as_slice());
    }
}
