//! Owner-local HTTP ingress for native Commerce fulfillment invoicing
//! and invoice settlement (`fulfillments/{id}/invoice`,
//! `invoices/{id}/settle` successor). Transport facts only: exact
//! registered Host/Holding target, exact Origin when present (TS route
//! parity), no query string, one
//! Idempotency-Key, bounded exact JSON body. Session, `finance.write`,
//! payment-slip binding, journal creation and purchased-capability
//! gates remain composition responsibilities via the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type CommerceInvoicingHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CommerceInvoicingHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: Option<&'a Value>,
    pub key: Option<&'a CommandKey>,
    pub id: &'a str,
}

pub trait CommerceInvoicingHttpBackend: Send + Sync {
    fn invoice_fulfillment<'a>(
        &'a self,
        request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingHttpFuture<'a, Value>;
    fn settle_invoice<'a>(
        &'a self,
        request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingHttpFuture<'a, Value>;
}

pub struct CommerceInvoicingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommerceInvoicingHttpBackend>,
}

struct State2 {
    targets: BTreeMap<(String, String), CommerceInvoicingHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_INVOICING_REQUEST_INVALID",
        "Use one bounded Commerce invoicing request.",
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
        "COMMERCE_INVOICING_CONFIGURATION_INVALID",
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

pub fn commerce_invoicing_http_router(
    targets: Vec<CommerceInvoicingHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/commerce/fulfillments/{id}/invoice",
            post(invoice),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/invoices/{id}/settle",
            post(settle),
        )
        .with_state(Arc::new(State2 {
            targets: configured,
        })))
}

async fn run(
    state: Arc<State2>,
    slug: String,
    id: String,
    request: Request,
    is_invoice: bool,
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
        let req = CommerceInvoicingHttpRequest {
            host: &host_owned,
            holding_slug: &slug_owned,
            headers: &headers,
            body: Some(&body),
            key: Some(&key),
            id: &id,
        };
        if is_invoice {
            backend.invoice_fulfillment(req).await
        } else {
            backend.settle_invoice(req).await
        }
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

async fn invoice(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, id, request, true).await
}
async fn settle(
    State(state): State<Arc<State2>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, id, request, false).await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;
    impl CommerceInvoicingHttpBackend for Noop {
        fn invoice_fulfillment<'a>(
            &'a self,
            _: CommerceInvoicingHttpRequest<'a>,
        ) -> CommerceInvoicingHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
        fn settle_invoice<'a>(
            &'a self,
            _: CommerceInvoicingHttpRequest<'a>,
        ) -> CommerceInvoicingHttpFuture<'a, Value> {
            Box::pin(async { Err(missing()) })
        }
    }

    use std::sync::Mutex;

    const INVOICE_ROUTE: &str = "/api/v1/holdings/acme/commerce/fulfillments/fulfillment-1/invoice";
    const SETTLE_ROUTE: &str = "/api/v1/holdings/acme/commerce/invoices/invoice-1/settle";
    const INVOICE_BODY: &str =
        r#"{"expectedVersion":2,"date":"2026-12-01","dueDate":"2026-12-31"}"#;
    const SETTLE_BODY: &str =
        r#"{"expectedVersion":1,"date":"2026-12-02","amount":"25.50","reference":"PAY-1"}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
    }

    impl Probe {
        fn call(&self, op: &str, request: &CommerceInvoicingHttpRequest<'_>) {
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
    }

    impl CommerceInvoicingHttpBackend for Probe {
        fn invoice_fulfillment<'a>(
            &'a self,
            request: CommerceInvoicingHttpRequest<'a>,
        ) -> CommerceInvoicingHttpFuture<'a, Value> {
            self.call("invoice", &request);
            Box::pin(async move {
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(serde_json::json!({"id":"order-1","invoiceId":"invoice-inv-key-0001"}))
            })
        }
        fn settle_invoice<'a>(
            &'a self,
            request: CommerceInvoicingHttpRequest<'a>,
        ) -> CommerceInvoicingHttpFuture<'a, Value> {
            self.call("settle", &request);
            Box::pin(async move {
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(serde_json::json!({
                    "id":"order-1","paymentId":"payment-settle-key-0001","outstandingMinor":0
                }))
            })
        }
    }

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_invoicing_http_router(vec![CommerceInvoicingHttpTarget {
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

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn CommerceInvoicingHttpBackend> = Arc::new(Noop);
        let target = || CommerceInvoicingHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_invoicing_http_router(vec![target()]).is_ok());
        assert!(commerce_invoicing_http_router(vec![target(), target()]).is_err());
        assert!(
            commerce_invoicing_http_router(vec![CommerceInvoicingHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn invoice_and_settle_success_exact_bodies_without_origin() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(Probe {
            seen: seen.clone(),
            fail: None,
        })
        .await;

        // TS route parity: absent Origin is served; present Origin must be exact.
        let (status, body, headers) = http(
            addr,
            post(
                INVOICE_ROUTE,
                "acme.example.test",
                None,
                Some("inv-key-0001"),
                INVOICE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"order-1","invoiceId":"invoice-inv-key-0001"}})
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

        let (status, body, _) = http(
            addr,
            post(
                SETTLE_ROUTE,
                "acme.example.test",
                Some("https://acme.example.test"),
                Some("settle-key-0001"),
                SETTLE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{"id":"order-1","paymentId":"payment-settle-key-0001","outstandingMinor":0}})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "invoice|acme.example.test|acme|fulfillment-1|inv-key-0001|2",
                "settle|acme.example.test|acme|invoice-1|settle-key-0001|1",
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
            "error":{"code":"COMMERCE_INVOICING_REQUEST_INVALID","message":"Use one bounded Commerce invoicing request."}
        });
        for (request, expected_status, expected_body) in [
            (
                post(
                    INVOICE_ROUTE,
                    "evil.example.test",
                    Some("https://acme.example.test"),
                    Some("inv-key-0001"),
                    INVOICE_BODY,
                ),
                404,
                serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}}),
            ),
            (
                post(
                    "/api/v1/holdings/other/commerce/fulfillments/fulfillment-1/invoice",
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("inv-key-0001"),
                    INVOICE_BODY,
                ),
                404,
                serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}}),
            ),
            (
                post(
                    INVOICE_ROUTE,
                    "acme.example.test",
                    Some("https://evil.example.test"),
                    Some("inv-key-0001"),
                    INVOICE_BODY,
                ),
                403,
                serde_json::json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}),
            ),
            (
                post(
                    &format!("{INVOICE_ROUTE}?print=1"),
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("inv-key-0001"),
                    INVOICE_BODY,
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    INVOICE_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    None,
                    INVOICE_BODY,
                ),
                422,
                serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}),
            ),
            (
                post(
                    INVOICE_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("bad key"),
                    INVOICE_BODY,
                ),
                422,
                serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}),
            ),
            (
                post(
                    INVOICE_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("inv-key-0001"),
                    "not-json",
                ),
                422,
                malformed.clone(),
            ),
            (
                post(
                    SETTLE_ROUTE,
                    "acme.example.test",
                    Some("https://acme.example.test"),
                    Some("settle-key-0001"),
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
                "GET {INVOICE_ROUTE} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, 405);
        assert_eq!(seen.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn backend_error_branches_exact_bodies() {
        // TS sources: errorResponse mappings (UNAUTHENTICATED/PERMISSION_REQUIRED),
        // application ports.error codes, and the native unavailable suffix.
        for (error, route, body, key, expected_status) in [
            (
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                INVOICE_ROUTE,
                INVOICE_BODY,
                "inv-key-0001",
                401,
            ),
            (
                BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                ),
                SETTLE_ROUTE,
                SETTLE_BODY,
                "settle-key-0001",
                403,
            ),
            (
                BusinessError::invalid(
                    "INVALID_DATES",
                    "Invoice and due dates must follow every completion date.",
                ),
                INVOICE_ROUTE,
                INVOICE_BODY,
                "inv-key-0001",
                422,
            ),
            (
                BusinessError::new(
                    FailureKind::NotFound,
                    "DELIVERY_NOT_FOUND",
                    "Delivery or service completion not found.",
                ),
                INVOICE_ROUTE,
                INVOICE_BODY,
                "inv-key-0001",
                404,
            ),
            (
                BusinessError::new(
                    FailureKind::NotFound,
                    "INVOICE_NOT_FOUND",
                    "Connected workflow invoice not found.",
                ),
                SETTLE_ROUTE,
                SETTLE_BODY,
                "settle-key-0001",
                404,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "VERSION_CONFLICT",
                    "A completion changed or is already invoiced. Refresh the order.",
                ),
                INVOICE_ROUTE,
                INVOICE_BODY,
                "inv-key-0001",
                409,
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "COMMERCE_INVOICING_UNAVAILABLE",
                    "The Commerce invoicing service is unavailable.",
                ),
                SETTLE_ROUTE,
                SETTLE_BODY,
                "settle-key-0001",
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
}
