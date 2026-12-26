//! Native Operations HTTP ingress for the queue reads and Operations summary.
//!
//! Transport facts only: registered Host/Holding target, optional record id,
//! bounded response and business-error mapping. Normal Account session
//! resolution, selected Company/branch/department scope, Records source
//! visibility, People labels and the serializable owner unit remain
//! composition responsibilities behind [`OperationsHttpBackend`].
use crate::domain::operations_commands::{
    ChangeExceptionCommand, DraftPolicyCommand, OpenExceptionCommand, ReviewPolicyCommand,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 2 * 1024;
const BODY_LIMIT: usize = 64 * 1024;
/// Read-plan bodies may carry a validated purchase fragment (the largest
/// censused fragment is ~132 KB) alongside the binds.
const PLAN_READ_BODY_LIMIT: usize = 256 * 1024;

pub type OperationsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum OperationsHttpReadKind {
    Workspace,
    Detail(String),
}

pub struct OperationsHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: OperationsHttpReadKind,
}

#[derive(Clone, Debug)]
pub enum OperationsHttpCommand {
    OpenException(OpenExceptionCommand),
    ChangeException(ChangeExceptionCommand),
    DraftPolicy(DraftPolicyCommand),
    ReviewPolicy(ReviewPolicyCommand),
}

impl OperationsHttpCommand {
    /// Stored-record id for update commands; `None` for creates.
    pub fn record_id(&self) -> Option<&str> {
        match self {
            OperationsHttpCommand::OpenException(_) | OperationsHttpCommand::DraftPolicy(_) => None,
            OperationsHttpCommand::ChangeException(input) => Some(&input.id),
            OperationsHttpCommand::ReviewPolicy(input) => Some(&input.id),
        }
    }

    /// Create-path Field-branch candidate, mirroring the retained TS
    /// route: an exception opening on a `field_service_order` source,
    /// or a policy draft whose source kinds include it. Update
    /// commands route by stored record through the owner
    /// `field_*_is_native` reads instead.
    pub fn field_create_candidate(&self) -> bool {
        use erpx_platform_shared_server::public::record_source_contract::SourceKind;
        match self {
            OperationsHttpCommand::OpenException(input) => {
                input.source.kind == SourceKind::FieldServiceOrder
            }
            OperationsHttpCommand::DraftPolicy(input) => input
                .source_kinds.contains(&SourceKind::FieldServiceOrder),
            OperationsHttpCommand::ChangeException(_)
            | OperationsHttpCommand::ReviewPolicy(_) => false,
        }
    }
}

pub struct OperationsHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: CommandKey,
    pub command: OperationsHttpCommand,
}

#[derive(Clone, Debug)]
pub struct OperationsHttpResponse {
    /// Owner read data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl OperationsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or source visibility.
pub trait OperationsHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: OperationsHttpReadRequest<'a>,
    ) -> OperationsHttpFuture<'a, OperationsHttpResponse>;
    fn command<'a>(
        &'a self,
        request: OperationsHttpCommandRequest<'a>,
    ) -> OperationsHttpFuture<'a, OperationsHttpResponse>;
}

pub type OperationsPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct OperationsPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [serde_json::Value],
    pub runtime_predicate: Option<&'a str>,
    pub runtime_prefix: Option<&'a str>,
    pub runtime_scheduled: Option<&'a str>,
}

pub trait OperationsPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: OperationsPlanExecuteRequest<'a>,
    ) -> OperationsPlanExecuteFuture<'a>;
}

pub struct OperationsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn OperationsHttpBackend>,
}

struct OperationsHttpState {
    targets: BTreeMap<(String, String), OperationsHttpTarget>,
    plan_executors: BTreeMap<(String, String), Arc<dyn OperationsPlanExecutePort>>,
}

fn with_executed(
    mut data: serde_json::Value,
    executed: serde_json::Value,
) -> Result<serde_json::Value, BusinessError> {
    let serde_json::Value::Object(values) = executed else {
        return Err(crate::adapters::operations_plan_execute::unavailable());
    };
    if values.is_empty()
        || !values
            .keys()
            .all(|key| key == "rows" || key == "affected")
    {
        return Err(crate::adapters::operations_plan_execute::unavailable());
    }
    if let Some(rows) = values.get("rows") {
        let valid = rows.as_array().is_some_and(|items| {
            items.len() <= crate::adapters::operations_plan_execute::MAX_ROWS
                && items.iter().all(serde_json::Value::is_object)
        });
        if !valid {
            return Err(crate::adapters::operations_plan_execute::unavailable());
        }
    }
    if let Some(affected) = values.get("affected") {
        if !affected.is_number() {
            return Err(crate::adapters::operations_plan_execute::unavailable());
        }
    }
    if let serde_json::Value::Object(object) = &mut data {
        object.extend(values);
    }
    Ok(data)
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_REQUEST_INVALID",
        "Use one Operations queue read.",
    )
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
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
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
fn target<'a>(
    state: &'a OperationsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a OperationsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn query_id(request: &Request) -> Result<Option<String>, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Ok(None);
    };
    if query.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut id = None;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == "id" {
            if id.is_some() {
                return Err(malformed());
            }
            let decoded = percent_decode(value)?;
            id = Some(RecordId::new(decoded)?.as_str().to_owned());
        }
    }
    Ok(id)
}
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}
fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

pub fn operations_router(targets: Vec<OperationsHttpTarget>) -> Result<Router, BusinessError> {
    operations_router_with_plan_executor(targets, Vec::new())
}

pub fn operations_router_with_plan_executor(
    targets: Vec<OperationsHttpTarget>,
    plan_executors: Vec<((String, String), Arc<dyn OperationsPlanExecutePort>)>,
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
                "OPERATIONS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    let mut executors = BTreeMap::new();
    for ((host, holding_slug), executor) in plan_executors {
        if host.is_empty()
            || holding_slug.is_empty()
            || !configured.contains_key(&(host.clone(), holding_slug.clone()))
            || executors.insert((host, holding_slug), executor).is_some()
        {
            return Err(BusinessError::invalid(
                "OPERATIONS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/operations",
            get(read_operations).post(command_operations),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/operations/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(OperationsHttpState {
            targets: configured,
            plan_executors: executors,
        })))
}

fn command_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
fn command_origin(target: &OperationsHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}
fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .ok_or_else(|| command_error("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))?;
    CommandKey::new(key)
}
fn command_content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    if !unique_header(headers, header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(command_error(
            "OPERATIONS_REQUEST_INVALID",
            "Use a JSON Operations command body.",
        ));
    }
    Ok(())
}
async fn command_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| command_error("BODY_TOO_LARGE", "Use a smaller Operations request."))?;
    if bytes.is_empty() {
        return Err(command_error(
            "OPERATIONS_REQUEST_INVALID",
            "Use a JSON Operations command body.",
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| {
        command_error(
            "OPERATIONS_REQUEST_INVALID",
            "Use a valid JSON Operations command body.",
        )
    })?;
    if !value.is_object() {
        return Err(command_error(
            "OPERATIONS_REQUEST_INVALID",
            "Use a JSON Operations command object.",
        ));
    }
    Ok(value)
}
fn decode_command(mut value: serde_json::Value) -> Result<OperationsHttpCommand, BusinessError> {
    let object = value.as_object_mut().ok_or_else(|| {
        command_error(
            "OPERATIONS_REQUEST_INVALID",
            "Use a JSON Operations command object.",
        )
    })?;
    let entity = object
        .remove("entity")
        .and_then(|value| value.as_str().map(str::to_owned))
        .ok_or_else(|| {
            command_error(
                "OPERATIONS_ENTITY_REQUIRED",
                "Choose a policy or exception command.",
            )
        })?;
    let id = object
        .get("id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let value = serde_json::Value::Object(object.clone());
    match (entity.as_str(), id) {
        ("exception", None) => serde_json::from_value::<OpenExceptionCommand>(value)
            .map(OperationsHttpCommand::OpenException)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the exception opening request.",
                )
            }),
        ("exception", Some(_)) => serde_json::from_value::<ChangeExceptionCommand>(value)
            .map(OperationsHttpCommand::ChangeException)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the exception decision request.",
                )
            }),
        ("policy", None) => serde_json::from_value::<DraftPolicyCommand>(value)
            .map(OperationsHttpCommand::DraftPolicy)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the queue policy draft request.",
                )
            }),
        ("policy", Some(_)) => serde_json::from_value::<ReviewPolicyCommand>(value)
            .map(OperationsHttpCommand::ReviewPolicy)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the queue policy decision request.",
                )
            }),
        _ => Err(command_error(
            "OPERATIONS_ENTITY_REQUIRED",
            "Choose a policy or exception command.",
        )),
    }
}

async fn command_operations(
    State(state): State<Arc<OperationsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if request.uri().query().is_some_and(|query| !query.is_empty()) {
            return Err(command_error(
                "OPERATIONS_REQUEST_INVALID",
                "Use one Operations command path.",
            ));
        }
        command_origin(target, request.headers())?;
        let key = command_key(request.headers())?;
        command_content_type(request.headers())?;
        let headers = request.headers().clone();
        let body = command_body(request).await?;
        let command = decode_command(body)?;
        target
            .backend
            .command(OperationsHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn plan_read(
    State(state): State<Arc<OperationsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let t = target(&state, request.headers(), &slug)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        if !unique_header(&headers, header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), PLAN_READ_BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let object = value.as_object().ok_or_else(malformed)?;
        let kind = object
            .get("kind")
            .and_then(|value| value.as_str())
            .ok_or_else(malformed)?;
        let values = object
            .get("values")
            .and_then(|value| value.as_array())
            .cloned()
            .ok_or_else(malformed)?;
        let runtime_predicate = match object.get("runtimePredicate") {
            None => None,
            Some(value) => Some(value.as_str().ok_or_else(malformed)?),
        };
        let runtime_prefix = match object.get("runtimePrefix") {
            None => None,
            Some(value) => Some(value.as_str().ok_or_else(malformed)?),
        };
        let runtime_scheduled = match object.get("runtimeScheduled") {
            None => None,
            Some(value) => Some(value.as_str().ok_or_else(malformed)?),
        };
        let (sql, values) = crate::adapters::native_operations_read_exec::resolve_read(
            kind,
            &values,
            runtime_predicate,
            runtime_prefix,
            runtime_scheduled,
        )
        .ok_or_else(malformed)?;
        let executor = state
            .plan_executors
            .get(&(t.host.clone(), t.holding_slug.clone()));
        let executed = match executor {
            Some(executor)
                if crate::adapters::native_operations_read_exec::is_executable(&sql) =>
            {
                Some(
                    executor
                        .execute_plan(OperationsPlanExecuteRequest {
                            host: &t.host,
                            holding_slug: &t.holding_slug,
                            headers: &headers,
                            kind,
                            values: &values,
                            runtime_predicate,
                            runtime_prefix,
                            runtime_scheduled,
                        })
                        .await?,
                )
            }
            _ => None,
        };
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        if let Some(executed) = executed {
            data = with_executed(data, executed)?;
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn read_operations(
    State(state): State<Arc<OperationsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let kind = match query_id(&request)? {
            Some(id) => OperationsHttpReadKind::Detail(id),
            None => OperationsHttpReadKind::Workspace,
        };
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(OperationsHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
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
    use serde_json::json;
    use std::sync::Mutex;

    struct ProbeBackend;

    impl OperationsHttpBackend for ProbeBackend {
        fn read<'a>(
            &'a self,
            _request: OperationsHttpReadRequest<'a>,
        ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
            Box::pin(async move {
                Ok(OperationsHttpResponse {
                    data: json!({}),
                    context: json!({}),
                })
            })
        }

        fn command<'a>(
            &'a self,
            _request: OperationsHttpCommandRequest<'a>,
        ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
            Box::pin(async move {
                Ok(OperationsHttpResponse {
                    data: json!({}),
                    context: json!({}),
                })
            })
        }
    }

    struct ProbeExecutor {
        seen: Arc<Mutex<Vec<String>>>,
        result: serde_json::Value,
        deny: bool,
    }

    impl OperationsPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: OperationsPlanExecuteRequest<'a>,
        ) -> OperationsPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap_or_default(),
                    request.runtime_predicate.unwrap_or("-"),
                    request.runtime_prefix.unwrap_or("-"),
                    request.runtime_scheduled.unwrap_or("-"),
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(self.result.clone())
            })
        }
    }

    fn plan_state(
        plan_executor: Option<Arc<dyn OperationsPlanExecutePort>>,
    ) -> Arc<OperationsHttpState> {
        let mut targets = BTreeMap::new();
        targets.insert(
            (
                "acme.example.test".to_owned(),
                "acme".to_owned(),
            ),
            OperationsHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend),
            },
        );
        let mut plan_executors = BTreeMap::new();
        if let Some(executor) = plan_executor {
            plan_executors.insert(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                executor,
            );
        }
        Arc::new(OperationsHttpState {
            targets,
            plan_executors,
        })
    }

    fn make_executor(
        result: serde_json::Value,
        deny: bool,
    ) -> (
        Arc<dyn OperationsPlanExecutePort>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            Arc::new(ProbeExecutor {
                seen: seen.clone(),
                result,
                deny,
            }),
            seen,
        )
    }

    fn post_plan(uri: &str, host: &str, body: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    async fn planned_with(
        state: Arc<OperationsHttpState>,
        slug: &str,
        request: Request,
    ) -> (u16, serde_json::Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn plan_uri() -> &'static str {
        "/api/v1/holdings/acme/operations/command-plan"
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let (executor, seen) = make_executor(json!({"rows": [{"state": "open"}]}), false);
        let state = plan_state(Some(executor));
        let body = json!({
            "kind": "operations_rd_app_upload_task_state",
            "values": ["task-1", "company-1"],
        })
        .to_string();
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["state"], "open");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT state FROM staff_tasks WHERE id=? AND company_id=?"
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!(["task-1", "company-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|operations_rd_app_upload_task_state|[\"task-1\",\"company-1\"]|-|-|-"]
        );
    }

    #[tokio::test]
    async fn executed_fragment_read_carries_runtime_predicate() {
        let (executor, seen) = make_executor(json!({"rows": []}), false);
        let state = plan_state(Some(executor));
        let mut values = (0..10)
            .map(|index| json!(format!("value-{index}")))
            .collect::<Vec<_>>();
        values.push(json!("company-1"));
        let body = json!({
            "kind": "operations_rd_staff_task_read_row_frag",
            "values": values,
            "runtimePredicate": "t.company_id=?",
        })
        .to_string();
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"], json!([]));
        assert!(payload["data"]["statements"][0]["sql"]
            .as_str()
            .is_some_and(|sql| sql.contains("t.company_id=?")));
        let recorded = seen.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].contains("|t.company_id=?|-|-"), "{}", recorded[0]);
    }

    #[tokio::test]
    async fn correlated_fragments_unknown_kinds_and_wrong_arity_never_execute() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let state = plan_state(Some(executor));
        let correlated = json!({
            "kind": "operations_rd_beta_management_task_file_owner",
            "values": [],
        })
        .to_string();
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan(plan_uri(), "acme.example.test", &correlated),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some());
        assert!(payload["data"].get("rows").is_none());
        for body in [
            json!({"kind": "operations_rd_unknown", "values": []}).to_string(),
            json!({"kind": "operations_rd_app_upload_task_state", "values": ["only"]}).to_string(),
            json!({"kind": "SELECT * FROM staff_tasks", "values": ["x"]}).to_string(),
        ] {
            let (status, _) = planned_with(
                state.clone(),
                "acme",
                post_plan(plan_uri(), "acme.example.test", &body),
            )
            .await;
            assert_eq!(status, 422, "{body}");
        }
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post_plan(
                "/api/v1/holdings/acme/operations/command-plan?x=1",
                "acme.example.test",
                &correlated,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let state = plan_state(Some(executor));
        let body = json!({
            "kind": "operations_rd_app_upload_task_state",
            "values": ["task-1", "company-1"],
        })
        .to_string();
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post_plan(plan_uri(), "attacker.example.test", &body),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(
            state.clone(),
            "unknown",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 404);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = json!({
            "kind": "operations_rd_app_upload_task_state",
            "values": ["task-1", "company-1"],
        })
        .to_string();
        let (executor, seen) = make_executor(json!({"rows": [{"state": "open"}]}), true);
        let state = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, _) = make_executor(json!({"rows": [1, 2]}), false);
        let state = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "OPERATIONS_PLAN_EXECUTE_UNAVAILABLE");
        let oversized = serde_json::Value::Array(
            vec![json!({"id": 1}); crate::adapters::operations_plan_execute::MAX_ROWS + 1],
        );
        let (executor, _) = make_executor(json!({"rows": oversized}), false);
        let state = plan_state(Some(executor));
        let (status, _) = planned_with(
            state,
            "acme",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 503);
        for forged in [
            json!({"statements": [{"sql": "SELECT 1", "values": []}]}),
            json!({}),
            json!({"rows": [{"id": 1}], "statements": []}),
            json!({"affected": "1"}),
        ] {
            let (executor, _) = make_executor(forged, false);
            let state = plan_state(Some(executor));
            let (status, payload) = planned_with(
                state,
                "acme",
                post_plan(plan_uri(), "acme.example.test", &body),
            )
            .await;
            assert_eq!(status, 503, "{payload}");
            assert_eq!(payload["error"]["code"], "OPERATIONS_PLAN_EXECUTE_UNAVAILABLE");
        }
    }

    #[tokio::test]
    async fn without_executor_plan_payload_stays_planned() {
        let state = plan_state(None);
        let body = json!({
            "kind": "operations_rd_app_upload_task_state",
            "values": ["task-1", "company-1"],
        })
        .to_string();
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan(plan_uri(), "acme.example.test", &body),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some());
        assert!(payload["data"].get("rows").is_none());
    }

    #[test]
    fn plan_executor_keys_must_match_registered_targets() {
        fn target() -> OperationsHttpTarget {
            OperationsHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend),
            }
        }
        let key = || ("acme.example.test".to_owned(), "acme".to_owned());
        let (executor, _) = make_executor(json!({"rows": []}), false);
        assert!(
            operations_router_with_plan_executor(vec![target()], vec![(key(), executor.clone())])
                .is_ok()
        );
        assert!(
            operations_router_with_plan_executor(
                vec![target()],
                vec![(
                    ("other.example.test".to_owned(), "acme".to_owned()),
                    executor.clone(),
                )],
            )
            .is_err()
        );
        assert!(
            operations_router_with_plan_executor(
                vec![target()],
                vec![(key(), executor.clone()), (key(), executor)],
            )
            .is_err()
        );
    }
}

