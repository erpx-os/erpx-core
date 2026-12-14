//! Owner-local axum router for the native service-spares GET read.
//!
//! Transport facts only: exact registered Holding `(host, slug)` targets,
//! one bounded path identity and the retained `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification,
//! Holding scope resolution and the [`ServiceSparesActor`] projection stay
//! composition-side behind [`InventoryServiceSparesHttpBackend`], exactly
//! like the reorder reads mount — this router never authorizes by
//! itself and never accepts a predicate, a reader or SQL from the request.

use crate::adapters::native_service_spares::application::ServiceSparesData;
use crate::adapters::native_service_spares::domain::{
    LIST_PATH, invalid_request, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

pub type ServiceSparesHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ServiceSparesData, BusinessError>> + Send + 'a>>;

/// One spares request as transported. Headers travel verbatim so the
/// composition backend can verify the account proof and resolve scope.
pub struct ServiceSparesHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub branch_id: &'a str,
}

/// Composition backend behind this router. Implementations verify the
/// account proof, project the authorized actor and call
/// `read_service_spares_pg` on their own connection; an unbound
/// composition must fail closed instead of admitting.
pub trait InventoryServiceSparesHttpBackend: Send + Sync {
    fn spares<'a>(
        &'a self,
        request: &'a ServiceSparesHttpRequest<'a>,
    ) -> ServiceSparesHttpFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct ServiceSparesTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryServiceSparesHttpBackend>,
}

struct SparesState {
    targets: BTreeMap<(String, String), ServiceSparesTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_SERVICE_SPARES_CONFIG_INVALID",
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
pub fn router(targets: Vec<ServiceSparesTarget>) -> Result<Router, BusinessError> {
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
        .route(LIST_PATH, get(read))
        .with_state(Arc::new(SparesState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<SparesState>>,
    Path((slug, branch_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&branch_id) {
            return Err(invalid_request("INVENTORY_SERVICE_SPARES_REQUEST_INVALID"));
        }
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let data = target
            .backend
            .spares(&ServiceSparesHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                branch_id: &branch_id,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_service_spares::domain::unavailable;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/inventory/service-spares/branch-1";

    #[derive(Clone)]
    enum Mode {
        Rows,
        Unavailable,
    }

    struct FakeBackend {
        mode: Mode,
        seen: Arc<StdMutex<Vec<(String, String, String)>>>,
    }

    impl InventoryServiceSparesHttpBackend for FakeBackend {
        fn spares<'a>(
            &'a self,
            request: &'a ServiceSparesHttpRequest<'a>,
        ) -> ServiceSparesHttpFuture<'a> {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.branch_id.to_owned(),
            ));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Rows => Ok(ServiceSparesData {
                        stock: vec![serde_json::json!({"sku": "SKU-1"})],
                        lots: vec![serde_json::json!({"lot_id": "lot-1"})],
                    }),
                    Mode::Unavailable => Err(unavailable()),
                }
            })
        }
    }

    fn target(
        mode: Mode,
    ) -> (
        ServiceSparesTarget,
        Arc<StdMutex<Vec<(String, String, String)>>>,
    ) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            ServiceSparesTarget {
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
        let (first, _) = target(Mode::Rows);
        let (second, _) = target(Mode::Rows);
        assert!(router(vec![first, second]).is_err());
    }

    #[tokio::test]
    async fn get_returns_stock_and_lots_to_registered_host_only() {
        let (target, seen) = target(Mode::Rows);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", PATH, HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {
                "stock": [{"sku": "SKU-1"}],
                "lots": [{"lot_id": "lot-1"}],
            }})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(HOST.to_string(), "acme".to_string(), "branch-1".to_string())]
        );

        let missing = call(addr, "GET", PATH, "northstar.example.test").await;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );

        let post = call(addr, "POST", PATH, HOST).await;
        assert_eq!(post.status, 405);
    }

    #[tokio::test]
    async fn backend_errors_keep_retained_codes_and_status() {
        let (target, _) = target(Mode::Unavailable);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(addr, "GET", PATH, HOST).await;
        assert_eq!(reply.status, 503);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {
                "code": "INVENTORY_SERVICE_SPARES_UNAVAILABLE",
                "message": "The native Inventory service spares reader is unavailable.",
            }})
        );
    }
}
