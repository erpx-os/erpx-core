//! Owner-local axum router for the native transfer-options GET.
//!
//! Transport facts only: exact registered Holding `(host, slug)` targets
//! and the retained `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification,
//! Holding scope resolution and the [`TransferOptionsActor`] projection
//! stay composition-side behind [`InventoryTransferOptionsHttpBackend`],
//! exactly like the landed-cost detail mount — this router never
//! authorizes by itself and never accepts a predicate, a reader or SQL
//! from the request.

use crate::adapters::native_transfer_options::application::TransferOptionsData;
use crate::adapters::native_transfer_options::domain::{OPTIONS_PATH, invalid_request, valid_slug};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

pub type TransferOptionsHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<TransferOptionsData, BusinessError>> + Send + 'a>>;

/// One options request as transported. Headers travel verbatim so the
/// composition backend can verify the account proof and resolve scope.
pub struct TransferOptionsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition backend behind this router. Implementations verify the
/// account proof, project the authorized actor and call
/// `read_transfer_options_pg` on their own connection; an unbound
/// composition must fail closed instead of admitting.
pub trait InventoryTransferOptionsHttpBackend: Send + Sync {
    fn options<'a>(
        &'a self,
        request: &'a TransferOptionsHttpRequest<'a>,
    ) -> TransferOptionsHttpFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct TransferOptionsTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryTransferOptionsHttpBackend>,
}

struct OptionsState {
    targets: BTreeMap<(String, String), TransferOptionsTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_TRANSFER_OPTIONS_CONFIG_INVALID",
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
pub fn router(targets: Vec<TransferOptionsTarget>) -> Result<Router, BusinessError> {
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
        .route(OPTIONS_PATH, get(read))
        .with_state(Arc::new(OptionsState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<OptionsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid_request(
                "INVENTORY_TRANSFER_OPTIONS_REQUEST_INVALID",
            ));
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
        let options = target
            .backend
            .options(&TransferOptionsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await?;
        Ok(serde_json::json!({"data": options.into_value()}))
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
    use crate::adapters::native_transfer_options::domain::scope_required;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/stock-transfers/options";

    #[derive(Clone)]
    enum Mode {
        Options,
        ScopeDenied,
    }

    type Seen = Arc<StdMutex<Vec<(String, String)>>>;

    struct FakeBackend {
        mode: Mode,
        seen: Seen,
    }

    impl InventoryTransferOptionsHttpBackend for FakeBackend {
        fn options<'a>(
            &'a self,
            request: &'a TransferOptionsHttpRequest<'a>,
        ) -> TransferOptionsHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push((request.host.to_owned(), request.holding_slug.to_owned()));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Options => Ok(TransferOptionsData {
                        warehouses: vec![serde_json::json!({"id": "w-1"})],
                        sources: vec![serde_json::json!({"id": "w-1"})],
                        stock: Vec::new(),
                        lots: vec![serde_json::json!({"id": "lot-1"})],
                    }),
                    Mode::ScopeDenied => Err(scope_required()),
                }
            })
        }
    }

    fn target(mode: Mode) -> (TransferOptionsTarget, Seen) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            TransferOptionsTarget {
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
        let (first, _) = target(Mode::Options);
        let (second, _) = target(Mode::Options);
        assert!(router(vec![first, second]).is_err());
        let (mut hostless, _) = target(Mode::Options);
        hostless.host = String::new();
        match router(vec![hostless]) {
            Err(error) => assert_eq!(error.code, "INVENTORY_TRANSFER_OPTIONS_CONFIG_INVALID"),
            Ok(_) => panic!("hostless target must be rejected"),
        }
        let (mut bad_slug, _) = target(Mode::Options);
        bad_slug.holding_slug = "Acme".into();
        assert!(router(vec![bad_slug]).is_err());
    }

    #[tokio::test]
    async fn get_returns_data_envelope_to_registered_host_only() {
        let (target, seen) = target(Mode::Options);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", PATH, HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {
                "warehouses": [{"id": "w-1"}],
                "sources": [{"id": "w-1"}],
                "stock": [],
                "lots": [{"id": "lot-1"}],
            }})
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

        let invalid = call(
            addr,
            "GET",
            "/api/v1/holdings/Acme/stock-transfers/options",
            HOST,
        )
        .await;
        assert_eq!(invalid.status, 422);
        assert_eq!(
            invalid.json,
            serde_json::json!({"error": {
                "code": "INVENTORY_TRANSFER_OPTIONS_REQUEST_INVALID",
                "message": "Use one bounded native Inventory transfer-options read.",
            }})
        );
    }

    #[tokio::test]
    async fn backend_errors_keep_retained_codes_and_status() {
        let (target, _) = target(Mode::ScopeDenied);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(addr, "GET", PATH, HOST).await;
        assert_eq!(reply.status, 403);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {
                "code": "INVENTORY_SCOPE_REQUIRED",
                "message": "An inventory or finance assignment is required.",
            }})
        );
    }
}
