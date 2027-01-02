//! Owner-local HTTP ingress for native Commerce returns
//! (`fulfillments/{id}/returns`, `returns/{id}/approve|reject|complete`
//! successor). Transport facts only: exact registered Host/Holding
//! target, exact Origin when present (TS route parity), no query
//! string, one Idempotency-Key, bounded
//! exact JSON body. Session, independent-approver, Finance/inventory
//! journal, attachment and purchased-capability gates remain
//! composition responsibilities supplied through the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type CommerceReturnsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CommerceReturnsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: Option<&'a Value>,
    pub key: Option<&'a CommandKey>,
    pub id: &'a str,
}

pub trait CommerceReturnsHttpBackend: Send + Sync {
    /// Every default fails closed so a mounted router without a returns
    /// backend cannot request, decide or complete a return; composition
    /// mounts `crate::adapters::commerce_returns_backend` (or an equivalent
    /// session/journal/invoice-ported backend) per Holding target.
    fn request_return<'a>(
        &'a self,
        _request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsHttpFuture<'a, Value> {
        Box::pin(async { Err(missing()) })
    }
    fn decide_return<'a>(
        &'a self,
        _approve: bool,
        _request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsHttpFuture<'a, Value> {
        Box::pin(async { Err(missing()) })
    }
    fn complete_return<'a>(
        &'a self,
        _request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsHttpFuture<'a, Value> {
        Box::pin(async { Err(missing()) })
    }
}

pub struct CommerceReturnsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommerceReturnsHttpBackend>,
}

struct State2 {
    targets: BTreeMap<(String, String), CommerceReturnsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_RETURN_REQUEST_INVALID",
        "Use one bounded Commerce return request.",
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
        "COMMERCE_RETURN_CONFIGURATION_INVALID",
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

pub fn commerce_returns_http_router(
    targets: Vec<CommerceReturnsHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commerce/fulfillments/{id}/returns",
            post(request_return),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/returns/{id}/approve",
            post(approve),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/returns/{id}/reject",
            post(reject),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/returns/{id}/complete",
            post(complete),
        )
        .with_state(Arc::new(State2 {
            targets: configured,
        })))
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Request,
    Approve,
    Reject,
    Complete,
}

async fn run(state: Arc<State2>, slug: String, id: String, request: Request, op: Op) -> Response {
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
        let req = CommerceReturnsHttpRequest {
            host: &host_owned,
            holding_slug: &slug_owned,
            headers: &headers,
            body: Some(&body),
            key: Some(&key),
            id: &id,
        };
        match op {
            Op::Request => backend.request_return(req).await,
            Op::Approve => backend.decide_return(true, req).await,
            Op::Reject => backend.decide_return(false, req).await,
            Op::Complete => backend.complete_return(req).await,
        }
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

async fn request_return(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, id, request, Op::Request).await
}
async fn approve(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, id, request, Op::Approve).await
}
async fn reject(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, id, request, Op::Reject).await
}
async fn complete(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, id, request, Op::Complete).await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;
    impl CommerceReturnsHttpBackend for Noop {
        fn request_return<'a>(
            &'a self,
            _: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn decide_return<'a>(
            &'a self,
            _: bool,
            _: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn complete_return<'a>(
            &'a self,
            _: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn CommerceReturnsHttpBackend> = Arc::new(Noop);
        let target = || CommerceReturnsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_returns_http_router(vec![target()]).is_ok());
        assert!(commerce_returns_http_router(vec![target(), target()]).is_err());
        assert!(
            commerce_returns_http_router(vec![CommerceReturnsHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    use std::sync::Mutex;

    const REQUEST_ROUTE: &str = "/api/v1/holdings/acme/commerce/fulfillments/fulfillment-1/returns";
    const APPROVE_ROUTE: &str = "/api/v1/holdings/acme/commerce/returns/return-1/approve";
    const REJECT_ROUTE: &str = "/api/v1/holdings/acme/commerce/returns/return-1/reject";
    const COMPLETE_ROUTE: &str = "/api/v1/holdings/acme/commerce/returns/return-1/complete";
    const REQUEST_BODY: &str = r#"{"expectedVersion":2,"date":"2026-12-01","reason":"Customer returned goods","lines":[{"lineId":"line-1","quantity":"1"}]}"#;
    const DECISION_BODY: &str = r#"{"expectedVersion":1,"reason":"Checked the returned goods"}"#;
    const COMPLETE_BODY: &str = r#"{"expectedVersion":3}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }

    impl Probe {
        fn call(&self, op: &str, request: &CommerceReturnsHttpRequest<'_>) {
            let key = request.key.map_or("", |k| k.as_str());
            let version = request
                .body
                .and_then(|b| b.get("expectedVersion"))
                .and_then(Value::as_i64)
                .unwrap_or_default();
            self.seen.lock().unwrap().push(format!(
                "{op}|{}|{}|{}|{key}|{version}",
                request.host, request.holding_slug, request.id
            ));
        }
        fn result(&self, value: Value) -> Result<Value, BusinessError> {
            match &self.fail {
                Some(error) => Err(error.clone()),
                None => Ok(value),
            }
        }
    }

    impl CommerceReturnsHttpBackend for Probe {
        fn request_return<'a>(
            &'a self,
            request: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsHttpFuture<'a, Value> {
            self.call("request", &request);
            Box::pin(async move {
                self.result(serde_json::json!({
                    "id":"return-req-key-0001","orderId":"order-1","status":"requested","version":1
                }))
            })
        }
        fn decide_return<'a>(
            &'a self,
            approve: bool,
            request: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsHttpFuture<'a, Value> {
            self.call(if approve { "approve" } else { "reject" }, &request);
            Box::pin(async move {
                if approve {
                    self.result(serde_json::json!({
                        "id":"return-1","orderId":"order-1","status":"approved","version":2,
                        "stockJournalId":"stock-1","creditJournalId":"credit-1"
                    }))
                } else {
                    self.result(serde_json::json!({
                        "id":"return-1","orderId":"order-1","status":"rejected","version":2
                    }))
                }
            })
        }
        fn complete_return<'a>(
            &'a self,
            request: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsHttpFuture<'a, Value> {
            self.call("complete", &request);
            Box::pin(async move {
                self.result(serde_json::json!({
                    "id":"return-1","orderId":"order-1","status":"posted","version":4,
                    "creditedMinor":100,"refundMinor":0,"refundId":null
                }))
            })
        }
    }

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_returns_http_router(vec![CommerceReturnsHttpTarget {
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

    #[tokio::test]
    async fn returns_success_exact_bodies_without_origin() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;

        // TS route parity (route.ts:142): absent Origin is served; present must be exact.
        let (status, body, headers) = http(
            addr,
            post(
                REQUEST_ROUTE,
                "acme.example.test",
                None,
                Some("req-key-0001"),
                REQUEST_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"return-req-key-0001","orderId":"order-1","status":"requested","version":1}})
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

        for (route, key, req_body, expected) in [
            (
                APPROVE_ROUTE,
                "approve-key-0001",
                DECISION_BODY,
                serde_json::json!({"data":{"id":"return-1","orderId":"order-1","status":"approved","version":2,"stockJournalId":"stock-1","creditJournalId":"credit-1"}}),
            ),
            (
                REJECT_ROUTE,
                "reject-key-0001",
                DECISION_BODY,
                serde_json::json!({"data":{"id":"return-1","orderId":"order-1","status":"rejected","version":2}}),
            ),
            (
                COMPLETE_ROUTE,
                "complete-key-0001",
                COMPLETE_BODY,
                serde_json::json!({"data":{"id":"return-1","orderId":"order-1","status":"posted","version":4,"creditedMinor":100,"refundMinor":0,"refundId":null}}),
            ),
        ] {
            let (status, body, _) = http(
                addr,
                post(
                    route,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some(key),
                    req_body,
                ),
            )
            .await;
            assert_eq!(status, 200);
            assert_eq!(body, expected);
        }
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "request|acme.example.test|acme|fulfillment-1|req-key-0001|2",
                "approve|acme.example.test|acme|return-1|approve-key-0001|1",
                "reject|acme.example.test|acme|return-1|reject-key-0001|1",
                "complete|acme.example.test|acme|return-1|complete-key-0001|3",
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
            "error":{"code":"COMMERCE_RETURN_REQUEST_INVALID","message":"Use one bounded Commerce return request."}
        });
        let not_found = serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}});
        let key_required = serde_json::json!({
            "error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}
        });
        for (request, expected_status, expected_body) in [
            (
                post(
                    REQUEST_ROUTE,
                    "evil.example.test",
                    Some("https://acme.example.test"),
                    Some("req-key-0001"),
                    REQUEST_BODY,
                ),
                404,
                not_found.clone(),
            ),
            (
                post(
                    "/api/v1/holdings/other/commerce/fulfillments/fulfillment-1/returns",
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("req-key-0001"),
                    REQUEST_BODY,
                ),
                404,
                not_found,
            ),
            (
                post(
                    REQUEST_ROUTE,
                    "acme.example.test",
                    Some("https://evil.example.test"),
                    Some("req-key-0001"),
                    REQUEST_BODY,
                ),
                403,
                serde_json::json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}),
            ),
            (
                post(
                    &format!("{REQUEST_ROUTE}?print=1"),
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("req-key-0001"),
                    REQUEST_BODY,
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    REQUEST_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    None,
                    REQUEST_BODY,
                ),
                422,
                key_required.clone(),
            ),
            (
                post(
                    REQUEST_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("bad key"),
                    REQUEST_BODY,
                ),
                422,
                key_required,
            ),
            (
                post(
                    APPROVE_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("approve-key-0001"),
                    "not-json",
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    COMPLETE_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("complete-key-0001"),
                    "[1,2]",
                ),
                422,
                malformed,
            ),
        ] {
            let (status, body, _) = http(addr, request).await;
            assert_eq!(status, expected_status, "{body}");
            assert_eq!(body, expected_body);
        }
        let (status, _, _) = http(
            addr,
            format!(
                "GET {REQUEST_ROUTE} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, 405);
        assert_eq!(seen.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn backend_error_branches_exact_bodies() {
        // Codes/statuses from adapters/commerce_returns.rs and TS errorResponse mapping.
        for (error, route, body, key, expected_status) in [
            (
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                APPROVE_ROUTE,
                DECISION_BODY,
                "approve-key-0001",
                401,
            ),
            (
                BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                ),
                COMPLETE_ROUTE,
                COMPLETE_BODY,
                "complete-key-0001",
                403,
            ),
            (
                BusinessError::new(
                    FailureKind::NotFound,
                    "INVOICED_FULFILLMENT_NOT_FOUND",
                    "An invoiced receipt or delivery was not found.",
                ),
                REQUEST_ROUTE,
                REQUEST_BODY,
                "req-key-0001",
                404,
            ),
            (
                BusinessError::new(
                    FailureKind::NotFound,
                    "RETURN_NOT_FOUND",
                    "Return request not found.",
                ),
                REJECT_ROUTE,
                DECISION_BODY,
                "reject-key-0001",
                404,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "VERSION_CONFLICT",
                    "The return changed. Refresh and try again.",
                ),
                APPROVE_ROUTE,
                DECISION_BODY,
                "approve-key-0001",
                409,
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "COMMERCE_RETURN_UNAVAILABLE",
                    "The Commerce return service is unavailable.",
                ),
                COMPLETE_ROUTE,
                COMPLETE_BODY,
                "complete-key-0001",
                503,
            ),
        ] {
            let expected = serde_json::json!({
                "error":{"code":error.code,"message":error.message}
            });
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

    #[tokio::test]
    async fn raw_bytes_and_transport_edges_exact() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;
        let raw_body = |text: &str| text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        let malformed = r#"{"error":{"code":"COMMERCE_RETURN_REQUEST_INVALID","message":"Use one bounded Commerce return request."}}"#;

        let (status, _, text) = http(
            addr,
            post(
                REQUEST_ROUTE,
                "acme.example.test",
                None,
                Some("req-key-0001"),
                REQUEST_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            raw_body(&text),
            r#"{"data":{"id":"return-req-key-0001","orderId":"order-1","status":"requested","version":1}}"#
        );

        let (status, _, text) = http(
            addr,
            post(
                REQUEST_ROUTE,
                "acme.example.test",
                Some("https://evil.example.test"),
                Some("req-key-0001"),
                REQUEST_BODY,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            raw_body(&text),
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}"#
        );

        let (status, _, text) = http(
            addr,
            post(
                "/api/v1/holdings/other/commerce/fulfillments/fulfillment-1/returns",
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("req-key-0001"),
                REQUEST_BODY,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            raw_body(&text),
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        for duplicate in [
            format!(
                "POST {REQUEST_ROUTE} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nOrigin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: req-key-0001\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{REQUEST_BODY}",
                REQUEST_BODY.len()
            ),
            format!(
                "POST {REQUEST_ROUTE} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: req-key-0001\r\nIdempotency-Key: req-key-0001\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{REQUEST_BODY}",
                REQUEST_BODY.len()
            ),
        ] {
            let (status, _, text) = http(addr, duplicate).await;
            assert_eq!(status, 422);
            assert_eq!(raw_body(&text), malformed);
        }

        let oversized = format!("{{\"pad\":\"{}\"}}", "x".repeat(BODY_LIMIT));
        let (status, _, text) = http(
            addr,
            post(
                REQUEST_ROUTE,
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("req-key-0001"),
                &oversized,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(raw_body(&text), malformed);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
