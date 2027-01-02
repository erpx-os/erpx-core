//! Native Talent requisition HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded
//! requisition path, one strict JSON command and business-error mapping. Normal
//! Account session resolution, selected Company/branch/department scope,
//! purchase admission and the serializable owner unit remain composition
//! responsibilities behind [`TalentRequisitionHttpBackend`].
use crate::requisition::domain_requisition::{request_invalid, requisition_not_found};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;

pub type TalentRequisitionHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum TalentRequisitionHttpCommand {
    Workspace,
    Detail {
        requisition_id: String,
    },
    Create {
        body: Value,
        idempotency_key: String,
    },
    Change {
        requisition_id: String,
        body: Value,
        idempotency_key: String,
    },
}

pub struct TalentRequisitionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: TalentRequisitionHttpCommand,
}

#[derive(Clone, Debug)]
pub struct TalentRequisitionHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl TalentRequisitionHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub struct TalentRequisitionPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: String,
    pub values: Vec<Value>,
    pub sql: String,
    pub guard: bool,
    pub write: bool,
}

pub type TalentPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct TalentPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub sql: &'a str,
    pub guard: bool,
    pub write: bool,
}

pub trait TalentPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: TalentPlanExecuteRequest<'a>,
    ) -> TalentPlanExecuteFuture<'a>;
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or purchase.
pub trait TalentRequisitionHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: TalentRequisitionHttpRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse>;

    fn plan_execute<'a>(
        &'a self,
        _request: TalentRequisitionPlanRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        Box::pin(async move { Err(plan_unavailable()) })
    }
}

fn plan_response(
    sql: String,
    values: Vec<Value>,
    executed: Value,
) -> Result<TalentRequisitionHttpResponse, BusinessError> {
    let executed = executed_data(executed)?;
    let mut data = serde_json::json!({"statements": [{"sql": sql, "values": values}]});
    if let Value::Object(fields) = executed
        && let Some(map) = data.as_object_mut()
    {
        map.extend(fields);
    }
    Ok(TalentRequisitionHttpResponse {
        data,
        context: serde_json::json!({}),
    })
}

pub struct PgTalentPlanBackend<B> {
    pool: DatabasePool,
    inner: B,
}

impl<B> PgTalentPlanBackend<B> {
    pub fn new(pool: DatabasePool, inner: B) -> Self {
        Self { pool, inner }
    }
}

impl<B: TalentRequisitionHttpBackend> TalentRequisitionHttpBackend for PgTalentPlanBackend<B> {
    fn execute<'a>(
        &'a self,
        request: TalentRequisitionHttpRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        self.inner.execute(request)
    }

    fn plan_execute<'a>(
        &'a self,
        request: TalentRequisitionPlanRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        let executor =
            crate::plan_execute::adapters_plan_execute::PgTalentPlanExecutor::new(self.pool.clone());
        Box::pin(async move {
            let actor =
                crate::plan_execute::adapters_plan_execute::TalentPlanActor::from_headers(request.headers)?;
            let executed = executor
                .execute(&actor, &request.kind, &request.values, request.guard, request.write)
                .await?;
            plan_response(request.sql, request.values, executed)
        })
    }
}

pub struct TalentPlanOnlyBackend {
    inner: Arc<dyn TalentRequisitionHttpBackend>,
}

impl TalentPlanOnlyBackend {
    pub fn new(inner: Arc<dyn TalentRequisitionHttpBackend>) -> Self {
        Self { inner }
    }
}

impl TalentRequisitionHttpBackend for TalentPlanOnlyBackend {
    fn execute<'a>(
        &'a self,
        request: TalentRequisitionHttpRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        self.inner.execute(request)
    }

    fn plan_execute<'a>(
        &'a self,
        request: TalentRequisitionPlanRequest<'a>,
    ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
        Box::pin(async move {
            let resolved = crate::plan_execute::adapters_plan_execute::resolve_plan(
                &request.kind,
                &request.values,
                request.guard,
                request.write,
            )?;
            Ok(TalentRequisitionHttpResponse {
                data: serde_json::json!({"statements": [{"sql": resolved.sql, "values": resolved.binds, "guard": resolved.guard}]}),
                context: serde_json::json!({}),
            })
        })
    }
}

pub struct TalentRequisitionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn TalentRequisitionHttpBackend>,
}

struct TalentRequisitionHttpState {
    targets: BTreeMap<(String, String), TalentRequisitionHttpTarget>,
    plan_executors: BTreeMap<(String, String), Arc<dyn TalentPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "TALENT_REQUISITION_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_COMMAND_PLAN_UNAVAILABLE",
        "The Talent command plan execution is unavailable.",
    )
}
fn executed_data(executed: Value) -> Result<Value, BusinessError> {
    let object = executed.as_object().ok_or_else(plan_unavailable)?;
    let rows = object.get("rows");
    let affected = object.get("affected");
    if rows.is_some() == affected.is_some() {
        return Err(plan_unavailable());
    }
    if let Some(rows) = rows {
        let valid = rows.as_array().is_some_and(|items| {
            items.len() <= crate::plan_execute::adapters_plan_execute::MAX_ROWS
                && items.iter().all(Value::is_object)
        });
        if !valid {
            return Err(plan_unavailable());
        }
    }
    if let Some(affected) = affected
        && !(affected.is_i64() || affected.is_u64())
    {
        return Err(plan_unavailable());
    }
    Ok(executed)
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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
fn target<'a>(
    state: &'a TalentRequisitionHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TalentRequisitionHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}
async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this Talent requisition command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

fn build_router(
    targets: Vec<TalentRequisitionHttpTarget>,
    executors: Vec<((String, String), Arc<dyn TalentPlanExecutePort>)>,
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
    let mut plan_executors = BTreeMap::new();
    for (key, executor) in executors {
        if key.0.is_empty()
            || !valid_slug(&key.1)
            || !configured.contains_key(&key)
            || plan_executors.insert(key, executor).is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/talent/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/talent/requisitions",
            get(read_workspace).post(create_requisition),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/talent/requisitions/{requisition_id}",
            get(read_detail).post(change_requisition),
        )
        .with_state(Arc::new(TalentRequisitionHttpState {
            targets: configured,
            plan_executors,
        })))
}

pub fn talent_requisition_http_router(
    targets: Vec<TalentRequisitionHttpTarget>,
) -> Result<Router, BusinessError> {
    build_router(targets, Vec::new())
}

pub fn talent_requisition_http_router_with_plan_executors(
    targets: Vec<TalentRequisitionHttpTarget>,
    executors: Vec<((String, String), Arc<dyn TalentPlanExecutePort>)>,
) -> Result<Router, BusinessError> {
    build_router(targets, executors)
}

pub fn talent_requisition_http_router_for_holdings(
    targets: Vec<(TalentRequisitionHttpTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut executors: Vec<((String, String), Arc<dyn TalentPlanExecutePort>)> = Vec::new();
    let mut plain = Vec::new();
    for (target, pool) in targets {
        executors.push((
            (target.host.clone(), target.holding_slug.clone()),
            Arc::new(crate::plan_execute::adapters_plan_execute::PgTalentPlanExecutor::new(pool)),
        ));
        plain.push(target);
    }
    build_router(plain, executors)
}

/// One owner plan request. `kind` is an owner allow-listed discriminator;
/// `values` are positional arguments, never SQL text. `guard` selects the
/// assertion registry instead of the read registry; `write` selects the
/// write registry instead of both (the two discriminators are exclusive).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnerReadCommand {
    kind: String,
    values: Vec<Value>,
    #[serde(default)]
    guard: bool,
    #[serde(default)]
    write: bool,
}

async fn plan_read(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        ensure_no_query(&request)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let command: OwnerReadCommand = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let (sql, binds) = if command.write {
            if command.guard {
                return Err(malformed());
            }
            let statement = crate::native_talent_read_sql::adapters_native_talent_write_sql::write_statement(&command.kind)
                .ok_or_else(malformed)?;
            (statement.sql.to_owned(), statement.bind_count)
        } else if command.guard {
            match crate::native_talent_read_sql::adapters_native_talent_read_sql::guard_condition(&command.kind) {
                Some(guard) => (guard.condition.to_owned(), guard.bind_count),
                None => crate::native_talent_read_sql::adapters_native_talent_read_sql::witness_guard_condition(
                    &command.kind,
                )
                .ok_or_else(malformed)?,
            }
        } else {
            let statement = crate::native_talent_read_sql::adapters_native_talent_read_sql::read_statement(&command.kind)
                .ok_or_else(malformed)?;
            (statement.sql.to_owned(), statement.bind_count)
        };
        if command.values.len() != binds {
            return Err(malformed());
        }
        let executor_key = (target.host.clone(), target.holding_slug.clone());
        if let Some(executor) = state.plan_executors.get(&executor_key) {
            let executed = executor
                .execute_plan(TalentPlanExecuteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    kind: &command.kind,
                    values: &command.values,
                    sql: &sql,
                    guard: command.guard,
                    write: command.write,
                })
                .await?;
            return plan_response(sql, command.values, executed);
        }
        target
            .backend
            .plan_execute(TalentRequisitionPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: command.kind,
                values: command.values,
                sql,
                guard: command.guard,
                write: command.write,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_workspace(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Workspace,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_detail(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path((slug, requisition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&requisition_id) {
            return Err(requisition_not_found());
        }
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Detail { requisition_id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn create_requisition(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Create {
                    body,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn change_requisition(
    State(state): State<Arc<TalentRequisitionHttpState>>,
    Path((slug, requisition_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&requisition_id) {
            return Err(requisition_not_found());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        target
            .backend
            .execute(TalentRequisitionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TalentRequisitionHttpCommand::Change {
                    requisition_id,
                    body,
                    idempotency_key: key,
                },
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
    use serde_json::json;
    use std::sync::Mutex;

    type Seen = Arc<Mutex<Option<(String, Vec<Value>, String, bool, bool)>>>;

    struct Probe {
        seen: Seen,
    }

    impl TalentRequisitionHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            _request: TalentRequisitionHttpRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            Box::pin(async move { Err(malformed()) })
        }

        fn plan_execute<'a>(
            &'a self,
            request: TalentRequisitionPlanRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            *self.seen.lock().unwrap() = Some((
                request.kind,
                request.values,
                request.sql,
                request.guard,
                request.write,
            ));
            Box::pin(async move {
                Ok(TalentRequisitionHttpResponse {
                    data: json!({"rows": [{"id": "app-1"}]}),
                    context: json!({"holding": "acme"}),
                })
            })
        }
    }

    struct Noop;

    impl TalentRequisitionHttpBackend for Noop {
        fn execute<'a>(
            &'a self,
            _request: TalentRequisitionHttpRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            Box::pin(async move { Err(malformed()) })
        }
    }

    fn target(backend: Arc<dyn TalentRequisitionHttpBackend>) -> TalentRequisitionHttpTarget {
        TalentRequisitionHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    async fn serve_router(router: Router) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (port, server)
    }

    async fn http(port: u16, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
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
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(body: &str, host: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/talent/command-plan HTTP/1.1\r\n\
             Host: {host}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company-1\r\n\
             x-erpx-context-actor: user-1\r\n\
             x-erpx-context-assignment: assignment-1\r\n\
             x-erpx-context-role: role-1\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n\
             {body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn command_plan_executes_through_backend_with_full_payload() {
        let seen: Seen = Arc::new(Mutex::new(None));
        let probe = Probe { seen: seen.clone() };
        let router = talent_requisition_http_router(vec![target(Arc::new(probe))]).unwrap();
        let (port, server) = serve_router(router).await;
        let body = r#"{"kind":"talent_rd_offers","values":["app-1"]}"#;
        let (status, reply) = http(port, post(body, "acme.example.test")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(reply["data"]["rows"][0]["id"], "app-1");
        assert_eq!(reply["context"]["holding"], "acme");
        let recorded = seen.lock().unwrap().clone().expect("backend executed");
        assert_eq!(recorded.0, "talent_rd_offers");
        assert_eq!(recorded.1, vec![json!("app-1")]);
        assert_eq!(
            recorded.2, "SELECT * FROM talent_offers WHERE application_id=?"
        );
        assert!(!recorded.3 && !recorded.4);
    }

    #[tokio::test]
    async fn command_plan_guard_and_write_payloads_reach_the_backend() {
        let seen: Seen = Arc::new(Mutex::new(None));
        let probe = Probe { seen: seen.clone() };
        let router = talent_requisition_http_router(vec![target(Arc::new(probe))]).unwrap();
        let (port, server) = serve_router(router).await;
        let guard_body = r#"{"kind":"talent_gd_hire_not_consumed","values":["handoff-1"],"guard":true}"#;
        let (status, _) = http(port, post(guard_body, "acme.example.test")).await;
        assert_eq!(status, 200);
        let recorded = seen.lock().unwrap().clone().expect("guard executed");
        assert_eq!(recorded.0, "talent_gd_hire_not_consumed");
        assert!(recorded.2.starts_with("NOT EXISTS"));
        assert!(recorded.3 && !recorded.4);
        let write_body = r#"{"kind":"talent_write_attachment_version_candidate","values":[1,"cand-1",1],"write":true}"#;
        let (status, _) = http(port, post(write_body, "acme.example.test")).await;
        server.abort();
        assert_eq!(status, 200);
        let recorded = seen.lock().unwrap().clone().expect("write executed");
        assert_eq!(recorded.0, "talent_write_attachment_version_candidate");
        assert!(recorded.2.starts_with("UPDATE talent_candidates"));
        assert!(!recorded.3 && recorded.4);
    }

    #[tokio::test]
    async fn command_plan_rejects_before_execution_and_preserves_not_found() {
        let seen: Seen = Arc::new(Mutex::new(None));
        let probe = Probe { seen: seen.clone() };
        let router = talent_requisition_http_router(vec![target(Arc::new(probe))]).unwrap();
        let (port, server) = serve_router(router).await;
        for (body, host, want) in [
            (
                r#"{"kind":"SELECT * FROM talent_offers","values":[]}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_rd_offers","values":[]}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_gd_hire_not_consumed","values":["h"],"guard":true,"write":true}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
                "other.example.test",
                404,
            ),
        ] {
            let (status, _) = http(port, post(body, host)).await;
            assert_eq!(status, want, "{body} {host}");
        }
        server.abort();
        assert!(seen.lock().unwrap().is_none());
    }

    type ExecutorSeen =
        Arc<Mutex<Vec<(String, String, String, Vec<Value>, String, bool, bool)>>>;

    struct ExecutorProbe {
        seen: ExecutorSeen,
        result: Value,
        deny: bool,
    }

    impl TalentPlanExecutePort for ExecutorProbe {
        fn execute_plan<'a>(
            &'a self,
            request: TalentPlanExecuteRequest<'a>,
        ) -> TalentPlanExecuteFuture<'a> {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.kind.to_owned(),
                request.values.to_vec(),
                request.sql.to_owned(),
                request.guard,
                request.write,
            ));
            let result = if request.write {
                json!({"affected": 1})
            } else {
                self.result.clone()
            };
            let deny = self.deny;
            Box::pin(async move {
                if deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(result)
            })
        }
    }

    fn executor_router(
        result: Value,
        deny: bool,
    ) -> (Router, ExecutorSeen) {
        let seen: ExecutorSeen = Arc::new(Mutex::new(Vec::new()));
        let executor = ExecutorProbe {
            seen: seen.clone(),
            result,
            deny,
        };
        let router = talent_requisition_http_router_with_plan_executors(
            vec![target(Arc::new(Noop))],
            vec![(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                Arc::new(executor),
            )],
        )
        .unwrap();
        (router, seen)
    }

    #[tokio::test]
    async fn plan_executor_executes_read_with_full_payload() {
        let (router, seen) =
            executor_router(json!({"rows": [{"id": "app-1"}]}), false);
        let (port, server) = serve_router(router).await;
        let body = r#"{"kind":"talent_rd_offers","values":["app-1"]}"#;
        let (status, reply) = http(port, post(body, "acme.example.test")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(reply["data"]["rows"][0]["id"], "app-1");
        assert_eq!(
            reply["data"]["statements"][0]["sql"],
            "SELECT * FROM talent_offers WHERE application_id=?"
        );
        assert_eq!(reply["data"]["statements"][0]["values"], json!(["app-1"]));
        let recorded = seen.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "acme.example.test");
        assert_eq!(recorded[0].1, "acme");
        assert_eq!(recorded[0].2, "talent_rd_offers");
        assert_eq!(recorded[0].3, vec![json!("app-1")]);
        assert_eq!(
            recorded[0].4, "SELECT * FROM talent_offers WHERE application_id=?"
        );
        assert!(!recorded[0].5 && !recorded[0].6);
    }

    #[tokio::test]
    async fn plan_executor_executes_guard_witness_lock_and_write_payloads() {
        let (router, seen) = executor_router(
            json!({"rows": [{"allowed": true}]}),
            false,
        );
        let (port, server) = serve_router(router).await;
        for (body, want_write) in [
            (
                r#"{"kind":"talent_gd_hire_not_consumed","values":["handoff-1"],"guard":true}"#,
                false,
            ),
            (
                r#"{"kind":"talent_gd_candidate_source_image","values":["cand-1","company-1","witness"],"guard":true}"#,
                false,
            ),
            (
                r#"{"kind":"talent_rd_owner_source_locks","values":[]}"#,
                false,
            ),
            (
                r#"{"kind":"talent_write_attachment_version_candidate","values":[1,"cand-1",1],"write":true}"#,
                true,
            ),
            (
                r#"{"kind":"talent_write_hire_consumption_receipt","values":["r1","h1","co1","p1","e1","c1",1,1,"digest","purpose","actor-1","cmd-1",1],"write":true}"#,
                true,
            ),
        ] {
            let (status, reply) = http(port, post(body, "acme.example.test")).await;
            assert_eq!(status, 200, "{body}: {reply}");
            if want_write {
                assert_eq!(reply["data"]["affected"], 1, "{body}");
            } else {
                assert!(reply["data"]["rows"].is_array(), "{body}: {reply}");
            }
            assert_eq!(
                reply["data"]["statements"][0]["values"].as_array().map(|v| v.len()),
                seen.lock()
                    .unwrap()
                    .last()
                    .map(|entry| entry.3.len()),
                "{body}"
            );
        }
        server.abort();
        let recorded = seen.lock().unwrap();
        assert_eq!(recorded.len(), 5);
        assert!(recorded[0].4.starts_with("NOT EXISTS") && recorded[0].5);
        assert!(
            recorded[1].4.starts_with("(SELECT ")
                && recorded[1].4.ends_with(")=?")
                && recorded[1].5
                && recorded[1].3.len() == 3
        );
        assert!(recorded[2].4.starts_with("LOCK TABLE") && !recorded[2].5 && !recorded[2].6);
        assert!(
            recorded[3].4.starts_with("UPDATE talent_candidates")
                && recorded[3].6
                && !recorded[3].5
        );
        assert!(
            recorded[4].4.starts_with("INSERT INTO talent_hire_consumption_receipts")
                && recorded[4].6
                && recorded[4].3.len() == 13
        );
    }

    #[tokio::test]
    async fn plan_executor_rejects_before_execution_and_preserves_not_found() {
        let (router, seen) =
            executor_router(json!({"rows": [{"id": "app-1"}]}), false);
        let (port, server) = serve_router(router).await;
        for (body, host, want) in [
            (
                r#"{"kind":"SELECT * FROM talent_offers","values":[]}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_rd_offers","values":[]}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_gd_hire_not_consumed","values":["h"],"guard":true,"write":true}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_write_attachment_version_offer","values":[1,"offer-1"],"write":true}"#,
                "acme.example.test",
                422,
            ),
            (
                r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
                "other.example.test",
                404,
            ),
        ] {
            let (status, _) = http(port, post(body, host)).await;
            assert_eq!(status, want, "{body} {host}");
        }
        server.abort();
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_executor_denial_and_invalid_shapes_fail_closed() {
        let body = r#"{"kind":"talent_rd_offers","values":["app-1"]}"#;
        let (router, seen) = executor_router(json!({"rows": []}), true);
        let (port, server) = serve_router(router).await;
        let (status, reply) = http(port, post(body, "acme.example.test")).await;
        assert_eq!(status, 403);
        assert_eq!(reply["error"]["code"], "PLAN_DENIED");
        assert!(reply["data"].get("rows").is_none());
        server.abort();
        assert_eq!(seen.lock().unwrap().len(), 1);
        for result in [
            json!({"rows": [1, 2]}),
            json!({"rows": [], "affected": 1}),
            json!({}),
            json!({"affected": "one"}),
            json!({"affected": 1.5}),
            json!({"rows": vec![json!({"id": 1}); crate::plan_execute::adapters_plan_execute::MAX_ROWS + 1]}),
        ] {
            let (router, _) = executor_router(result.clone(), false);
            let (port, server) = serve_router(router).await;
            let (status, reply) = http(port, post(body, "acme.example.test")).await;
            server.abort();
            assert_eq!(status, 503, "{result}");
            assert_eq!(reply["error"]["code"], "TALENT_COMMAND_PLAN_UNAVAILABLE");
        }
    }

    #[tokio::test]
    async fn plan_executor_configuration_is_exact_and_pool_router_builds() {
        let executor: Arc<dyn TalentPlanExecutePort> = Arc::new(ExecutorProbe {
            seen: Arc::new(Mutex::new(Vec::new())),
            result: json!({"rows": []}),
            deny: false,
        });
        assert!(talent_requisition_http_router_with_plan_executors(
            vec![target(Arc::new(Noop))],
            vec![(
                ("other.example.test".to_owned(), "acme".to_owned()),
                executor.clone(),
            )],
        )
        .is_err());
        assert!(talent_requisition_http_router_with_plan_executors(
            vec![target(Arc::new(Noop))],
            vec![
                (
                    ("acme.example.test".to_owned(), "acme".to_owned()),
                    executor.clone(),
                ),
                (
                    ("acme.example.test".to_owned(), "acme".to_owned()),
                    executor,
                ),
            ],
        )
        .is_err());
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                "postgres://erpx:erpx@127.0.0.1:1/erpx",
            )
            .unwrap();
        let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            Default::default(),
        )
        .unwrap();
        assert!(talent_requisition_http_router_for_holdings(vec![(
            target(Arc::new(Noop)),
            pool.clone(),
        )])
        .is_ok());
        assert!(talent_requisition_http_router_for_holdings(vec![
            (target(Arc::new(Noop)), pool.clone()),
            (target(Arc::new(Noop)), pool),
        ])
        .is_err());
    }

    #[tokio::test]
    async fn command_plan_without_executor_fails_closed_unavailable() {
        let router = talent_requisition_http_router(vec![target(Arc::new(Noop))]).unwrap();
        let (port, server) = serve_router(router).await;
        let body = r#"{"kind":"talent_rd_offers","values":["app-1"]}"#;
        let (status, reply) = http(port, post(body, "acme.example.test")).await;
        let (missing_status, _) = http(port, post(body, "other.example.test")).await;
        server.abort();
        assert_eq!(status, 503);
        assert_eq!(reply["error"]["code"], "TALENT_COMMAND_PLAN_UNAVAILABLE");
        assert_eq!(missing_status, 404);
    }

    fn lazy_pool() -> DatabasePool {
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                "postgres://erpx:erpx@127.0.0.1:1/erpx",
            )
            .unwrap();
        erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            Default::default(),
        )
        .unwrap()
    }

    fn plan_request(
        kind: &str,
        values: Vec<Value>,
        guard: bool,
        write: bool,
    ) -> TalentRequisitionPlanRequest<'static> {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-actor", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-role", "role-1"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(value),
            );
        }
        TalentRequisitionPlanRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: Box::leak(Box::new(headers)),
            kind: kind.to_owned(),
            values,
            sql: "SELECT forged".to_owned(),
            guard,
            write,
        }
    }

    #[test]
    fn plan_response_merges_exactly_one_execution_shape() {
        let rows = plan_response(
            "SELECT * FROM talent_offers WHERE application_id=?".to_owned(),
            vec![json!("app-1")],
            json!({"rows": [{"id": "offer-1"}]}),
        )
        .unwrap()
        .value();
        assert_eq!(rows["data"]["statements"][0]["sql"], "SELECT * FROM talent_offers WHERE application_id=?");
        assert_eq!(rows["data"]["statements"][0]["values"], json!(["app-1"]));
        assert_eq!(rows["data"]["rows"], json!([{"id": "offer-1"}]));
        assert!(rows["context"].as_object().is_some_and(|context| context.is_empty()));
        let affected = plan_response(
            "UPDATE talent_offers SET version=version+1".to_owned(),
            vec![json!(1)],
            json!({"affected": 1}),
        )
        .unwrap()
        .value();
        assert_eq!(affected["data"]["affected"], json!(1));
        for executed in [
            json!({"rows": [], "affected": 0}),
            json!({}),
            json!({"rows": [1]}),
            json!({"affected": "one"}),
            json!([{"rows": []}]),
        ] {
            let error = plan_response("SELECT 1".to_owned(), vec![], executed.clone())
                .err()
                .unwrap_or_else(|| panic!("{executed} must fail closed"));
            assert_eq!(error.code, "TALENT_COMMAND_PLAN_UNAVAILABLE", "{executed}");
        }
    }

    #[tokio::test]
    async fn pg_plan_backend_forwards_execute_to_the_inner_backend() {
        struct Recording {
            seen: Arc<Mutex<Vec<String>>>,
        }
        impl TalentRequisitionHttpBackend for Recording {
            fn execute<'a>(
                &'a self,
                _request: TalentRequisitionHttpRequest<'a>,
            ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
                self.seen.lock().unwrap().push("execute".to_owned());
                Box::pin(async move {
                    Ok(TalentRequisitionHttpResponse {
                        data: json!({"requisitions": []}),
                        context: json!({"holding": "acme"}),
                    })
                })
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = PgTalentPlanBackend::new(
            lazy_pool(),
            Recording {
                seen: Arc::clone(&seen),
            },
        );
        let headers = HeaderMap::new();
        let reply = backend
            .execute(TalentRequisitionHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                command: TalentRequisitionHttpCommand::Workspace,
            })
            .await
            .unwrap();
        assert_eq!(reply.data, json!({"requisitions": []}));
        assert_eq!(*seen.lock().unwrap(), vec!["execute".to_owned()]);
    }

    #[tokio::test]
    async fn pg_plan_backend_re_resolves_kind_before_any_sql() {
        let backend = PgTalentPlanBackend::new(lazy_pool(), Noop);
        for (kind, values, guard, write) in [
            ("SELECT * FROM talent_offers", vec![json!("app-1")], false, false),
            ("talent_rd_offers_missing", vec![json!("app-1")], false, false),
            ("talent_rd_offers", vec![], false, false),
            ("talent_rd_offers", vec![json!("a"), json!("b")], false, false),
            (
                "talent_write_attachment_version_offer",
                vec![json!(1), json!("offer-1"), json!(1)],
                true,
                true,
            ),
            ("talent_gd_hire_source", vec![json!("handoff-1")], true, false),
        ] {
            let error = backend
                .plan_execute(plan_request(kind, values, guard, write))
                .await
                .expect_err("forged plan must fail closed before execution");
            assert_eq!(error.code, "TALENT_REQUISITION_INVALID", "{kind}");
        }
    }

    #[tokio::test]
    async fn pg_plan_backend_registered_kind_fails_closed_without_a_database() {
        let backend = PgTalentPlanBackend::new(lazy_pool(), Noop);
        let error = backend
            .plan_execute(plan_request(
                "talent_rd_offers",
                vec![json!("app-1")],
                false,
                false,
            ))
            .await
            .expect_err("unreachable pool must fail closed");
        assert_eq!(error.code, "TALENT_COMMAND_PLAN_UNAVAILABLE");
    }

    #[tokio::test]
    async fn pg_plan_backend_serves_command_plan_through_the_plain_router() {
        let backend: Arc<dyn TalentRequisitionHttpBackend> =
            Arc::new(PgTalentPlanBackend::new(lazy_pool(), Noop));
        let router = talent_requisition_http_router(vec![target(backend)]).unwrap();
        let (port, server) = serve_router(router).await;
        let forged = http(
            port,
            post(
                r#"{"kind":"talent_rd_offers_missing","values":["app-1"]}"#,
                "acme.example.test",
            ),
        )
        .await;
        let registered = http(
            port,
            post(
                r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
                "acme.example.test",
            ),
        )
        .await;
        server.abort();
        assert_eq!(forged.0, 422);
        assert_eq!(forged.1["error"]["code"], "TALENT_REQUISITION_INVALID");
        assert_eq!(registered.0, 503);
        assert_eq!(
            registered.1["error"]["code"],
            "TALENT_COMMAND_PLAN_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn plan_only_backend_forwards_execute_and_plans_without_headers() {
        struct Echo;
        impl TalentRequisitionHttpBackend for Echo {
            fn execute<'a>(
                &'a self,
                _request: TalentRequisitionHttpRequest<'a>,
            ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
                Box::pin(async move {
                    Ok(TalentRequisitionHttpResponse {
                        data: json!({"requisitions": []}),
                        context: json!({"holding": "acme"}),
                    })
                })
            }
        }
        let backend = TalentPlanOnlyBackend::new(Arc::new(Echo));
        let headers = HeaderMap::new();
        let reply = backend
            .execute(TalentRequisitionHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                command: TalentRequisitionHttpCommand::Workspace,
            })
            .await
            .unwrap();
        assert_eq!(reply.data, json!({"requisitions": []}));
        let planned = backend
            .plan_execute(TalentRequisitionPlanRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: "talent_write_attachment_version_candidate".to_owned(),
                values: vec![json!(1), json!("cand-1"), json!(1)],
                sql: "SELECT forged".to_owned(),
                guard: false,
                write: true,
            })
            .await
            .unwrap();
        let statement = &planned.value()["data"]["statements"][0];
        assert!(statement["sql"].as_str().unwrap().starts_with("UPDATE talent_candidates"));
        assert_eq!(statement["values"], json!([1, "cand-1", 1]));
        for (kind, values, guard, write) in [
            ("SELECT * FROM talent_offers", vec![json!("app-1")], false, false),
            ("talent_rd_offers_missing", vec![json!("app-1")], false, false),
            ("talent_rd_offers", vec![], false, false),
            ("talent_gd_hire_source", vec![json!("handoff-1")], true, true),
        ] {
            let error = backend
                .plan_execute(plan_request(kind, values, guard, write))
                .await
                .expect_err("forged plan must fail closed before planning");
            assert_eq!(error.code, "TALENT_REQUISITION_INVALID", "{kind}");
        }
    }

    #[tokio::test]
    async fn plan_only_backend_serves_command_plan_through_the_plain_router() {
        let backend: Arc<dyn TalentRequisitionHttpBackend> =
            Arc::new(TalentPlanOnlyBackend::new(Arc::new(Noop)));
        let router = talent_requisition_http_router(vec![target(backend)]).unwrap();
        let (port, server) = serve_router(router).await;
        for (body, sql_prefix) in [
            (
                r#"{"kind":"talent_rd_offers","values":["app-1"]}"#,
                "SELECT * FROM talent_offers WHERE application_id=?",
            ),
            (
                r#"{"kind":"talent_gd_hire_not_consumed","values":["handoff-1"],"guard":true}"#,
                "NOT EXISTS",
            ),
            (
                r#"{"kind":"talent_gd_candidate_source_image","values":["cand-1","company-1","witness"],"guard":true}"#,
                "(SELECT ",
            ),
            (
                r#"{"kind":"talent_write_attachment_version_candidate","values":[1,"cand-1",1],"write":true}"#,
                "UPDATE talent_candidates",
            ),
        ] {
            let (status, reply) = http(port, post(body, "acme.example.test")).await;
            assert_eq!(status, 200, "{body}: {reply}");
            let statement = &reply["data"]["statements"][0];
            assert!(statement["sql"].as_str().unwrap().starts_with(sql_prefix), "{body}: {statement}");
            assert!(reply["data"].get("rows").is_none(), "{body}");
            assert!(reply["data"].get("affected").is_none(), "{body}");
            assert!(reply["context"].as_object().is_some_and(|c| c.is_empty()), "{body}");
        }
        let (status, reply) = http(
            port,
            post(r#"{"kind":"bogus-kind-596","values":[]}"#, "acme.example.test"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "TALENT_REQUISITION_INVALID");
        let (status, _) = http(
            port,
            post(r#"{"kind":"talent_rd_offers","values":["app-1"]}"#, "other.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
    }
}
