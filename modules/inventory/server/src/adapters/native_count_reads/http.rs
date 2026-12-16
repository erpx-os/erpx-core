//! Owner-local axum router for the native stock-count GET reads.
//!
//! Transport facts only: exact registered Holding `(host, slug)` targets,
//! one bounded path identity and the retained `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification,
//! Holding scope resolution, the `InventoryFlowActor` projection, the
//! enforcement mode, the queued-authority outcome and every purchase /
//! marked / history / options port stay composition-side behind
//! [`InventoryCountReadHttpBackend`], exactly like the retained POST
//! command mount — this router never authorizes by itself and never
//! accepts a predicate, a reader or SQL from the request.

use crate::adapters::native_count_reads::application::{CountDetail, CountOptionsData, CountPage};
use crate::adapters::native_count_reads::domain::{
    CountPageQuery, DETAIL_PATH, LIST_PATH, PAGE_PATH, invalid_request, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Query, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

pub type CountListHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<serde_json::Value>, BusinessError>> + Send + 'a>>;
pub type CountDetailHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CountDetail, BusinessError>> + Send + 'a>>;
pub type CountOptionsHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CountOptionsData, BusinessError>> + Send + 'a>>;
pub type CountPageHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CountPage, BusinessError>> + Send + 'a>>;

/// One collection request as transported. Headers travel verbatim so the
/// composition backend can verify the account proof and resolve scope
/// exactly as on the retained POST command mount.
pub struct CountListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One paginated page request as transported (`q`/`status`/`cursor`).
pub struct CountPageHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: &'a CountPageQuery,
}

/// One detail request as transported.
pub struct CountDetailHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
}

/// Composition backend behind this router. Implementations verify the
/// account proof, project the authorized actor and call the
/// `read_count_*_pg` functions on their own connection; an unbound
/// composition must fail closed instead of admitting.
pub trait InventoryCountReadHttpBackend: Send + Sync {
    fn list<'a>(&'a self, request: &'a CountListHttpRequest<'a>) -> CountListHttpFuture<'a>;
    fn detail<'a>(&'a self, request: &'a CountDetailHttpRequest<'a>) -> CountDetailHttpFuture<'a>;
    fn options<'a>(&'a self, request: &'a CountListHttpRequest<'a>) -> CountOptionsHttpFuture<'a>;
    fn page<'a>(&'a self, request: &'a CountPageHttpRequest<'a>) -> CountPageHttpFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct CountReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryCountReadHttpBackend>,
}

struct ReadState {
    targets: BTreeMap<(String, String), CountReadTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_COUNT_READ_CONFIG_INVALID",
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
pub fn router(targets: Vec<CountReadTarget>) -> Result<Router, BusinessError> {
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
        .route(LIST_PATH, get(list))
        .route(PAGE_PATH, get(page))
        .route(DETAIL_PATH, get(detail))
        .with_state(Arc::new(ReadState {
            targets: configured,
        })))
}

fn target_for(
    state: &ReadState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<CountReadTarget, BusinessError> {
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

async fn list(
    State(state): State<Arc<ReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID"));
        }
        let target = target_for(&state, &headers, &slug)?;
        let http_request = CountListHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
        };
        let counts = target.backend.list(&http_request).await?;
        let options = target.backend.options(&http_request).await?;
        Ok(serde_json::json!({"data": {"counts": counts, "options": options.into_value()}}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[derive(Deserialize)]
struct CountPageQueryParams {
    q: Option<String>,
    status: Option<String>,
    cursor: Option<String>,
}

async fn page(
    State(state): State<Arc<ReadState>>,
    Path(slug): Path<String>,
    Query(params): Query<CountPageQueryParams>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID"));
        }
        let query = CountPageQuery {
            q: params.q.unwrap_or_default(),
            status: params.status.unwrap_or_default(),
            cursor: params.cursor,
        };
        query.validate()?;
        let target = target_for(&state, &headers, &slug)?;
        let page = target
            .backend
            .page(&CountPageHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query: &query,
            })
            .await?;
        Ok(serde_json::json!({"data": page.into_value()}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<ReadState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID"));
        }
        let target = target_for(&state, &headers, &slug)?;
        let detail = target
            .backend
            .detail(&CountDetailHttpRequest {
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
    use crate::adapters::native_count_reads::domain::{invalid_cursor, not_found};
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";

    #[derive(Clone)]
    enum Mode {
        Ok,
        NotFound,
        InvalidCursor,
    }

    struct FakeBackend {
        mode: Mode,
        seen: Arc<StdMutex<Vec<String>>>,
    }

    fn detail_ok() -> CountDetail {
        CountDetail {
            count: serde_json::json!({"id": "count-1", "status": "draft"}),
            lines: vec![serde_json::json!({"id": "line-1"})],
            lot_lines: Vec::new(),
            history: Vec::new(),
            decisions: Vec::new(),
        }
    }

    impl InventoryCountReadHttpBackend for FakeBackend {
        fn list<'a>(&'a self, request: &'a CountListHttpRequest<'a>) -> CountListHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("list:{}:{}", request.host, request.holding_slug));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Ok => Ok(vec![serde_json::json!({"id": "count-1"})]),
                    Mode::NotFound | Mode::InvalidCursor => Err(not_found()),
                }
            })
        }

        fn detail<'a>(
            &'a self,
            request: &'a CountDetailHttpRequest<'a>,
        ) -> CountDetailHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("detail:{}", request.id));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Ok => Ok(detail_ok()),
                    Mode::NotFound | Mode::InvalidCursor => Err(not_found()),
                }
            })
        }

        fn options<'a>(
            &'a self,
            _request: &'a CountListHttpRequest<'a>,
        ) -> CountOptionsHttpFuture<'a> {
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Ok => Ok(CountOptionsData {
                        warehouses: vec![serde_json::json!({"id": "warehouse-1"})],
                        products: Vec::new(),
                        stock: Vec::new(),
                        currency: "USD".into(),
                    }),
                    Mode::NotFound | Mode::InvalidCursor => Err(not_found()),
                }
            })
        }

        fn page<'a>(&'a self, request: &'a CountPageHttpRequest<'a>) -> CountPageHttpFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "page:{}:{}:{}",
                request.query.q,
                request.query.status,
                request.query.cursor.as_deref().unwrap_or("-")
            ));
            let mode = self.mode.clone();
            Box::pin(async move {
                match mode {
                    Mode::Ok => Ok(CountPage {
                        items: vec![serde_json::json!({"id": "count-1", "page_key": "key-1"})],
                        next_cursor: Some("next-1".into()),
                        previous_cursor: None,
                        has_more: true,
                    }),
                    Mode::NotFound => Err(not_found()),
                    Mode::InvalidCursor => Err(invalid_cursor()),
                }
            })
        }
    }

    fn target(mode: Mode) -> (CountReadTarget, Arc<StdMutex<Vec<String>>>) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            CountReadTarget {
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
    async fn collection_returns_counts_and_options_to_registered_host_only() {
        let (target, seen) = target(Mode::Ok);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(addr, "GET", "/api/v1/holdings/acme/stock-counts", HOST).await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {"counts": [{"id": "count-1"}], "options": {"warehouses": [{"id": "warehouse-1"}], "products": [], "stock": [], "lots": [], "currency": "USD"}}})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!("list:{HOST}:acme")]
        );

        let missing = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts",
            "northstar.example.test",
        )
        .await;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );
    }

    #[tokio::test]
    async fn detail_returns_data_envelope_and_retained_error_codes() {
        let (target, seen) = target(Mode::Ok);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/count-1",
            HOST,
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {"count": {"id": "count-1", "status": "draft"}, "lines": [{"id": "line-1"}], "lotLines": [], "history": [], "decisions": []}})
        );
        assert_eq!(seen.lock().unwrap().as_slice(), ["detail:count-1"]);

        let invalid = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/bad%20id",
            HOST,
        )
        .await;
        assert_eq!(invalid.status, 422);
        assert_eq!(
            invalid.json["error"]["code"],
            "INVENTORY_COUNT_READ_REQUEST_INVALID"
        );

        let post = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/stock-counts/count-1",
            HOST,
        )
        .await;
        assert_eq!(post.status, 405);
    }

    #[tokio::test]
    async fn page_returns_filtered_page_and_detail_route_still_wins() {
        let (target, seen) = target(Mode::Ok);
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/page?q=Main&status=draft&cursor=abc",
            HOST,
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {"items": [{"id": "count-1", "page_key": "key-1"}], "nextCursor": "next-1", "previousCursor": null, "hasMore": true}})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(seen.lock().unwrap().as_slice(), ["page:Main:draft:abc"]);

        // The static page segment must not swallow the detail route.
        let detail = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/count-1",
            HOST,
        )
        .await;
        assert_eq!(detail.status, 200, "{}", detail.head);
        assert_eq!(detail.json["data"]["count"]["id"], "count-1");

        let missing = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/page?q=Main",
            "northstar.example.test",
        )
        .await;
        assert_eq!(missing.status, 404);
        assert_eq!(
            missing.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );

        let seen_before = seen.lock().unwrap().len();
        let too_long = format!(
            "/api/v1/holdings/acme/stock-counts/page?q={}",
            "x".repeat(1001)
        );
        let invalid = call(addr, "GET", &too_long, HOST).await;
        assert_eq!(invalid.status, 422);
        assert_eq!(
            invalid.json["error"]["code"],
            "INVENTORY_COUNT_READ_REQUEST_INVALID"
        );
        assert_eq!(seen.lock().unwrap().len(), seen_before);

        let post = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/stock-counts/page",
            HOST,
        )
        .await;
        assert_eq!(post.status, 405);
    }

    #[tokio::test]
    async fn page_invalid_cursor_keeps_retained_code_and_status() {
        let (target, seen) = target(Mode::InvalidCursor);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/page?cursor=bad",
            HOST,
        )
        .await;
        assert_eq!(reply.status, 422);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {"code": "INVALID_CURSOR", "message": "Restart this search to load results."}})
        );
        assert_eq!(seen.lock().unwrap().as_slice(), ["page:::bad"]);
    }

    #[tokio::test]
    async fn backend_errors_keep_retained_codes_and_status() {
        let (target, _) = target(Mode::NotFound);
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/count-9",
            HOST,
        )
        .await;
        assert_eq!(reply.status, 404);
        assert_eq!(
            reply.json,
            serde_json::json!({"error": {"code": "COUNT_NOT_FOUND", "message": "Stock count not found in your workspace."}})
        );
    }
}
