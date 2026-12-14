//! Owner-local axum router for the native landed-cost options and
//! for-order GET reads.
//!
//! Transport facts only: exact registered Holding `(host, slug)`
//! targets, one bounded path identity per route and the retained
//! `{data}` envelope with `Cache-Control: private, no-store`.
//! Account-proof verification, Holding scope resolution, the
//! [`LandedOptionsActor`] projection, the enforcement mode and every
//! port stay composition-side behind
//! [`InventoryLandedOptionsHttpBackend`], exactly like the landed-cost
//! detail mount — this router never authorizes by itself and never
//! accepts a predicate, a reader or SQL from the request.

use crate::adapters::native_landed_options::application::LandedCostOptionsData;
use crate::adapters::native_landed_options::domain::{
    FOR_ORDER_PATH, OPTIONS_PATH, invalid_request, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

pub type LandedOptionsHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LandedCostOptionsData, BusinessError>> + Send + 'a>>;
pub type LandedForOrderHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<Value>, BusinessError>> + Send + 'a>>;

/// One options request as transported. Headers travel verbatim so the
/// composition backend can verify the account proof and resolve scope.
pub struct LandedOptionsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub fulfillment_id: &'a str,
}

/// One for-order request as transported.
pub struct LandedForOrderHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub order_id: &'a str,
}

/// Composition backend behind this router. Implementations verify the
/// account proof, project the authorized actor and call
/// `read_landed_cost_options_pg` / `read_landed_costs_for_order_pg`
/// on their own connection; an unbound composition must fail closed
/// instead of admitting.
pub trait InventoryLandedOptionsHttpBackend: Send + Sync {
    fn options<'a>(
        &'a self,
        request: &'a LandedOptionsHttpRequest<'a>,
    ) -> LandedOptionsHttpFuture<'a>;
    fn for_order<'a>(
        &'a self,
        request: &'a LandedForOrderHttpRequest<'a>,
    ) -> LandedForOrderHttpFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct LandedOptionsTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryLandedOptionsHttpBackend>,
}

struct OptionsState {
    targets: BTreeMap<(String, String), LandedOptionsTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_LANDED_OPTIONS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

/// Build the owner-local router. Composition mounts it; this module never
/// edits composition and never mounts itself.
pub fn router(targets: Vec<LandedOptionsTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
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
        .route(OPTIONS_PATH, get(options))
        .route(FOR_ORDER_PATH, get(for_order))
        .with_state(Arc::new(OptionsState {
            targets: configured,
        })))
}

fn target_for(
    state: &OptionsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<LandedOptionsTarget, BusinessError> {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)
}

async fn options(
    State(state): State<Arc<OptionsState>>,
    Path((slug, fulfillment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&fulfillment_id) {
            return Err(invalid_request("INVENTORY_LANDED_OPTIONS_REQUEST_INVALID"));
        }
        let target = target_for(&state, &headers, &slug)?;
        let data = target
            .backend
            .options(&LandedOptionsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                fulfillment_id: &fulfillment_id,
            })
            .await?;
        Ok(serde_json::json!({"data": data.into_value()}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn for_order(
    State(state): State<Arc<OptionsState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&order_id) {
            return Err(invalid_request("INVENTORY_LANDED_OPTIONS_REQUEST_INVALID"));
        }
        let target = target_for(&state, &headers, &slug)?;
        let rows = target
            .backend
            .for_order(&LandedForOrderHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                order_id: &order_id,
            })
            .await?;
        Ok(serde_json::json!({"data": rows}))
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
    use crate::adapters::native_landed_options::domain::{
        BLOCKER_MESSAGE, posted_receipt_required,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const OPTIONS: &str = "/api/v1/holdings/acme/landed-costs/options/fulfillment-1";
    const FOR_ORDER: &str = "/api/v1/holdings/acme/landed-costs/for-order/order-1";

    #[derive(Clone)]
    enum Mode {
        Ok,
        ReceiptDenied,
    }

    struct FakeBackend {
        mode: Mode,
        seen: Arc<StdMutex<Vec<String>>>,
    }

    impl InventoryLandedOptionsHttpBackend for FakeBackend {
        fn options<'a>(
            &'a self,
            request: &'a LandedOptionsHttpRequest<'a>,
        ) -> LandedOptionsHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("options:{}", request.fulfillment_id));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Ok => Ok(LandedCostOptionsData {
                        fulfillment: serde_json::json!({"id": "fulfillment-1"}),
                        accounts: vec![serde_json::json!({"id": "account-1"})],
                        blocker: Some(BLOCKER_MESSAGE.to_owned()),
                    }),
                    Mode::ReceiptDenied => Err(posted_receipt_required()),
                }
            })
        }

        fn for_order<'a>(
            &'a self,
            request: &'a LandedForOrderHttpRequest<'a>,
        ) -> LandedForOrderHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("for-order:{}", request.order_id));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Ok => Ok(vec![serde_json::json!({"id": "cost-1"})]),
                    Mode::ReceiptDenied => Err(posted_receipt_required()),
                }
            })
        }
    }

    fn target(mode: Mode) -> (LandedOptionsTarget, Arc<StdMutex<Vec<String>>>) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            LandedOptionsTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                backend: Arc::new(FakeBackend {
                    mode,
                    seen: seen.clone(),
                }),
            },
            seen,
        )
    }

    async fn start(router: Router) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    struct Reply {
        status: u16,
        json: serde_json::Value,
        head: String,
    }

    async fn call(addr: SocketAddr, method: &str, path: &str, host: &str) -> Reply {
        let raw = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let (raw_head, raw_body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
        Reply {
            status: raw_head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
                .expect("status line"),
            json: serde_json::from_str(raw_body).unwrap_or(serde_json::Value::Null),
            head: raw_head.to_ascii_lowercase(),
        }
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        assert!(router(Vec::new()).is_err());
        let (first, _) = target(Mode::Ok);
        let (second, _) = target(Mode::Ok);
        assert!(router(vec![first, second]).is_err());
    }

    #[tokio::test]
    async fn get_routes_return_data_envelopes_to_registered_host_only() {
        let (target, seen) = target(Mode::Ok);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", OPTIONS, HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {
                "fulfillment": {"id": "fulfillment-1"},
                "accounts": [{"id": "account-1"}],
                "blocker": BLOCKER_MESSAGE,
            }})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));

        let rows = call(addr, "GET", FOR_ORDER, HOST).await;
        assert_eq!(rows.status, 200, "{}", rows.head);
        assert_eq!(rows.json, serde_json::json!({"data": [{"id": "cost-1"}]}));

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "options:fulfillment-1".to_string(),
                "for-order:order-1".to_string()
            ]
        );

        let missing = call(addr, "GET", OPTIONS, "northstar.example.test").await;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );

        let invalid = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/landed-costs/options/bad%20id",
            HOST,
        )
        .await;
        assert_eq!(invalid.status, 422);
        assert_eq!(
            invalid.json["error"]["code"],
            "INVENTORY_LANDED_OPTIONS_REQUEST_INVALID"
        );

        let post = call(addr, "POST", OPTIONS, HOST).await;
        assert_eq!(post.status, 405);

        let bad_order = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/landed-costs/for-order/bad%20id",
            HOST,
        )
        .await;
        assert_eq!(bad_order.status, 422);
        assert_eq!(
            bad_order.json["error"]["code"],
            "INVENTORY_LANDED_OPTIONS_REQUEST_INVALID"
        );

        let bad_slug = call(
            addr,
            "GET",
            "/api/v1/holdings/Acme/landed-costs/for-order/order-1",
            HOST,
        )
        .await;
        assert_eq!(bad_slug.status, 422);
        assert_eq!(
            bad_slug.json["error"]["code"],
            "INVENTORY_LANDED_OPTIONS_REQUEST_INVALID"
        );

        let missing_order = call(addr, "GET", FOR_ORDER, "northstar.example.test").await;
        assert_eq!(missing_order.status, 404);
        assert_eq!(
            missing_order.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );

        let post_order = call(addr, "POST", FOR_ORDER, HOST).await;
        assert_eq!(post_order.status, 405);
    }

    #[tokio::test]
    async fn backend_errors_keep_retained_codes_and_status() {
        let (target, _) = target(Mode::ReceiptDenied);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(addr, "GET", OPTIONS, HOST).await;
        assert_eq!(reply.status, 409);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {
                "code": "POSTED_PURCHASE_RECEIPT_REQUIRED",
                "message": "Choose a posted purchase receipt in your Finance scope.",
            }})
        );
    }
}
