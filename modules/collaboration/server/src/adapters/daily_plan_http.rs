//! Native HTTP ingress for `GET`/`POST /holdings/{slug}/daily-plan`.
//!
//! Transport mirrors the retained TS route: GET validates the `date`
//! query (first value) with no origin rule; POST checks Origin-if-present
//! (403 `ORIGIN_FORBIDDEN`), then the Idempotency-Key presence rule
//! (422 `COMMAND_KEY_REQUIRED`), then the JSON body. The envelope is
//! `{data}` with `private, no-store`; href fields get the route's
//! canonical-destination prefixing (fallback list, see domain). Session
//! and snapshot facts stay behind [`DailyPlanBackend`];
//! [`crate::adapters::daily_plan_pg::PgDailyPlanBackend`] is the Postgres
//! owner implementation.
use crate::adapters::http_ingress::{
    bounded, error_response, json_body, unique_header, valid_origin,
};
use crate::domain::daily_plan::{canonicalize_links, parse_iso_date};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, Path, Request, Response, Router, State,
    routing::{get, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type DailyPlanFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DailyPlanActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub struct DailyPlanReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub date: &'a str,
}

pub struct DailyPlanSaveRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: Value,
}

/// Composition-owned actor/snapshot/owner-unit adapter. The router never
/// resolves a session or invents Company authority.
pub trait DailyPlanBackend: Send + Sync {
    fn read<'a>(&'a self, request: DailyPlanReadRequest<'a>) -> DailyPlanFuture<'a, Value>;
    fn save<'a>(&'a self, request: DailyPlanSaveRequest<'a>) -> DailyPlanFuture<'a, Value>;
}

#[derive(Clone)]
pub struct DailyPlanHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn DailyPlanBackend>,
}

pub struct DailyPlanHttpState {
    targets: BTreeMap<(String, String), DailyPlanHttpTarget>,
}

impl DailyPlanHttpState {
    pub fn new(targets: Vec<DailyPlanHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "DAILY_PLAN_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn target<'a>(
    state: &'a DailyPlanHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a DailyPlanHttpTarget, BusinessError> {
    let host = headers
        .get(erpx_platform_runtime_server::public::http_support::header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn ensure_origin(target: &DailyPlanHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    use erpx_platform_runtime_server::public::http_support::header;
    // TS route: `if (origin && origin !== requestPublicOrigin(request))`,
    // so an empty Origin header is absent, never a mismatch.
    if let Some(origin) = unique_header(headers, header::ORIGIN)?.filter(|v| !v.is_empty())
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

/// `URLSearchParams` decoding (`+` space, `%XX` bytes, malformed `%`
/// left literal, invalid UTF-8 lossy), matching the TS route's
/// `searchParams.get("date")`.
fn form_decode(value: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push(hi * 16 + lo);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_first(request: &Request, name: &str) -> Option<String> {
    let query = request.uri().query().unwrap_or("");
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        if form_decode(k) == name {
            return Some(form_decode(v));
        }
    }
    None
}

pub fn daily_plan_router(targets: Vec<DailyPlanHttpTarget>) -> Result<Router, BusinessError> {
    let state = DailyPlanHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/daily-plan",
            get(read_daily_plan).post(save_daily_plan),
        )
        .with_state(Arc::new(state)))
}

async fn read_daily_plan(
    State(state): State<Arc<DailyPlanHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let date_raw = query_first(&request, "date");
        let date = parse_iso_date(date_raw.as_deref())?;
        let headers = request.headers().clone();
        let mut data = target
            .backend
            .read(DailyPlanReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                date: &date,
            })
            .await?;
        canonicalize_links(&mut data, &target.holding_slug);
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn save_daily_plan(
    State(state): State<Arc<DailyPlanHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        let headers = request.headers().clone();
        let key = unique_header(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Provide an Idempotency-Key to save your plan.",
                )
            })?
            .to_owned();
        let input = json_body(request).await?;
        let mut data = target
            .backend
            .save(DailyPlanSaveRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                input,
            })
            .await?;
        canonicalize_links(&mut data, &target.holding_slug);
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl DailyPlanBackend for Probe {
        fn read<'a>(&'a self, request: DailyPlanReadRequest<'a>) -> DailyPlanFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!("read:{}", request.date));
                Ok(
                    serde_json::json!({"date": request.date, "version": 1, "items": [], "choices": [{"id": "task-1", "href": "/work/actions"}], "hiddenCount": 0, "sourcesUnavailable": false}),
                )
            })
        }
        fn save<'a>(&'a self, request: DailyPlanSaveRequest<'a>) -> DailyPlanFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!("save:{}", request.key));
                Ok(
                    serde_json::json!({"date": "2026-09-26", "version": 1, "href": "/work/actions"}),
                )
            })
        }
    }

    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        let router = daily_plan_router(vec![DailyPlanHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    #[tokio::test]
    async fn read_and_save_route() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let raw = "GET /api/v1/holdings/acme/daily-plan?date=2026-09-26 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, text) = http(addr, raw).await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"]["choices"][0]["href"],
            "/holdings/acme/work/actions"
        );
        assert!(text.contains("private, no-store"));
        let body_in = r#"{"date":"2026-09-26","expectedVersion":0,"items":[]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, body, _) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["version"], 1);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "read:2026-09-26".to_owned(),
                "save:plan-key-0001".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn post_validates_origin_then_key_and_get_validates_date() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let raw = "GET /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "Provide an Idempotency-Key to save your plan."
        );
        let raw = "GET /api/v1/holdings/other/daily-plan?date=2026-09-26 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
        assert!(
            daily_plan_router(vec![DailyPlanHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "http://acme.example.test".into(),
                backend: Arc::new(Probe {
                    seen: Arc::new(Mutex::new(Vec::new()))
                })
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn ts_transport_order_and_decoding_pins() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // GET carries no Origin rule (TS GET never checks Origin).
        let raw = "GET /api/v1/holdings/acme/daily-plan?date=2026-09-26 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nConnection: close\r\n\r\n";
        let (status, _, _) = http(addr, raw).await;
        assert_eq!(status, 200);
        // First `date` value wins, as `searchParams.get` does.
        let raw = "GET /api/v1/holdings/acme/daily-plan?date=2026-09-26&date=garbage HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        assert_eq!(http(addr, raw).await.0, 200);
        let raw = "GET /api/v1/holdings/acme/daily-plan?date=garbage&date=2026-09-26 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        // Percent-encoded date decodes before validation, as in TS.
        let raw = "GET /api/v1/holdings/acme/daily-plan?date=%32%30%32%36-%30%39-%32%36 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        assert_eq!(http(addr, raw).await.0, 200);
        // Unknown holding resolves before the date rule (404, not 422).
        let raw = "GET /api/v1/holdings/other/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        // Empty Origin is absent under the TS truthiness guard.
        let body_in = r#"{"date":"2026-09-26","expectedVersion":0,"items":[]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin:\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        assert_eq!(http(addr, &raw).await.0, 200);
        // Empty Idempotency-Key is the TS `!commandKey` branch.
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: {}\r\nIdempotency-Key:\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, body, _) = http(addr, &raw).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        // The key rule precedes body parsing (TS checks it before `request.json()`).
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 8\r\nConnection: close\r\n\r\nnot json";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(
            seen.lock().unwrap().iter().filter(|s| s.starts_with("read:")).count(),
            3
        );
    }

    async fn raw_exact(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
        let (status, _, text) = http(addr, raw).await;
        let mut parts = text.splitn(2, "\r\n\r\n");
        let head = parts.next().unwrap_or("").to_ascii_lowercase();
        let body = parts.next().unwrap_or("").to_owned();
        (status, head, body)
    }

    #[tokio::test]
    async fn exact_bytes_codes_and_dispatch_pins() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let host = "Host: acme.example.test\r\nConnection: close\r\n\r\n";
        // Success: exact body (href canonicalized) and exact header values.
        let raw = format!("GET /api/v1/holdings/acme/daily-plan?date=2026-09-26 HTTP/1.1\r\n{host}");
        let (status, head, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 200);
        assert!(head.contains("cache-control: private, no-store"));
        assert!(head.contains("content-type: application/json"));
        assert!(head.contains("referrer-policy: no-referrer"));
        assert!(head.contains("x-content-type-options: nosniff"));
        assert_eq!(
            body,
            r#"{"data":{"choices":[{"href":"/holdings/acme/work/actions","id":"task-1"}],"date":"2026-09-26","hiddenCount":0,"items":[],"sourcesUnavailable":false,"version":1}}"#
        );
        // Percent-encoded query name decodes before lookup (URLSearchParams).
        let raw =
            format!("GET /api/v1/holdings/acme/daily-plan?d%61te=2026-09-26 HTTP/1.1\r\n{host}");
        assert_eq!(raw_exact(addr, &raw).await.0, 200);
        // Missing, empty and malformed dates are the TS ZodError body.
        for suffix in ["", "?date=", "?date=garbage", "?date=%ZZ"] {
            let raw = format!("GET /api/v1/holdings/acme/daily-plan{suffix} HTTP/1.1\r\n{host}");
            let (status, head, body) = raw_exact(addr, &raw).await;
            assert_eq!(status, 422, "{suffix}");
            assert!(!head.contains("cache-control"), "{suffix}");
            assert_eq!(
                body,
                r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid ISO date"}}"#,
                "{suffix}"
            );
        }
        // Unknown holding: exact NOT_FOUND, resolved before the date rule.
        let raw = format!(
            "GET /api/v1/holdings/other/daily-plan?date=2026-09-26 HTTP/1.1\r\n{host}"
        );
        let (status, _, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 404);
        assert_eq!(body, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        // POST success: exact body, canonicalization also applies on save.
        let body_in = r#"{"date":"2026-09-26","expectedVersion":0,"items":[]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, head, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 200);
        assert!(head.contains("cache-control: private, no-store"));
        assert_eq!(
            body,
            r#"{"data":{"date":"2026-09-26","href":"/holdings/acme/work/actions","version":1}}"#
        );
        // Exact TS ApiError bodies for the origin and command-key rules.
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Provide an Idempotency-Key to save your plan."}}"#
        );
        // Duplicate single-value headers fail closed before the backend.
        let dup_origin = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, dup_origin).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"COLLABORATION_REQUEST_INVALID","message":"Use one unambiguous request header value."}}"#
        );
        let dup_key = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nIdempotency-Key: plan-key-0002\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, dup_key).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"COLLABORATION_REQUEST_INVALID","message":"Use one unambiguous request header value."}}"#
        );
        // Body rules run only after origin and key pass.
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 8\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\nnot json";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"INVALID_JSON","message":"Provide a valid collaboration command."}}"#
        );
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n[]";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"COLLABORATION_INPUT_INVALID","message":"Provide a valid collaboration value."}}"#
        );
        // Unregistered target resolves before origin/key (sibling convention).
        let raw = "POST /api/v1/holdings/other/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        // Router dispatch: unsupported method and unknown path are empty.
        let raw = format!(
            "DELETE /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 405);
        assert_eq!(body, "");
        let raw = format!(
            "GET /api/v1/holdings/acme/weekly-plan?date=2026-09-26 HTTP/1.1\r\n{host}"
        );
        let (status, _, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 404);
        assert_eq!(body, "");
        assert_eq!(
            seen.lock().unwrap().iter().filter(|s| s.starts_with("read:")).count(),
            2
        );
        assert_eq!(
            seen.lock().unwrap().iter().filter(|s| s.starts_with("save:")).count(),
            1
        );
    }
}
