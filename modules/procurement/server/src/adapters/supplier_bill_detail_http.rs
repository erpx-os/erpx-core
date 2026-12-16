//! Owner-local axum ingress for the native supplier-bill detail read.
//!
//! Transport facts only: registered Holding target, match id, bounded JSON and
//! business-error mapping. Account session, current Company scope, purchased
//! package, flow primary and the serializable Holding transaction are supplied
//! through the backend by composition; this router never mints them and never
//! executes SQL itself.

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type SupplierBillDetailHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SupplierBillDetailHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub bill_id: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct SupplierBillDetailHttpResponse {
    /// Complete retained `supplierBillDetail` data: `bill`, `lines`, `receipts`,
    /// `events`, `accounts`, `canReview`, `canPrepare` and the optional
    /// composition-supplied `purchase`. The router never reshapes it.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl SupplierBillDetailHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait SupplierBillDetailHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SupplierBillDetailHttpRequest<'a>,
    ) -> SupplierBillDetailHttpFuture<'a, SupplierBillDetailHttpResponse>;
}

pub struct SupplierBillDetailHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact registered browser origin, for example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn SupplierBillDetailHttpBackend>,
}

struct StateData {
    targets: BTreeMap<(String, String), SupplierBillDetailHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_REQUEST_INVALID",
        "Use one unambiguous Procurement supplier-bill request.",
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
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

pub fn supplier_bill_detail_router(
    targets: Vec<SupplierBillDetailHttpTarget>,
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
                "PROCUREMENT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/supplier-bills/{bill_id}",
            get(read_detail),
        )
        .with_state(Arc::new(StateData {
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
    (
        status(error.kind),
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
    state: &'a StateData,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SupplierBillDetailHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read_detail(
    State(state): State<Arc<StateData>>,
    Path((slug, bill_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        if let Some(origin) = unique_header(request.headers(), "origin")? {
            if origin != target.origin {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
        }
        let bill_id = RecordId::new(bill_id).map_err(|_| request_invalid())?;
        target
            .backend
            .read(SupplierBillDetailHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                bill_id: bill_id.as_str(),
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
    use erpx_platform_runtime_server::public::http_support::serve;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Backend;

    impl SupplierBillDetailHttpBackend for Backend {
        fn read<'a>(
            &'a self,
            request: SupplierBillDetailHttpRequest<'a>,
        ) -> SupplierBillDetailHttpFuture<'a, SupplierBillDetailHttpResponse> {
            let bill_id = request.bill_id.to_owned();
            Box::pin(async move {
                if bill_id == "missing-bill" {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "SUPPLIER_BILL_NOT_FOUND",
                        "Supplier invoice review not found in this scope.",
                    ));
                }
                if bill_id == "forbidden-bill" {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PERMISSION_REQUIRED",
                        "Your selected role does not grant Finance read access.",
                    ));
                }
                Ok(SupplierBillDetailHttpResponse {
                    data: serde_json::json!({
                        "bill": {"id": "bill-1", "company_id": "company"},
                        "lines": [], "receipts": [], "events": [], "accounts": [],
                        "canReview": true, "canPrepare": false,
                        "purchase": {"newWork": true, "settleExisting": false, "history": true, "revision": "r1"},
                    }),
                    context: serde_json::json!({
                        "companyId": "company", "assignmentId": "a1",
                        "assignmentVersion": 2, "revision": 3,
                        "permissions": ["finance.read"],
                    }),
                })
            })
        }
    }

    fn target(host: &str, slug: &str) -> SupplierBillDetailHttpTarget {
        SupplierBillDetailHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Backend),
        }
    }

    #[test]
    fn rejects_duplicate_and_invalid_targets() {
        assert!(supplier_bill_detail_router(vec![target("acme.jesadakorn.com", "acme")]).is_ok());
        assert!(supplier_bill_detail_router(vec![
            target("acme.jesadakorn.com", "acme"),
            target("acme.jesadakorn.com", "acme"),
        ])
        .is_err());
        let mut bad = target("acme.jesadakorn.com", "acme");
        bad.origin = "http://acme.jesadakorn.com".into();
        assert!(supplier_bill_detail_router(vec![bad]).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (status, head.to_lowercase(), body.to_owned())
    }

    #[tokio::test]
    async fn live_router_pins_native_detail_bytes_and_codes() {
        let router =
            supplier_bill_detail_router(vec![target("acme.example.test", "acme")]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let get = |path: &str, extra: &str| {
            format!(
                "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\n{extra}Connection: close\r\n\r\n"
            )
        };

        // Success: retained {data, context} envelope the native TS client
        // reads, with bounded private-cache headers. Origin is optional.
        let (status, head, body) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/supplier-bills/bill-1",
                "Origin: https://acme.jesadakorn.com\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(
            head.contains("x-content-type-options: nosniff"),
            "{head}"
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({
                "data": {
                    "bill": {"id": "bill-1", "company_id": "company"},
                    "lines": [], "receipts": [], "events": [], "accounts": [],
                    "canReview": true, "canPrepare": false,
                    "purchase": {"newWork": true, "settleExisting": false, "history": true, "revision": "r1"},
                },
                "context": {
                    "companyId": "company", "assignmentId": "a1",
                    "assignmentVersion": 2, "revision": 3,
                    "permissions": ["finance.read"],
                },
            })
        );

        // Missing bill: domain SUPPLIER_BILL_NOT_FOUND passes through exact.
        let (status, _head, body) = http(
            addr,
            &get("/api/v1/holdings/acme/supplier-bills/missing-bill", ""),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"SUPPLIER_BILL_NOT_FOUND\",\"message\":\"Supplier invoice review not found in this scope.\"}}"
        );

        // Backend forbidden: retained PERMISSION_REQUIRED passes through.
        let (status, _head, body) = http(
            addr,
            &get("/api/v1/holdings/acme/supplier-bills/forbidden-bill", ""),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Your selected role does not grant Finance read access.\"}}"
        );

        // Foreign origin: exact ORIGIN_FORBIDDEN contract.
        let (status, _head, body) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/supplier-bills/bill-1",
                "Origin: https://other.example.test\r\n",
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}"
        );

        // Query string: exact request-invalid contract.
        let (status, _head, body) = http(
            addr,
            &get("/api/v1/holdings/acme/supplier-bills/bill-1?x=1", ""),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"PROCUREMENT_REQUEST_INVALID\",\"message\":\"Use one unambiguous Procurement supplier-bill request.\"}}"
        );

        // Over-long bill id fails RecordId validation with the same body.
        let long = "a".repeat(201);
        let (status, _head, body) = http(
            addr,
            &get(&format!("/api/v1/holdings/acme/supplier-bills/{long}"), ""),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"PROCUREMENT_REQUEST_INVALID\",\"message\":\"Use one unambiguous Procurement supplier-bill request.\"}}"
        );

        // Unknown Host target: generic not-found, backend never runs.
        let (status, _head, body) = http(
            addr,
            "GET /api/v1/holdings/acme/supplier-bills/bill-1 HTTP/1.1\r\nHost: unknown.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}"
        );

        // GET-only route: POST is not served.
        let (status, _head, _body) = http(
            addr,
            "POST /api/v1/holdings/acme/supplier-bills/bill-1 HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 405);

        server.abort();
    }

    #[test]
    fn response_keeps_data_and_context() {
        let value = SupplierBillDetailHttpResponse {
            data: serde_json::json!({"bill": {}, "canReview": true}),
            context: serde_json::json!({"companyId": "c"}),
        }
        .value();
        assert_eq!(value["data"]["canReview"], serde_json::json!(true));
        assert_eq!(value["context"]["companyId"], serde_json::json!("c"));
    }
}
