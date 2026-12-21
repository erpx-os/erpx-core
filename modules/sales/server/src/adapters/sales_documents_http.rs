//! Owner-local HTTP ingress for the native Sales document list.
//!
//! Transport facts only: registered Host/Holding target, exact query shape,
//! bounded private JSON and business-error mapping. Normal Account session
//! resolution, current Company/branch/department scope, purchase admission and
//! the serializable owner read remain composition responsibilities supplied
//! through the backend trait.
use crate::domain::sales_documents::{
    SalesDocumentKind, normalize_status, request_invalid, validate_search,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type SalesDocumentsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SalesDocumentsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub kind: &'a str,
    pub search: &'a str,
    pub status: Option<&'a str>,
    pub cursor: Option<&'a str>,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct SalesDocumentsHttpResponse {
    /// Owner read data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl SalesDocumentsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, purchase and owner-unit adapter.
/// The router never mints a session, actor, Company scope or purchase.
pub trait SalesDocumentsHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SalesDocumentsHttpRequest<'a>,
    ) -> SalesDocumentsHttpFuture<'a, SalesDocumentsHttpResponse>;
}

pub type SalesPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Vec<serde_json::Value>>, BusinessError>> + Send + 'a>>;

pub struct SalesPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub kind: &'a str,
    pub values: &'a [serde_json::Value],
    pub headers: &'a HeaderMap,
}

pub trait SalesPlanExecute: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: SalesPlanExecuteRequest<'a>,
    ) -> SalesPlanExecuteFuture<'a>;
}

pub const SALES_PLAN_MAX_ROWS: usize = 500;

fn plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SALES_PLAN_EXECUTION_UNAVAILABLE",
        "The native Sales plan execution is unavailable.",
    )
}

pub struct PgSalesPlanExecutor {
    executor: crate::adapters::native_lane_30::PgSalesReadExecute,
}

impl PgSalesPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            executor: crate::adapters::native_lane_30::PgSalesReadExecute::new(pool),
        }
    }

    pub fn resolves(kind: &str, bind_count: usize) -> bool {
        crate::adapters::native_lane_30::is_read_execute_kind(kind)
            && crate::adapters::native_sales_read_sql::read_statement(kind)
                .is_some_and(|statement| statement.bind_count == bind_count)
    }
}

impl SalesPlanExecute for PgSalesPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: SalesPlanExecuteRequest<'a>,
    ) -> SalesPlanExecuteFuture<'a> {
        use crate::adapters::native_lane_30::SalesReadExecute as _;
        Box::pin(async move {
            if !Self::resolves(request.kind, request.values.len()) {
                return Ok(None);
            }
            let rows = self
                .executor
                .execute(request.kind, request.values.to_vec())
                .await?;
            Ok(Some(rows))
        })
    }
}

pub struct SalesDocumentsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn SalesDocumentsHttpBackend>,
}

struct SalesDocumentsHttpState {
    targets: BTreeMap<(String, String), SalesDocumentsHttpTarget>,
    executors: BTreeMap<(String, String), Arc<dyn SalesPlanExecute>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

pub fn sales_documents_router(
    targets: Vec<SalesDocumentsHttpTarget>,
) -> Result<Router, BusinessError> {
    sales_documents_router_with_plan_executors(targets, Vec::new())
}

pub fn sales_documents_router_with_plan_executors(
    targets: Vec<SalesDocumentsHttpTarget>,
    executors: Vec<((String, String), Arc<dyn SalesPlanExecute>)>,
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
                "SALES_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    let mut configured_executors = BTreeMap::new();
    for (key, executor) in executors {
        if !configured.contains_key(&key) || configured_executors.insert(key, executor).is_some() {
            return Err(BusinessError::invalid(
                "SALES_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/sales/documents",
            get(list_documents),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/sales/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(SalesDocumentsHttpState {
            targets: configured,
            executors: configured_executors,
        })))
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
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
    state: &'a SalesDocumentsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SalesDocumentsHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_component(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .copied()
                    .and_then(hex)
                    .ok_or_else(request_invalid)?;
                let low = bytes
                    .get(index + 2)
                    .copied()
                    .and_then(hex)
                    .ok_or_else(request_invalid)?;
                decoded.push(high * 16 + low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| request_invalid())
}

fn query(raw: Option<&str>) -> Result<BTreeMap<String, String>, BusinessError> {
    let mut parsed = BTreeMap::new();
    if let Some(raw) = raw {
        for pair in raw.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = decode_component(key)?;
            let value = decode_component(value)?;
            if !matches!(key.as_str(), "kind" | "q" | "status" | "cursor")
                || parsed.insert(key, value).is_some()
            {
                return Err(request_invalid());
            }
        }
    }
    Ok(parsed)
}

async fn plan_read(
    State(state): State<Arc<SalesDocumentsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    const BODY_LIMIT: usize = 16 * 1024;
    let result = async move {
        let resolved = target(&state, request.headers(), &slug)?;
        let key = (resolved.host.clone(), resolved.holding_slug.clone());
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let headers = request.headers().clone();
        if !unique_header(&headers, "content-type")?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(request_invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| request_invalid())?;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| request_invalid())?;
        let object = value.as_object().ok_or_else(request_invalid)?;
        let kind = object
            .get("kind")
            .and_then(|value| value.as_str())
            .ok_or_else(request_invalid)?;
        let values = object
            .get("values")
            .and_then(|value| value.as_array())
            .cloned()
            .ok_or_else(request_invalid)?;
        let statement = crate::adapters::native_sales_read_sql::read_statement(kind)
            .map(|statement| (statement.sql, statement.bind_count))
            .or_else(|| {
                crate::adapters::native_lock_sql::lock_plan(kind)
                    .map(|sql| (sql, sql.matches('?').count()))
            })
            .ok_or_else(request_invalid)?;
        if values.len() != statement.1 {
            return Err(request_invalid());
        }
        let mut executed = None;
        if PgSalesPlanExecutor::resolves(kind, values.len())
            && let Some(executor) = state.executors.get(&key)
        {
            let request = SalesPlanExecuteRequest {
                host: &resolved.host,
                holding_slug: &resolved.holding_slug,
                kind,
                values: &values,
                headers: &headers,
            };
            if let Some(rows) = executor.execute_plan(request).await? {
                if rows.len() > SALES_PLAN_MAX_ROWS || !rows.iter().all(|row| row.is_object()) {
                    return Err(plan_unavailable());
                }
                executed = Some(rows);
            }
        }
        let mut data = serde_json::json!({
            "statements": [{ "sql": statement.0, "values": values }]
        });
        if let Some(rows) = executed
            && let Some(object) = data.as_object_mut()
        {
            object.insert("rows".to_owned(), serde_json::json!(rows));
        }
        Ok(serde_json::json!({"data": data}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn list_documents(
    State(state): State<Arc<SalesDocumentsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let values = query(request.uri().query())?;
        let kind =
            SalesDocumentKind::parse(values.get("kind").map(String::as_str).unwrap_or_default())?;
        let search = values.get("q").map(String::as_str).unwrap_or("");
        validate_search(search)?;
        let status = normalize_status(values.get("status").map(String::as_str))?;
        let cursor = values
            .get("cursor")
            .map(String::as_str)
            .filter(|value| !value.is_empty());
        if cursor.is_some_and(|value| value.chars().count() > 4_096) {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        target
            .backend
            .read(SalesDocumentsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                kind: kind.as_str(),
                search,
                status: status.as_deref(),
                cursor,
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
    use std::sync::Mutex;

    struct Noop;

    impl SalesDocumentsHttpBackend for Noop {
        fn read<'a>(
            &'a self,
            _request: SalesDocumentsHttpRequest<'a>,
        ) -> SalesDocumentsHttpFuture<'a, SalesDocumentsHttpResponse> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ))
            })
        }
    }

    struct PlanProbe {
        seen: Arc<Mutex<Vec<String>>>,
        deny: bool,
        decline: bool,
        rows: Vec<serde_json::Value>,
    }

    fn plan_probe(
        seen: Arc<Mutex<Vec<String>>>,
        deny: bool,
        decline: bool,
        rows: Vec<serde_json::Value>,
    ) -> Arc<PlanProbe> {
        Arc::new(PlanProbe {
            seen,
            deny,
            decline,
            rows,
        })
    }

    impl SalesPlanExecute for PlanProbe {
        fn execute_plan<'a>(
            &'a self,
            request: SalesPlanExecuteRequest<'a>,
        ) -> SalesPlanExecuteFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.kind,
                serde_json::to_string(request.values).unwrap()
            ));
            let deny = self.deny;
            let decline = self.decline;
            let rows = self.rows.clone();
            Box::pin(async move {
                if deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                if decline {
                    return Ok(None);
                }
                Ok(Some(rows))
            })
        }
    }

    fn target() -> SalesDocumentsHttpTarget {
        SalesDocumentsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Noop),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    async fn serve_router(router: Router) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (port, server)
    }

    fn post(host: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/sales/command-plan HTTP/1.1\r\nHost: {host}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn executor_router(probe: Arc<PlanProbe>) -> Router {
        sales_documents_router_with_plan_executors(
            vec![target()],
            vec![(
                ("acme.example.test".into(), "acme".into()),
                probe as Arc<dyn SalesPlanExecute>,
            )],
        )
        .unwrap()
    }

    #[tokio::test]
    async fn command_plan_executes_with_full_payload_and_keeps_statements() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = plan_probe(
            seen.clone(),
            false,
            false,
            vec![serde_json::json!({"id": "row-1"})],
        );
        let (port, server) = serve_router(executor_router(probe)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_notification_settings","values":["company"]}"#;
        let (status, value) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 200);
        assert_eq!(value["data"]["rows"][0]["id"], "row-1");
        let expected =
            crate::adapters::native_sales_read_sql::read_statement("sales_rd_notification_settings")
                .unwrap()
                .sql;
        assert_eq!(value["data"]["statements"][0]["sql"], expected);
        assert_eq!(value["data"]["statements"][0]["values"][0], "company");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|sales_rd_notification_settings|[\"company\"]"]
        );
        let (status, value) = http(addr, post("other.example.test", body)).await;
        assert_eq!(status, 404);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(seen.lock().unwrap().len(), 1);
        server.abort();
    }

    #[tokio::test]
    async fn command_plan_bind_arity_is_checked_before_execution() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = plan_probe(
            seen.clone(),
            false,
            false,
            vec![serde_json::json!({"id": "row-1"})],
        );
        let (port, server) = serve_router(executor_router(probe)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_notification_settings","values":["company",7]}"#;
        let (status, _) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn command_plan_execution_denial_fails_closed_without_planning() {
        let probe = plan_probe(Arc::new(Mutex::new(Vec::new())), true, false, Vec::new());
        let (port, server) = serve_router(executor_router(probe)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_notification_settings","values":["company"]}"#;
        let (status, value) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 403);
        assert_eq!(value["error"]["code"], "PLAN_DENIED");
        assert!(value.get("data").is_none());
        server.abort();
    }

    #[tokio::test]
    async fn command_plan_declined_kind_falls_back_to_registered_plan() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = plan_probe(seen.clone(), false, true, Vec::new());
        let (port, server) = serve_router(executor_router(probe)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_followup_guard","values":["followup-1"]}"#;
        let (status, value) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 200);
        let expected =
            crate::adapters::native_sales_read_sql::read_statement("sales_rd_followup_guard")
                .unwrap()
                .sql;
        assert_eq!(value["data"]["statements"][0]["sql"], expected);
        assert_eq!(value["data"]["statements"][0]["values"][0], "followup-1");
        assert!(value["data"].get("rows").is_none());
        assert!(seen.lock().unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn command_plan_declining_executor_keeps_statements_without_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = plan_probe(seen.clone(), false, true, Vec::new());
        let (port, server) = serve_router(executor_router(probe)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_notification_settings","values":["company"]}"#;
        let (status, value) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 200);
        assert!(value["data"]["statements"][0]["sql"].is_string());
        assert!(value["data"].get("rows").is_none());
        assert_eq!(seen.lock().unwrap().len(), 1);
        server.abort();
    }

    #[tokio::test]
    async fn command_plan_oversized_executor_rows_fail_closed() {
        let rows = (0..=SALES_PLAN_MAX_ROWS)
            .map(|index| serde_json::json!({"id": index}))
            .collect();
        let probe = plan_probe(Arc::new(Mutex::new(Vec::new())), false, false, rows);
        let (port, server) = serve_router(executor_router(probe)).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_notification_settings","values":["company"]}"#;
        let (status, value) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 503);
        assert_eq!(value["error"]["code"], "SALES_PLAN_EXECUTION_UNAVAILABLE");
        assert!(value.get("data").is_none());
        server.abort();
    }

    #[tokio::test]
    async fn command_plan_without_executor_keeps_registered_planning() {
        let (port, server) = serve_router(sales_documents_router(vec![target()]).unwrap()).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let body = r#"{"kind":"sales_rd_price_list_active","values":["company","customer","customer","name","id","customer",500]}"#;
        let (status, value) = http(addr, post("acme.example.test", body)).await;
        assert_eq!(status, 200);
        let expected =
            crate::adapters::native_sales_read_sql::read_statement("sales_rd_price_list_active")
                .unwrap()
                .sql;
        assert_eq!(value["data"]["statements"][0]["sql"], expected);
        let (status, _) = http(
            addr,
            post(
                "acme.example.test",
                r#"{"kind":"sales_rd_unknown","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        server.abort();
    }

    #[test]
    fn plan_executor_resolves_only_standalone_reads_with_exact_binds() {
        assert!(PgSalesPlanExecutor::resolves(
            "sales_rd_notification_settings",
            1
        ));
        assert!(PgSalesPlanExecutor::resolves(
            "sales_rd_pricing_list_active_by_id",
            6
        ));
        assert!(!PgSalesPlanExecutor::resolves(
            "sales_rd_notification_settings",
            0
        ));
        assert!(!PgSalesPlanExecutor::resolves(
            "sales_rd_notification_settings",
            2
        ));
        assert!(!PgSalesPlanExecutor::resolves("sales_rd_followup_guard", 1));
        assert!(!PgSalesPlanExecutor::resolves(
            "sales_rd_followup_source_scope_records_read",
            0
        ));
        assert!(!PgSalesPlanExecutor::resolves(
            "sales_rd_package_settlement_sales",
            1
        ));
        assert!(!PgSalesPlanExecutor::resolves("sales_rd_unknown", 0));
        assert!(!PgSalesPlanExecutor::resolves(
            "sales_lock_package_obligations",
            0
        ));
    }

    #[tokio::test]
    async fn pg_plan_executor_executes_reads_and_keeps_guard_planned() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool,
        };
        use sqlx::{Connection, postgres::PgConnectOptions};
        use std::{str::FromStr, time::Duration};
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options =
            PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        let mut admin = sqlx::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        let token = format!(
            "{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let name = format!("erpx_dev_rust_{token}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let run = async {
            let config =
                DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 2,
                    acquire_timeout: Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            sqlx::raw_sql(
                "CREATE TABLE commerce_customer_notification_settings(company_id text PRIMARY KEY,notify_default boolean NOT NULL);\
                 INSERT INTO commerce_customer_notification_settings VALUES('company-1',true),('company-2',false)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let executor: Arc<dyn SalesPlanExecute> = Arc::new(PgSalesPlanExecutor::new(pool.clone()));
            let router = sales_documents_router_with_plan_executors(
                vec![target()],
                vec![(("acme.example.test".into(), "acme".into()), executor)],
            )
            .unwrap();
            let (port, server) = serve_router(router).await;
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let (status, value) = http(
                addr,
                post(
                    "acme.example.test",
                    r#"{"kind":"sales_rd_notification_settings","values":["company-1"]}"#,
                ),
            )
            .await;
            assert_eq!(status, 200);
            assert_eq!(value["data"]["rows"].as_array().unwrap().len(), 1);
            assert_eq!(value["data"]["rows"][0]["company_id"], "company-1");
            assert!(value["data"]["statements"][0]["sql"].is_string());
            let (status, value) = http(
                addr,
                post(
                    "acme.example.test",
                    r#"{"kind":"sales_rd_notification_settings","values":["missing"]}"#,
                ),
            )
            .await;
            assert_eq!(status, 200);
            assert_eq!(value["data"]["rows"].as_array().unwrap().len(), 0);
            let (status, value) = http(
                addr,
                post(
                    "acme.example.test",
                    r#"{"kind":"sales_rd_followup_guard","values":["followup-1"]}"#,
                ),
            )
            .await;
            assert_eq!(status, 200);
            assert!(value["data"].get("rows").is_none());
            assert!(value["data"]["statements"][0]["sql"].is_string());
            server.abort();
            pool.close().await;
        };
        run.await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE \"{name}\" WITH (FORCE)"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
    }

    #[test]
    fn plan_executor_configuration_requires_registered_targets() {
        let probe: Arc<dyn SalesPlanExecute> =
            plan_probe(Arc::new(Mutex::new(Vec::new())), false, false, Vec::new());
        assert!(
            sales_documents_router_with_plan_executors(
                vec![target()],
                vec![(("other.example.test".into(), "acme".into()), probe.clone())],
            )
            .is_err()
        );
        assert!(
            sales_documents_router_with_plan_executors(
                vec![target()],
                vec![
                    (("acme.example.test".into(), "acme".into()), probe.clone()),
                    (("acme.example.test".into(), "acme".into()), probe),
                ],
            )
            .is_err()
        );
    }
}
