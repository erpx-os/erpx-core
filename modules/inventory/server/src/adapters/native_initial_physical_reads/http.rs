//! Owner-local axum router for the native Sales initial-physical
//! stock-count workspace/flow reads and seed capture.
//!
//! Transport facts only: exact registered Holding `(host, slug)`
//! targets, the retained TS selection-query rules, the POST seed
//! Origin/Idempotency-Key gates and the `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification,
//! Holding scope resolution, the [`InitialPhysicalActor`] projection
//! and every purchase / marked-authority / source / flow port stay
//! composition-side behind
//! [`InventoryInitialPhysicalReadHttpBackend`], exactly like the
//! retained count-read mount — this router never authorizes by
//! itself. The seed handler returns the retained proof capture
//! `{input, seed}`; the lead chains it into the native generic
//! create/seed command (the 201 receipt) at mount time.

use crate::adapters::native_initial_physical_reads::domain::{
    FLOW_PATH, InitialSelection, RECORD_PATH, SeedInput, WORKSPACE_PATH, flow_query_invalid,
    parse_seed_input, parse_selection_query, selection_context_invalid, unavailable, valid_id,
    valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

/// Bounded seed body (retained native command ingress limit).
const BODY_LIMIT: usize = 256 * 1024;

pub type InitialHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

/// One workspace request as transported (selection or record id).
pub struct InitialWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub selection: &'a InitialSelection,
}

/// One record Flow request as transported.
pub struct InitialFlowHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
}

/// One seed-capture request as transported (validated input + key).
pub struct InitialSeedHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: &'a SeedInput,
}

/// Composition backend behind this router. Implementations verify
/// the account proof, project the authorized actor and call the
/// `read_initial_physical_*_pg` / `capture_initial_physical_seed_pg`
/// functions on their own connection.
pub trait InventoryInitialPhysicalReadHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: &'a InitialWorkspaceHttpRequest<'a>,
    ) -> InitialHttpFuture<'a>;
    fn flow<'a>(&'a self, request: &'a InitialFlowHttpRequest<'a>) -> InitialHttpFuture<'a>;
    fn seed<'a>(&'a self, request: &'a InitialSeedHttpRequest<'a>) -> InitialHttpFuture<'a>;
}

/// Fail-closed backend used while composition has bound nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInitialPhysicalHttpBackend;

impl InventoryInitialPhysicalReadHttpBackend for UnavailableInitialPhysicalHttpBackend {
    fn workspace<'a>(
        &'a self,
        _request: &'a InitialWorkspaceHttpRequest<'a>,
    ) -> InitialHttpFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
    fn flow<'a>(&'a self, _request: &'a InitialFlowHttpRequest<'a>) -> InitialHttpFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
    fn seed<'a>(&'a self, _request: &'a InitialSeedHttpRequest<'a>) -> InitialHttpFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct InitialPhysicalReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryInitialPhysicalReadHttpBackend>,
}

struct ReadState {
    targets: BTreeMap<(String, String), InitialPhysicalReadTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_INITIAL_PHYSICAL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_INITIAL_PHYSICAL_REQUEST_INVALID",
        "Use one bounded native Inventory initial physical stock read.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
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

fn bounded_created(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::CREATED, Json(body)).into_response();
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

/// Build the owner-local router. Composition mounts it; this module
/// never edits composition and never mounts itself.
pub fn router(targets: Vec<InitialPhysicalReadTarget>) -> Result<Router, BusinessError> {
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
        .route(WORKSPACE_PATH, get(workspace).post(seed))
        .route(RECORD_PATH, get(record))
        .route(FLOW_PATH, get(flow))
        .with_state(Arc::new(ReadState {
            targets: configured,
        })))
}

fn target_for(
    state: &ReadState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<InitialPhysicalReadTarget, BusinessError> {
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

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Option<Result<&str, BusinessError>> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return Some(Err(invalid_request()));
    }
    Some(first.to_str().map_err(|_| invalid_request()))
}

fn percent_decode(text: &str) -> Result<String, BusinessError> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let hex = |at: usize| -> Result<u8, BusinessError> {
                    let digit = |byte: u8| -> Result<u8, BusinessError> {
                        match byte {
                            b'0'..=b'9' => Ok(byte - b'0'),
                            b'a'..=b'f' => Ok(byte - b'a' + 10),
                            b'A'..=b'F' => Ok(byte - b'A' + 10),
                            _ => Err(selection_context_invalid()),
                        }
                    };
                    Ok(digit(bytes[at])? * 16 + digit(bytes[at + 1])?)
                };
                if index + 2 >= bytes.len() {
                    return Err(selection_context_invalid());
                }
                out.push(hex(index + 1)?);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| selection_context_invalid())
}

/// Retained `URLSearchParams` pair decoding (empty segments skipped).
fn query_pairs(request: &Request) -> Result<Vec<(String, String)>, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Ok(Vec::new());
    };
    let mut pairs = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        pairs.push((percent_decode(key)?, percent_decode(value)?));
    }
    Ok(pairs)
}

async fn workspace(
    State(state): State<Arc<ReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid_request());
        }
        let selection = parse_selection_query(&query_pairs(&request)?)?;
        let target = target_for(&state, &headers, &slug)?;
        let view = target
            .backend
            .workspace(&InitialWorkspaceHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                selection: &selection,
            })
            .await?;
        Ok(serde_json::json!({"data": view}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn record(
    State(state): State<Arc<ReadState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request());
        }
        if request.uri().query().is_some() {
            return Err(selection_context_invalid());
        }
        let target = target_for(&state, &headers, &slug)?;
        let selection = InitialSelection {
            count_id: Some(id.clone()),
            ..InitialSelection::default()
        };
        let view = target
            .backend
            .workspace(&InitialWorkspaceHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                selection: &selection,
            })
            .await?;
        Ok(serde_json::json!({"data": view}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn flow(
    State(state): State<Arc<ReadState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request());
        }
        if request.uri().query().is_some() {
            return Err(flow_query_invalid());
        }
        let target = target_for(&state, &headers, &slug)?;
        let flow = target
            .backend
            .flow(&InitialFlowHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                id: &id,
            })
            .await?;
        Ok(serde_json::json!({"data": flow}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

/// Retained seed-capture transport gates in TS order: Origin first,
/// then the command key, bounded JSON and the strict schema. The
/// backend capture itself stays behind composition proof checks.
async fn seed(
    State(state): State<Arc<ReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid_request());
        }
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        if let Some(origin) = unique_header(&headers, header::ORIGIN) {
            let origin = origin?;
            if origin != format!("https://{host}") {
                return Err(origin_forbidden());
            }
        }
        let target = target_for(&state, &headers, &slug)?;
        let key = match unique_header(&headers, KEY_HEADER) {
            Some(Ok(key)) if !key.is_empty() && key.chars().count() <= 256 => key.to_owned(),
            _ => return Err(command_key_required()),
        };
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let text = std::str::from_utf8(&body)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let input = parse_seed_input(&value)?;
        let captured = target
            .backend
            .seed(&InitialSeedHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                input: &input,
            })
            .await?;
        Ok(serde_json::json!({"data": captured}))
    }
    .await;
    match result {
        Ok(body) => bounded_created(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";

    struct FakeBackend {
        seen: Arc<StdMutex<Vec<String>>>,
    }

    impl InventoryInitialPhysicalReadHttpBackend for FakeBackend {
        fn workspace<'a>(
            &'a self,
            request: &'a InitialWorkspaceHttpRequest<'a>,
        ) -> InitialHttpFuture<'a> {
            let selection = request.selection;
            self.seen.lock().unwrap().push(format!(
                "workspace:{}:{}:{}:{}:{}",
                request.host,
                request.holding_slug,
                selection.count_id.as_deref().unwrap_or("-"),
                selection.warehouse_id.as_deref().unwrap_or("-"),
                selection.count_date.as_deref().unwrap_or("-"),
            ));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "companyId": "company-1", "available": true,
                    "record": selection.count_id.as_ref().map(|id| serde_json::json!({"id": id})),
                }))
            })
        }

        fn flow<'a>(&'a self, request: &'a InitialFlowHttpRequest<'a>) -> InitialHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("flow:{}", request.id));
            Box::pin(async move {
                Ok(
                    serde_json::json!({"kind": "stock_count", "recordId": request.id, "canAct": true, "version": 0}),
                )
            })
        }

        fn seed<'a>(&'a self, request: &'a InitialSeedHttpRequest<'a>) -> InitialHttpFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "seed:{}:{}:{}",
                request.key, request.input.warehouse_id, request.input.product_id
            ));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "input": request.input.input.clone(),
                    "seed": {"kind": "initial", "proof": {"kind": "initial-physical-stock-count", "countId": format!("count-{}", request.key)}},
                }))
            })
        }
    }

    fn target() -> (InitialPhysicalReadTarget, Arc<StdMutex<Vec<String>>>) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (
            InitialPhysicalReadTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                backend: Arc::new(FakeBackend { seen: seen.clone() }),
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

    async fn call(
        addr: SocketAddr,
        method: &str,
        path: &str,
        host: &str,
        extra: &str,
        body: Option<&str>,
    ) -> Reply {
        let mut raw = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        if !extra.is_empty() {
            raw.push_str(extra);
            if !extra.ends_with("\r\n") {
                raw.push_str("\r\n");
            }
        }
        if let Some(body) = body {
            raw.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        raw.push_str("\r\n");
        if let Some(body) = body {
            raw.push_str(body);
        }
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

    fn seed_body() -> String {
        serde_json::json!({
            "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {
                "warehouseId": "warehouse-1", "countDate": "2026-09-06",
                "reason": "Opening physical count",
                "lines": [{"productId": "product-1", "countedQuantity": "12.500"}],
            },
        })
        .to_string()
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        assert!(router(Vec::new()).is_err());
        let (first, _) = target();
        let (second, _) = target();
        assert!(router(vec![first, second]).is_err());
        let (mut bad, _) = target();
        bad.holding_slug = "Acme".into();
        assert!(router(vec![bad]).is_err());
    }

    #[tokio::test]
    async fn workspace_reads_selection_and_record_without_generic_dispatch() {
        let (target, seen) = target();
        let addr = start(router(vec![target]).expect("router")).await;
        let base = "/api/v1/holdings/acme/stock-counts/initial-physical";

        let selection = call(
            addr,
            "GET",
            &format!("{base}?warehouseId=warehouse-1&productId=product-1&countDate=2026-09-06"),
            HOST,
            "",
            None,
        )
        .await;
        assert_eq!(selection.status, 200, "{}", selection.head);
        assert_eq!(selection.json["data"]["available"], true);
        assert!(selection.head.contains("cache-control: private, no-store"));

        let record = call(addr, "GET", &format!("{base}/count-1"), HOST, "", None).await;
        assert_eq!(record.status, 200, "{}", record.head);
        assert_eq!(record.json["data"]["record"]["id"], "count-1");

        let flow = call(addr, "GET", &format!("{base}/count-1/flow"), HOST, "", None).await;
        assert_eq!(flow.status, 200, "{}", flow.head);
        assert_eq!(flow.json["data"]["recordId"], "count-1");
        assert_eq!(flow.json["data"]["canAct"], true);

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                format!("workspace:{HOST}:acme:-:warehouse-1:2026-09-06"),
                format!("workspace:{HOST}:acme:count-1:-:-"),
                "flow:count-1".to_string(),
            ]
            .as_slice()
        );
    }

    #[tokio::test]
    async fn retained_query_gates_reject_before_the_backend() {
        let (target, seen) = target();
        let addr = start(router(vec![target]).expect("router")).await;
        let base = "/api/v1/holdings/acme/stock-counts/initial-physical";

        for (path, message) in [
            (
                format!("{base}?companyId=foreign"),
                "Use the selected initial physical count context.",
            ),
            (
                format!("{base}?warehouseId=a&warehouseId=b"),
                "Use the selected initial physical count context.",
            ),
            (
                format!("{base}?countDate=invalid"),
                "Use the selected initial physical count context.",
            ),
            (
                format!("{base}/count-1?productId=another"),
                "Use the selected initial physical count context.",
            ),
            (
                format!("{base}/count-1/flow?warehouseId=another"),
                "The record Flow does not accept a selection query.",
            ),
        ] {
            let reply = call(addr, "GET", &path, HOST, "", None).await;
            assert_eq!(reply.status, 422, "{path}: {}", reply.head);
            assert_eq!(reply.json["error"]["code"], "VALIDATION_FAILED");
            assert_eq!(reply.json["error"]["message"], message);
        }
        assert!(seen.lock().unwrap().is_empty());

        let unsupported = call(
            addr,
            "GET",
            &format!("{base}/count-1/approve"),
            HOST,
            "",
            None,
        )
        .await;
        assert_eq!(unsupported.status, 404);
        let foreign = call(addr, "GET", base, "northstar.example.test", "", None).await;
        assert_eq!(foreign.status, 404);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn seed_capture_forwards_validated_input_and_key() {
        let (target, seen) = target();
        let addr = start(router(vec![target]).expect("router")).await;
        let base = "/api/v1/holdings/acme/stock-counts/initial-physical";
        let reply = call(
            addr,
            "POST",
            base,
            HOST,
            "Origin: https://acme.example.test\r\nIdempotency-Key: actual-key\r\n",
            Some(&seed_body()),
        )
        .await;
        assert_eq!(reply.status, 201, "{}", reply.head);
        assert_eq!(reply.json["data"]["seed"]["kind"], "initial");
        assert_eq!(
            reply.json["data"]["seed"]["proof"]["countId"],
            "count-actual-key"
        );
        assert_eq!(
            reply.json["data"]["input"]["lines"][0]["productId"],
            "product-1"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["seed:actual-key:warehouse-1:product-1"].as_slice()
        );
    }

    #[tokio::test]
    async fn seed_gates_keep_retained_codes_before_the_backend() {
        let (target, seen) = target();
        let addr = start(router(vec![target]).expect("router")).await;
        let base = "/api/v1/holdings/acme/stock-counts/initial-physical";

        let foreign_origin = call(
            addr,
            "POST",
            base,
            HOST,
            "Origin: https://foreign.example\r\nIdempotency-Key: k\r\n",
            Some(&seed_body()),
        )
        .await;
        assert_eq!(foreign_origin.status, 403);
        assert_eq!(foreign_origin.json["error"]["code"], "ORIGIN_FORBIDDEN");

        let missing_key = call(addr, "POST", base, HOST, "", Some(&seed_body())).await;
        assert_eq!(missing_key.status, 422);
        assert_eq!(missing_key.json["error"]["code"], "COMMAND_KEY_REQUIRED");

        let malformed = call(
            addr,
            "POST",
            base,
            HOST,
            "Idempotency-Key: k\r\n",
            Some("truncated"),
        )
        .await;
        assert_eq!(malformed.status, 422);
        assert_eq!(malformed.json["error"]["code"], "INVALID_JSON");

        let bad_schema = seed_body().replace("\"expectedVersion\":0", "\"expectedVersion\":1");
        let rejected = call(
            addr,
            "POST",
            base,
            HOST,
            "Idempotency-Key: k\r\n",
            Some(&bad_schema),
        )
        .await;
        assert_eq!(rejected.status, 422);
        assert_eq!(rejected.json["error"]["code"], "VALIDATION_FAILED");

        assert!(seen.lock().unwrap().is_empty());

        let post_record = call(
            addr,
            "POST",
            &format!("{base}/count-1"),
            HOST,
            "Idempotency-Key: k\r\n",
            Some(&seed_body()),
        )
        .await;
        assert_eq!(post_record.status, 405);
    }

    #[tokio::test]
    async fn unavailable_backend_fails_closed() {
        let target = InitialPhysicalReadTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            backend: Arc::new(UnavailableInitialPhysicalHttpBackend),
        };
        let addr = start(router(vec![target]).expect("router")).await;
        let reply = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/stock-counts/initial-physical",
            HOST,
            "",
            None,
        )
        .await;
        assert_eq!(reply.status, 503);
        assert_eq!(
            reply.json["error"]["code"],
            "INVENTORY_INITIAL_PHYSICAL_READ_UNAVAILABLE"
        );
    }
}
