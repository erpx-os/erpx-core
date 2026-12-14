//! Owner-local axum router for the native reorder-policy list GET.
//!
//! Transport facts only: exact registered Holding `(host, slug)` targets
//! and the retained `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification,
//! Holding scope resolution and the [`ReorderReadActor`] projection stay
//! composition-side behind [`InventoryReorderReadHttpBackend`], exactly
//! like the landed-cost detail mount — this router never authorizes by
//! itself and never accepts a predicate, a reader or SQL from the request.

use crate::adapters::native_reorder_reads::domain::{LIST_PATH, invalid_request, valid_slug};
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

pub type ReorderReadHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<Value>, BusinessError>> + Send + 'a>>;

/// One list request as transported. Headers travel verbatim so the
/// composition backend can verify the account proof and resolve scope.
pub struct ReorderReadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition backend behind this router. Implementations verify the
/// account proof, project the authorized actor and call
/// `read_reorder_policies_pg` on their own connection; an unbound
/// composition must fail closed instead of admitting.
pub trait InventoryReorderReadHttpBackend: Send + Sync {
    fn list<'a>(&'a self, request: &'a ReorderReadHttpRequest<'a>) -> ReorderReadHttpFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct ReorderReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryReorderReadHttpBackend>,
}

struct ListState {
    targets: BTreeMap<(String, String), ReorderReadTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_REORDER_READ_CONFIG_INVALID",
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
pub fn router(targets: Vec<ReorderReadTarget>) -> Result<Router, BusinessError> {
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
        .with_state(Arc::new(ListState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<ListState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid_request("INVENTORY_REORDER_READ_REQUEST_INVALID"));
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
        let rows = target
            .backend
            .list(&ReorderReadHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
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
    use crate::adapters::native_reorder_reads::domain::forbidden;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/commerce/reorder-policies";

    #[derive(Clone)]
    enum Mode {
        Rows,
        Forbidden,
    }

    struct FakeBackend {
        mode: Mode,
        seen: Arc<StdMutex<Vec<(String, String)>>>,
    }

    impl InventoryReorderReadHttpBackend for FakeBackend {
        fn list<'a>(
            &'a self,
            request: &'a ReorderReadHttpRequest<'a>,
        ) -> ReorderReadHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push((request.host.to_owned(), request.holding_slug.to_owned()));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Rows => Ok(vec![
                        serde_json::json!({"id": "policy-1", "sku": "SKU-1"}),
                        serde_json::json!({"id": "policy-2", "sku": "SKU-2"}),
                    ]),
                    Mode::Forbidden => Err(forbidden()),
                }
            })
        }
    }

    fn target(mode: Mode) -> (ReorderReadTarget, Arc<StdMutex<Vec<(String, String)>>>) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            ReorderReadTarget {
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
    async fn get_returns_data_array_to_registered_host_only() {
        let (target, seen) = target(Mode::Rows);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", PATH, HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": [
                {"id": "policy-1", "sku": "SKU-1"},
                {"id": "policy-2", "sku": "SKU-2"},
            ]})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(HOST.to_string(), "acme".to_string())]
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
        let (target, _) = target(Mode::Forbidden);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(addr, "GET", PATH, HOST).await;
        assert_eq!(reply.status, 403);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {
                "code": "INVENTORY_FORBIDDEN",
                "message": "The current role cannot read inventory reorder policies.",
            }})
        );
    }
}
