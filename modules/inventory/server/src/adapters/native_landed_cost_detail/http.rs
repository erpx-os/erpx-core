//! Owner-local axum router for the native landed-cost detail GET.
//!
//! Transport facts only: exact registered Holding `(host, slug)` targets,
//! one bounded path identity and the retained `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification, Holding
//! scope resolution, the [`LandedCostDetailActor`] projection, the
//! enforcement mode and the purchase-access port stay composition-side
//! behind [`InventoryLandedCostDetailHttpBackend`], exactly like the
//! retained POST command mount — this router never authorizes by itself
//! and never accepts a predicate, a reader or SQL from the request.

use crate::adapters::native_landed_cost_detail::application::LandedCostDetail;
use crate::adapters::native_landed_cost_detail::domain::{
    READ_PATH, invalid_request, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

pub type LandedCostDetailHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LandedCostDetail, BusinessError>> + Send + 'a>>;

/// One detail request as transported. Headers travel verbatim so the
/// composition backend can verify the account proof and resolve scope
/// exactly as on the retained POST command mount.
pub struct LandedCostDetailHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
}

/// Composition backend behind this router. Implementations verify the
/// account proof, project the authorized actor and call
/// `read_landed_cost_detail_pg` on their own connection; an unbound
/// composition must fail closed instead of admitting.
pub trait InventoryLandedCostDetailHttpBackend: Send + Sync {
    fn detail<'a>(
        &'a self,
        request: &'a LandedCostDetailHttpRequest<'a>,
    ) -> LandedCostDetailHttpFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct LandedCostDetailTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryLandedCostDetailHttpBackend>,
}

struct DetailState {
    targets: BTreeMap<(String, String), LandedCostDetailTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_LANDED_COST_DETAIL_CONFIG_INVALID",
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
pub fn router(targets: Vec<LandedCostDetailTarget>) -> Result<Router, BusinessError> {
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
        .route(READ_PATH, get(read))
        .with_state(Arc::new(DetailState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<DetailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request(
                "INVENTORY_LANDED_COST_DETAIL_REQUEST_INVALID",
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
        let detail = target
            .backend
            .detail(&LandedCostDetailHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                id: &id,
            })
            .await?;
        Ok(serde_json::json!({"data": detail.into_value()}))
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
    use crate::adapters::native_landed_cost_detail::domain::not_found;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";

    #[derive(Clone)]
    enum Mode {
        Detail,
        NotFound,
    }

    struct FakeBackend {
        mode: Mode,
        seen: Arc<StdMutex<Vec<(String, String, String)>>>,
    }

    impl InventoryLandedCostDetailHttpBackend for FakeBackend {
        fn detail<'a>(
            &'a self,
            request: &'a LandedCostDetailHttpRequest<'a>,
        ) -> LandedCostDetailHttpFuture<'a> {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.id.to_owned(),
            ));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Detail => Ok(LandedCostDetail {
                        cost: serde_json::json!({"id": "cost-1", "number": "LC-1"}),
                        lines: vec![serde_json::json!({"id": "line-1"})],
                        lots: Vec::new(),
                        events: Vec::new(),
                    }),
                    Mode::NotFound => Err(not_found()),
                }
            })
        }
    }

    fn target(
        mode: Mode,
    ) -> (
        LandedCostDetailTarget,
        Arc<StdMutex<Vec<(String, String, String)>>>,
    ) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            LandedCostDetailTarget {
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
        let (first, _) = target(Mode::Detail);
        let (second, _) = target(Mode::Detail);
        assert!(router(vec![first, second]).is_err());
    }

    #[tokio::test]
    async fn get_returns_data_envelope_to_registered_host_only() {
        let (target, seen) = target(Mode::Detail);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/landed-costs/cost-1",
            HOST,
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {"cost": {"id": "cost-1", "number": "LC-1"}, "lines": [{"id": "line-1"}], "lots": [], "events": []}})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(HOST.to_string(), "acme".to_string(), "cost-1".to_string())]
        );

        let missing = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/landed-costs/cost-1",
            "northstar.example.test",
        )
        .await;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );

        let invalid = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/landed-costs/bad%20id",
            HOST,
        )
        .await;
        assert_eq!(invalid.status, 422);
        assert_eq!(
            invalid.json["error"]["code"],
            "INVENTORY_LANDED_COST_DETAIL_REQUEST_INVALID"
        );

        let post = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/landed-costs/cost-1",
            HOST,
        )
        .await;
        assert_eq!(post.status, 405);
    }

    #[tokio::test]
    async fn backend_errors_keep_retained_codes_and_status() {
        let (target, _) = target(Mode::NotFound);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/landed-costs/cost-9",
            HOST,
        )
        .await;
        assert_eq!(reply.status, 404);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {"code": "LANDED_COST_NOT_FOUND", "message": "Landed cost record not found in your scope."}})
        );
    }
}
