//! Native HTTP ingress for Maintenance work orders and preventive plans.
//!
//! Transport facts only: registered Host/Holding target, browser origin,
//! idempotency, bounded JSON and business-error mapping. Normal Account session
//! resolution, current Company/branch/department scope, Commercial admission and
//! the serializable owner command unit remain composition responsibilities.
use crate::application::work_commands::{
    MaintenanceCommandInputJson, MaintenanceWorkCommand, NormalizedMaintenanceChange,
    NormalizedMaintenanceCreate,
};
use crate::adapters::native_read_sql;
use crate::adapters::work_wire::{
    normalize_maintenance_change, normalize_maintenance_create,
    normalize_maintenance_preventive_action, normalize_preventive_plan_save,
};
use crate::adapters::plan_execute::{MaintenancePlanAccess, PgMaintenancePlanExecutor};
use crate::application::preventive_plan::PreventivePlanCommand;
use crate::application::read::{MaintenanceDowntimeCursor, MaintenanceDowntimeQuery};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
};

const BODY_LIMIT: usize = 64 * 1024;
const PLAN_BODY_LIMIT: usize = 64 * 1024;

fn plan_invalid() -> BusinessError {
    BusinessError::invalid(
        "MAINTENANCE_PLAN_QUERY_INVALID",
        "Use one registered Maintenance plan kind and its bounded values.",
    )
}

pub type MaintenanceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum MaintenanceHttpReadKind {
    Workspace(Option<String>),
    Detail(String),
    Plans,
    PlanDetail(String),
}

pub struct MaintenanceHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: MaintenanceHttpReadKind,
}

/// Bounded downtime-evidence query for the dedicated native GET. Composition
/// owns the Account session and the serializable owner transaction, so it binds
/// this value directly to `read_maintenance_downtime_evidence`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceHttpDowntimeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: MaintenanceDowntimeQuery,
}

#[derive(Clone, Debug)]
pub enum MaintenanceHttpCommand {
    Create {
        key: CommandKey,
        input: NormalizedMaintenanceCreate,
    },
    Change {
        key: CommandKey,
        id: RecordId,
        input: NormalizedMaintenanceChange,
    },
}
impl MaintenanceHttpCommand {
    pub fn key(&self) -> &CommandKey {
        match self {
            Self::Create { key, .. } | Self::Change { key, .. } => key,
        }
    }
    pub fn change_input(&self) -> Option<(&RecordId, &NormalizedMaintenanceChange)> {
        match self {
            Self::Change { id, input, .. } => Some((id, input)),
            Self::Create { .. } => None,
        }
    }
    pub fn create_input(&self) -> Option<&NormalizedMaintenanceCreate> {
        match self {
            Self::Create { input, .. } => Some(input),
            Self::Change { .. } => None,
        }
    }
    /// Exact canonical receipt bytes, before any owner writes.
    pub fn receipt_input(&self) -> &MaintenanceCommandInputJson {
        match self {
            Self::Create { input, .. } => input.receipt_input(),
            Self::Change { input, .. } => input.receipt_input(),
        }
    }
    /// Composition dispatch value for every work transition, including
    /// issue-part. Creation is dispatched separately through `create_input`
    /// and the native owner create unit.
    pub fn change_command(&self) -> Option<MaintenanceWorkCommand> {
        match self {
            Self::Change { key, id, input } => {
                Some(input.clone().into_command(key.clone(), id.clone()))
            }
            Self::Create { .. } => None,
        }
    }
}

pub struct MaintenanceHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: MaintenanceHttpCommand,
}

/// Native preventive-plan POST ingress. The plans route shares the original
/// body contract: a truthy `action` with a string `id` is an action command;
/// otherwise the body is a create (`id` absent/null/non-string) or revise
/// (string `id`, no action).
pub struct PreventiveHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: PreventivePlanCommand,
}

pub struct MaintenanceHttpPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: String,
    pub values: Vec<serde_json::Value>,
    pub statement: native_read_sql::PlanStatement,
}

#[derive(Clone, Debug)]
pub struct MaintenanceHttpResponse {
    /// Owner read/command data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl MaintenanceHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or purchase.
pub trait MaintenanceHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: MaintenanceHttpReadRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse>;
    fn command<'a>(
        &'a self,
        request: MaintenanceHttpCommandRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse>;
    /// Native preventive-plan command. Composition mounts this with the same
    /// retained Account session and owner unit as work commands. Until then it
    /// fails explicitly; the transport never falls back to TypeScript.
    fn preventive_command<'a>(
        &'a self,
        _request: PreventiveHttpCommandRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_MAINTENANCE_PLAN_UNAVAILABLE",
                "The native preventive plan command is not mounted.",
            ))
        })
    }
    /// Native downtime-evidence read. Composition mounts this with the retained
    /// Account session and serializable owner transaction, dispatching the
    /// already parsed query to `read_maintenance_downtime_evidence`. Until then
    /// it fails explicitly; the transport never falls back to TypeScript SQL.
    fn downtime_evidence<'a>(
        &'a self,
        _request: MaintenanceHttpDowntimeRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_MAINTENANCE_DOWNTIME_UNAVAILABLE",
                "The native downtime evidence read is not mounted.",
            ))
        })
    }
    fn plan_execute<'a>(
        &'a self,
        _request: MaintenanceHttpPlanRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_MAINTENANCE_PLAN_UNAVAILABLE",
                "The native Maintenance plan execution is not mounted.",
            ))
        })
    }
}

pub trait MaintenancePlanAccessResolver: Send + Sync {
    fn access<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> MaintenanceHttpFuture<'a, MaintenancePlanAccess>;
}

pub struct MaintenancePlanBackend {
    inner: Arc<dyn MaintenanceHttpBackend>,
    executor: PgMaintenancePlanExecutor,
    resolver: Arc<dyn MaintenancePlanAccessResolver>,
}

impl MaintenancePlanBackend {
    pub fn new(
        inner: Arc<dyn MaintenanceHttpBackend>,
        pool: DatabasePool,
        resolver: Arc<dyn MaintenancePlanAccessResolver>,
    ) -> Self {
        Self {
            inner,
            executor: PgMaintenancePlanExecutor::new(pool),
            resolver,
        }
    }
}

impl MaintenanceHttpBackend for MaintenancePlanBackend {
    fn read<'a>(
        &'a self,
        request: MaintenanceHttpReadRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        self.inner.read(request)
    }
    fn command<'a>(
        &'a self,
        request: MaintenanceHttpCommandRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        self.inner.command(request)
    }
    fn preventive_command<'a>(
        &'a self,
        request: PreventiveHttpCommandRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        self.inner.preventive_command(request)
    }
    fn downtime_evidence<'a>(
        &'a self,
        request: MaintenanceHttpDowntimeRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        self.inner.downtime_evidence(request)
    }
    fn plan_execute<'a>(
        &'a self,
        request: MaintenanceHttpPlanRequest<'a>,
    ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
        Box::pin(async move {
            let access = self.resolver.access(request.headers).await?;
            let data = self
                .executor
                .execute_scoped(&access, &request.kind, &request.values)
                .await?;
            Ok(MaintenanceHttpResponse {
                data,
                context: serde_json::json!({}),
            })
        })
    }
}

pub struct MaintenanceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn MaintenanceHttpBackend>,
}

struct MaintenanceHttpState {
    targets: BTreeMap<(String, String), MaintenanceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MAINTENANCE_COMMAND_REQUIRED",
        "Choose a current Maintenance work or preventive plan action.",
    )
}
fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "MAINTENANCE_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::invalid(
                    "MAINTENANCE_REQUEST_INVALID",
                    "Use a valid request header.",
                )
            })
        })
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
    state: &'a MaintenanceHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a MaintenanceHttpTarget, BusinessError> {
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
    let mut id = None;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == "id" {
            if id.is_some() {
                return Err(BusinessError::invalid(
                    "MAINTENANCE_REQUEST_INVALID",
                    "Use one Maintenance record identifier.",
                ));
            }
            let decoded = percent_decode(value)?;
            id = Some(RecordId::new(decoded)?.as_str().to_owned());
        }
    }
    Ok(id)
}
fn query_cursor(request: &Request) -> Result<Option<String>, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Ok(None);
    };
    let mut cursor = None;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == "cursor" {
            if cursor.is_some() {
                return Err(BusinessError::invalid(
                    "MAINTENANCE_REQUEST_INVALID",
                    "Use one Maintenance work page cursor.",
                ));
            }
            cursor = Some(percent_decode(value)?);
        }
    }
    Ok(cursor)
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
                return Err(BusinessError::invalid(
                    "MAINTENANCE_REQUEST_INVALID",
                    "Use a valid Maintenance record identifier.",
                ));
            };
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| {
        BusinessError::invalid(
            "MAINTENANCE_REQUEST_INVALID",
            "Use a valid Maintenance record identifier.",
        )
    })
}
fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

pub fn maintenance_router(targets: Vec<MaintenanceHttpTarget>) -> Result<Router, BusinessError> {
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
                "MAINTENANCE_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/maintenance",
            get(read_work).post(command_work),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/maintenance/plans",
            get(read_plans).post(command_plans),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/maintenance/downtime-evidence",
            get(read_downtime_evidence),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/maintenance/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(MaintenanceHttpState {
            targets: configured,
        })))
}

async fn read_work(
    State(state): State<Arc<MaintenanceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let cursor = match query_cursor(&request) {
        Ok(value) => value,
        Err(error) => return error_response(error),
    };
    read_response(&state, &slug, request, MaintenanceHttpReadKind::Workspace(cursor), MaintenanceHttpReadKind::Detail).await
}

async fn read_plans(
    State(state): State<Arc<MaintenanceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    read_response(&state, &slug, request, MaintenanceHttpReadKind::Plans, MaintenanceHttpReadKind::PlanDetail).await
}

fn public_transport(headers: &HeaderMap) -> Result<bool, BusinessError> {
    Ok(unique_header(headers, HeaderName::from_static("x-erpx-api-transport"))? == Some("public"))
}

async fn read_response(
    state: &MaintenanceHttpState,
    slug: &str,
    request: Request,
    list: MaintenanceHttpReadKind,
    detail: fn(String) -> MaintenanceHttpReadKind,
) -> Response {
    let public = match public_transport(request.headers()) {
        Ok(value) => value,
        Err(error) => return error_response(error),
    };
    let result = async move {
        let target = target(state, request.headers(), slug)?;
        let kind = query_id(&request)?.map(detail).unwrap_or(list);
        target.backend.read(MaintenanceHttpReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: request.headers(),
            kind,
        }).await
    }.await;
    match result {
        Ok(reply) if public => bounded(serde_json::json!({"data": reply.data})),
        Ok(reply) => bounded(reply.value()),
        Err(error) if public => error_response(public_maintenance_error(error)),
        Err(error) => error_response(error),
    }
}

fn public_maintenance_error(error: BusinessError) -> BusinessError {
    match error.kind {
        FailureKind::Unauthenticated => BusinessError::new(
            error.kind, "UNAUTHENTICATED", "Sign in to continue.",
        ),
        FailureKind::NotFound if error.code == "MAINTENANCE_WORK_NOT_FOUND" => BusinessError::new(
            error.kind, "MAINTENANCE_WORK_NOT_FOUND", "Maintenance record not found in this scope.",
        ),
        FailureKind::NotFound if error.code == "MAINTENANCE_PLAN_NOT_FOUND" => BusinessError::new(
            error.kind, "MAINTENANCE_PLAN_NOT_FOUND", "Maintenance record not found in this scope.",
        ),
        FailureKind::NotFound if error.code != "ASSETS_SOURCE_NOT_FOUND" => BusinessError::new(
            error.kind, "NOT_FOUND", "Maintenance record not found in this scope.",
        ),
        FailureKind::Unavailable if !matches!(error.code,
            "PACKAGE_ENFORCEMENT_CONFIGURATION" | "PACKAGE_ENFORCEMENT_ENVIRONMENT") =>
        {
            BusinessError::new(error.kind, "NATIVE_MAINTENANCE_UNAVAILABLE",
                "The native Maintenance service is unavailable.")
        }
        _ if matches!(error.code, "MAINTENANCE_WORK_NOT_FOUND" | "MAINTENANCE_PLAN_NOT_FOUND") => {
            BusinessError::new(
                error.kind,
                error.code,
                "Maintenance record not found in this scope.",
            )
        }
        _ => error,
    }
}

/// Strictly parse the bounded downtime-evidence GET. Unknown, repeated or
/// unbounded parameters fail closed before any backend/session is touched.
fn downtime_query(request: &Request) -> Result<MaintenanceDowntimeQuery, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "MAINTENANCE_DOWNTIME_QUERY_INVALID",
            "Use a bounded Maintenance downtime evidence query.",
        )
    };
    let Some(query) = request.uri().query() else {
        return Err(invalid());
    };
    if query.is_empty() {
        return Err(invalid());
    }
    let mut from = None;
    let mut to = None;
    let mut text = None;
    let mut limit = None;
    let mut cursor_ended_at = None;
    let mut cursor_id = None;
    let mut record_id = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(invalid());
        }
        let (name, raw) = pair.split_once('=').ok_or_else(invalid)?;
        let value = percent_decode(raw).map_err(|_| invalid())?;
        let slot = match name {
            "from" => &mut from,
            "to" => &mut to,
            "query" => &mut text,
            "limit" => &mut limit,
            "cursorEndedAt" => &mut cursor_ended_at,
            "cursorId" => &mut cursor_id,
            "recordId" => &mut record_id,
            _ => return Err(invalid()),
        };
        if slot.is_some() {
            return Err(invalid());
        }
        *slot = Some(value);
    }
    let millis = |value: Option<String>| -> Result<i64, BusinessError> {
        let value = value.ok_or_else(invalid)?;
        if value.is_empty() || value.chars().count() > 20 {
            return Err(invalid());
        }
        let bytes = value.as_bytes();
        let digits = if bytes[0] == b'-' { &bytes[1..] } else { bytes };
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return Err(invalid());
        }
        value.parse::<i64>().map_err(|_| invalid())
    };
    let bounded_id = |value: Option<String>| -> Result<String, BusinessError> {
        let value = value.ok_or_else(invalid)?;
        if value.is_empty() || value.chars().count() > 200 {
            return Err(invalid());
        }
        Ok(value)
    };
    let from = millis(from)?;
    let to = millis(to)?;
    if from >= to {
        return Err(invalid());
    }
    let limit = {
        let value = limit.ok_or_else(invalid)?;
        if value.is_empty()
            || value.chars().count() > 3
            || !value.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(invalid());
        }
        let value: i32 = value.parse().map_err(|_| invalid())?;
        if !(1..=50).contains(&value) {
            return Err(invalid());
        }
        value
    };
    let text = text.ok_or_else(invalid)?;
    if text.chars().count() > 200 {
        return Err(invalid());
    }
    let cursor = match (cursor_ended_at, cursor_id) {
        (None, None) => None,
        (Some(ended_at), Some(id)) => Some(MaintenanceDowntimeCursor {
            ended_at: millis(Some(ended_at))?,
            id: bounded_id(Some(id))?,
        }),
        _ => return Err(invalid()),
    };
    let record_id = match record_id {
        None => None,
        Some(value) => Some(bounded_id(Some(value))?),
    };
    Ok(MaintenanceDowntimeQuery {
        from,
        to,
        query: text,
        limit,
        cursor,
        record_id,
    })
}

async fn plan_read(
    State(state): State<Arc<MaintenanceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if request.uri().query().is_some() {
            return Err(plan_invalid());
        }
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(plan_invalid());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), PLAN_BODY_LIMIT)
            .await
            .map_err(|_| plan_invalid())?;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| plan_invalid())?;
        let object = value.as_object().ok_or_else(plan_invalid)?;
        if object.len() != 2 {
            return Err(plan_invalid());
        }
        let kind = object
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(plan_invalid)?;
        let values = object
            .get("values")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .ok_or_else(plan_invalid)?;
        if values.len() > 64 {
            return Err(plan_invalid());
        }
        let statement = native_read_sql::plan_statement(kind).ok_or_else(plan_invalid)?;
        if values.len() != statement.bind_count {
            return Err(plan_invalid());
        }
        let kind = kind.to_owned();
        let reply = target
            .backend
            .plan_execute(MaintenanceHttpPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                values,
                statement: *statement,
            })
            .await?;
        Ok(reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn read_downtime_evidence(
    State(state): State<Arc<MaintenanceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let public = match public_transport(request.headers()) {
        Ok(value) => value,
        Err(error) => return error_response(error),
    };
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let query = downtime_query(&request)?;
        target
            .backend
            .downtime_evidence(MaintenanceHttpDowntimeRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                query,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) if public => bounded(serde_json::json!({"data": reply.data})),
        Ok(reply) => bounded(reply.value()),
        Err(error) if public => error_response(public_maintenance_error(error)),
        Err(error) => error_response(error),
    }
}

/// Shared command transport facts: exact origin, required idempotency key,
/// bounded JSON content type and body. No session or owner effect is created.
async fn command_body(
    request: Request,
    target: &MaintenanceHttpTarget,
) -> Result<(CommandKey, HeaderMap, Vec<u8>), BusinessError> {
    if unique_header(request.headers(), header::ORIGIN)?
        .is_some_and(|value| value != target.origin)
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let key = unique_header(
        request.headers(),
        HeaderName::from_static("idempotency-key"),
    )?
    .filter(|value| !value.is_empty())
    .ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
    })
    .and_then(CommandKey::new)?;
    if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(malformed());
    }
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Maintenance command.")
        })?;
    Ok((key, headers, body.to_vec()))
}

async fn command_work(
    State(state): State<Arc<MaintenanceHttpState>>,
    Path(slug): Path<String>,
    mut request: Request,
) -> Response {
    let public = match public_transport(request.headers()) {
        Ok(value) => value,
        Err(error) => return error_response(error),
    };
    let target = match target(&state, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let empty_origin = public && unique_header(request.headers(), header::ORIGIN) == Ok(Some(""));
    if empty_origin {
        request.headers_mut().remove(header::ORIGIN);
    }
    let supplied_key = request.headers().get("idempotency-key").is_some_and(|value| !value.is_empty());
    let (key, headers, body) = match command_body(request, target).await {
        Ok(parts) => parts,
        Err(error) if public && (error.code == "BODY_TOO_LARGE" ||
            (error.code == "COMMAND_KEY_REQUIRED" && supplied_key)) => return public_maintenance_transport_error(),
        Err(error) => return error_response(error),
    };
    if public {
        match serde_json::from_slice::<serde_json::Value>(&body) {
            Err(_) => return public_maintenance_transport_error(),
            Ok(body) if !body.is_object() => return error_response(BusinessError::invalid(
                "MAINTENANCE_INPUT_INVALID", "Use a Maintenance work command object.",
            )),
            _ => {}
        }
        if empty_origin {
            return public_maintenance_transport_error();
        }
    }
    let command = match decode_command(&body, key) {
        Ok(command) => command,
        Err(error) => return error_response(error),
    };
    match target.backend.command(MaintenanceHttpCommandRequest {
        host: &target.host, holding_slug: &target.holding_slug, headers: &headers, command,
    }).await {
        Ok(reply) if public => bounded(serde_json::json!({"data": reply.data})),
        Ok(reply) => bounded(reply.value()),
        Err(error) if public => error_response(public_maintenance_error(error)),
        Err(error) => error_response(error),
    }
}

async fn command_plans(
    State(state): State<Arc<MaintenanceHttpState>>,
    Path(slug): Path<String>,
    mut request: Request,
) -> Response {
    let public = match unique_header(
        request.headers(),
        HeaderName::from_static("x-erpx-api-transport"),
    ) {
        Ok(value) => value == Some("public"),
        Err(error) => return error_response(error),
    };
    let target = match target(&state, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let empty_origin = public && unique_header(request.headers(), header::ORIGIN) == Ok(Some(""));
    if empty_origin {
        request.headers_mut().remove(header::ORIGIN);
    }
    let supplied_key = request
        .headers()
        .get("idempotency-key")
        .is_some_and(|value| !value.is_empty());
    let (key, headers, body) = match command_body(request, target).await {
        Ok(parts) => parts,
        Err(error)
            if public && error.code != "ORIGIN_FORBIDDEN"
                && (error.code != "COMMAND_KEY_REQUIRED" || supplied_key) =>
        {
            return public_maintenance_transport_error();
        }
        Err(error) => return error_response(error),
    };
    let command = match decode_plan_command(&body, key) {
        Ok(command) => command,
        Err(_) if public => {
            if serde_json::from_slice::<serde_json::Value>(&body).is_ok_and(|value| !value.is_object()) {
                return error_response(plan_malformed());
            }
            return public_maintenance_transport_error();
        }
        Err(error) => return error_response(error),
    };
    if empty_origin {
        return public_maintenance_transport_error();
    }
    match target
        .backend
        .preventive_command(PreventiveHttpCommandRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            command,
        })
        .await
    {
        Ok(reply) if public => bounded(serde_json::json!({"data": reply.data})),
        Ok(reply) => bounded(reply.value()),
        Err(_) if public => public_maintenance_transport_error(),
        Err(error) => error_response(error),
    }
}

/// The Next Plans adapter returned a generic response for private transport
/// and owner errors. Preserve that public contract at the new boundary.
fn public_maintenance_transport_error() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({
            "error": {"code": "INTERNAL_ERROR", "message": "The request could not be completed."}
        })),
    )
        .into_response()
}

/// Decode the original create/change body at the transport boundary. A body
/// with a nonempty `id` is a change; otherwise it is a create. No SQL or owner
/// effect is performed here.
fn decode_command(
    body: &[u8],
    key: CommandKey,
) -> Result<MaintenanceHttpCommand, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| malformed())?;
    let id = value
        .as_object()
        .and_then(|object| object.get("id"))
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty());
    match id {
        Some(id) => {
            let id = RecordId::new(id)?;
            let input = normalize_maintenance_change(body).map_err(wire_error)?;
            Ok(MaintenanceHttpCommand::Change { key, id, input })
        }
        None => {
            let input = normalize_maintenance_create(body).map_err(wire_error)?;
            Ok(MaintenanceHttpCommand::Create { key, input })
        }
    }
}

fn wire_error(error: crate::adapters::work_wire::MaintenanceWireFailure) -> BusinessError {
    if error.invalid_json {
        return malformed();
    }
    let first = error
        .issues
        .first()
        .map(|issue| issue.code)
        .unwrap_or("VALIDATION_FAILED");
    let message = match first {
        "invalid_type" => "Review the Maintenance input types.",
        "too_small" => "A Maintenance value is below its allowed size.",
        "too_big" => "A Maintenance value exceeds its allowed size.",
        "invalid_enum_value" | "invalid_value" => "Choose a supported Maintenance value.",
        _ => "Review the Maintenance input.",
    };
    BusinessError::invalid("MAINTENANCE_INPUT_INVALID", message)
}

/// The transport is the only place that sees an untrusted command body. The
/// backend receives the canonical normalized value, not the raw JSON.
pub fn decoded_operation(command: &MaintenanceHttpCommand) -> String {
    match command {
        MaintenanceHttpCommand::Create { .. } => "maintenance.create".into(),
        MaintenanceHttpCommand::Change { input, .. } => {
            format!("maintenance.{}", input.input().action.action())
        }
    }
}

fn plan_malformed() -> BusinessError {
    BusinessError::invalid(
        "PLAN_INPUT_INVALID",
        "Use a preventive plan command object.",
    )
}
fn plan_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MAINTENANCE_PLAN_NOT_FOUND",
        "Preventive plan not found in this scope.",
    )
}
/// JavaScript truthiness for the retained route discriminator (`input.action`).
fn truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(value) => *value,
        serde_json::Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        serde_json::Value::String(value) => !value.is_empty(),
        serde_json::Value::Array(value) => !value.is_empty(),
        serde_json::Value::Object(value) => !value.is_empty(),
    }
}

/// Decode the retained plans POST body. Only a string `id` selects the existing
/// record; a truthy `action` with that id is an action, otherwise the body is a
/// create or revise definition. No SQL or owner effect is performed here.
fn decode_plan_command(
    body: &[u8],
    key: CommandKey,
) -> Result<PreventivePlanCommand, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| plan_malformed())?;
    let object = value.as_object().ok_or_else(plan_malformed)?;
    let id = object.get("id").and_then(serde_json::Value::as_str);
    let action = object.get("action").map(truthy).unwrap_or(false);
    match (id, action) {
        (Some(id), true) => {
            let id = RecordId::new(id).map_err(|_| plan_not_found())?;
            let normalized = normalize_maintenance_preventive_action(body)
                .map_err(plan_wire_error)?;
            let receipt = normalized.receipt_input().clone();
            Ok(PreventivePlanCommand::action(
                key,
                id,
                normalized.input().clone(),
                receipt,
            ))
        }
        // Without a string `id` the retained route always selects the save
        // application, so a truthy `action` is stripped by the create schema.
        (id, _) => {
            let normalized =
                normalize_preventive_plan_save(body).map_err(plan_wire_error)?;
            let receipt = normalized.receipt_input().clone();
            let input = normalized.input().clone();
            match id {
                Some(id) => Ok(PreventivePlanCommand::revise(
                    key,
                    RecordId::new(id).map_err(|_| plan_not_found())?,
                    input,
                    receipt,
                )),
                None => PreventivePlanCommand::create(key, input, receipt),
            }
        }
    }
}

fn plan_wire_error(error: crate::adapters::work_wire::MaintenanceWireFailure) -> BusinessError {
    if error.invalid_json {
        return plan_malformed();
    }
    let first = error
        .issues
        .first()
        .map(|issue| issue.code)
        .unwrap_or("VALIDATION_FAILED");
    let message = match first {
        "invalid_type" => "Review the preventive plan input types.",
        "too_small" => "A preventive plan value is below its allowed size.",
        "too_big" => "A preventive plan value exceeds its allowed size.",
        "invalid_enum_value" | "invalid_value" => {
            "Choose a supported preventive plan value."
        }
        "custom" => "Choose an IANA time zone.",
        _ => "Review the preventive plan input.",
    };
    BusinessError::invalid("PLAN_INPUT_INVALID", message)
}

/// Transport-visible plan operation for logging/tests. No authority.
pub fn decoded_plan_operation(command: &PreventivePlanCommand) -> &'static str {
    command.operation_name()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CommandKey {
        CommandKey::new("maintenance-http-key").unwrap()
    }

    #[test]
    fn create_and_change_bodies_are_decoded_before_the_backend() {
        let create = br#"{"assetId":"asset","assetVersion":1,"title":"Synthetic work","priority":"normal","ownerId":"user","scheduledAt":null,"reason":"Synthetic reason"}"#;
        let command = decode_command(create, key()).unwrap();
        assert_eq!(decoded_operation(&command), "maintenance.create");
        assert!(command.create_input().is_some());
        assert!(command.change_input().is_none());

        let change = br#"{"id":"work","action":"complete","expectedVersion":2,"resultingCondition":"good","evidence":"Synthetic evidence","reason":"Synthetic reason"}"#;
        let command = decode_command(change, key()).unwrap();
        assert_eq!(decoded_operation(&command), "maintenance.complete");
        let (id, input) = command.change_input().unwrap();
        assert_eq!(id.as_str(), "work");
        assert_eq!(input.input().action.action(), "complete");
        assert!(command.create_input().is_none());
    }

    #[test]
    fn malformed_and_invalid_bodies_fail_before_any_backend_call() {
        assert!(decode_command(br#"{"id":"work"}"#, key()).is_err());
        assert!(decode_command(br#"{"assetId":"","assetVersion":0,"title":"x","priority":"urgent","ownerId":"","reason":""}"#, key()).is_err());
        assert!(decode_command(b"not-json", key()).is_err());
    }

    #[test]
    fn plan_bodies_decode_to_the_retained_create_revise_and_action_commands() {
        let create = br#"{"assetId":"asset","assetVersion":1,"title":"Daily safety inspection","priority":"normal","ownerId":"user","intervalDays":1,"firstDueAt":1772868659000,"timeZone":"America/New_York","reason":"Recurring inspection"}"#;
        let command = decode_plan_command(create, key()).unwrap();
        assert_eq!(decoded_plan_operation(&command), "maintenance.plan.create");
        assert_eq!(command.id().as_str(), "maintenance-plan-maintenance-http-key");
        assert_eq!(command.save_input().unwrap().lead_days, 7);
        assert_eq!(command.save_input().unwrap().expected_version, None);

        let revise = br#"{"id":"plan","assetId":"asset","assetVersion":1,"title":"Weekly safety inspection","priority":"high","ownerId":"user","intervalDays":7,"firstDueAt":1772868659000,"timeZone":"Asia/Bangkok","leadDays":7,"expectedVersion":5,"reason":"Reviewed weekly interval"}"#;
        let command = decode_plan_command(revise, key()).unwrap();
        assert_eq!(decoded_plan_operation(&command), "maintenance.plan.revise");
        assert_eq!(command.id().as_str(), "plan");
        assert_eq!(command.save_input().unwrap().expected_version, Some(5));

        for (body, operation) in [
            (
                br#"{"id":"plan","action":"activate","expectedVersion":1,"reason":"Independent review"}"#.as_slice(),
                "maintenance.plan.activate",
            ),
            (
                br#"{"id":"plan","action":"pause","expectedVersion":2,"reason":"Pause the plan"}"#.as_slice(),
                "maintenance.plan.pause",
            ),
            (
                br#"{"id":"plan","action":"cancel","expectedVersion":2,"reason":"Cancel the plan"}"#.as_slice(),
                "maintenance.plan.cancel",
            ),
            (
                br#"{"id":"plan","action":"generate","expectedVersion":2,"reason":"Generate due work"}"#.as_slice(),
                "maintenance.plan.generate",
            ),
        ] {
            assert_eq!(
                decoded_plan_operation(&decode_plan_command(body, key()).unwrap()),
                operation
            );
        }
        // A truthy action without a string id falls to the save application, and
        // the create schema strips it, exactly like the retained route.
        let stripped = br#"{"action":"activate","assetId":"asset","assetVersion":1,"title":"Daily safety inspection","priority":"normal","ownerId":"user","intervalDays":1,"firstDueAt":1772868659000,"timeZone":"UTC","reason":"Recurring inspection"}"#;
        assert_eq!(
            decoded_plan_operation(&decode_plan_command(stripped, key()).unwrap()),
            "maintenance.plan.create"
        );
        assert!(decode_plan_command(br#"{"id":"plan"}"#, key()).is_err());
        assert!(decode_plan_command(b"null", key()).is_err());
        assert!(decode_plan_command(b"not-json", key()).is_err());
    }

    #[test]
    fn every_work_action_selects_the_native_operation_and_change_command() {
        for (body, action) in [
            (
                br#"{"id":"work","action":"schedule","expectedVersion":2,"ownerId":"user","scheduledAt":1700000000000,"reason":"Synthetic reason"}"#.as_slice(),
                "schedule",
            ),
            (
                br#"{"id":"work","action":"start","expectedVersion":2,"reason":"Synthetic reason"}"#.as_slice(),
                "start",
            ),
            (
                br#"{"id":"work","action":"block","expectedVersion":2,"reason":"Synthetic reason"}"#.as_slice(),
                "block",
            ),
            (
                br#"{"id":"work","action":"resume","expectedVersion":2,"reason":"Synthetic reason"}"#.as_slice(),
                "resume",
            ),
            (
                br#"{"id":"work","action":"complete","expectedVersion":2,"resultingCondition":"good","evidence":"Synthetic evidence","reason":"Synthetic reason"}"#.as_slice(),
                "complete",
            ),
            (
                br#"{"id":"work","action":"issue-part","expectedVersion":2,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"entryDate":"2026-11-06","reason":"Synthetic reason"}"#.as_slice(),
                "issue-part",
            ),
            (
                br#"{"id":"work","action":"cancel","expectedVersion":2,"reason":"Synthetic reason"}"#.as_slice(),
                "cancel",
            ),
        ] {
            let command = decode_command(body, key()).unwrap();
            assert_eq!(decoded_operation(&command), format!("maintenance.{action}"));
            let work = command.change_command().unwrap();
            assert_eq!(work.key().as_str(), "maintenance-http-key");
            assert_eq!(work.work_id().as_str(), "work");
            assert_eq!(work.operation(), format!("maintenance.{action}"));
            assert_eq!(work.input().action.action(), action);
            assert_eq!(work.receipt_input(), command.receipt_input());
            assert!(command.create_input().is_none());
        }
    }

    #[test]
    fn creation_has_no_native_change_command_until_its_composition_exists() {
        let create = br#"{"assetId":"asset","assetVersion":1,"title":"Synthetic work","priority":"normal","ownerId":"user","scheduledAt":null,"reason":"Synthetic reason"}"#;
        let command = decode_command(create, key()).unwrap();
        assert!(command.change_command().is_none());
        assert!(command.change_input().is_none());
    }

    #[test]
    fn downtime_query_parses_bounded_parameters_and_rejects_unbounded_ones() {
        let request = |query: &str| {
            Request::builder()
                .uri(format!(
                    "/api/v1/holdings/acme/maintenance/downtime-evidence?{query}"
                ))
                .body(erpx_platform_runtime_server::public::http_support::Body::empty())
                .unwrap()
        };
        let parsed = downtime_query(&request(
            "from=1700000000000&to=1800000000000&query=Bearing&limit=2&cursorEndedAt=1750000000000&cursorId=work-1&recordId=work-2",
        ))
        .unwrap();
        assert_eq!(parsed.from, 1_700_000_000_000);
        assert_eq!(parsed.to, 1_800_000_000_000);
        assert_eq!(parsed.query, "Bearing");
        assert_eq!(parsed.limit, 2);
        assert_eq!(
            parsed.cursor,
            Some(MaintenanceDowntimeCursor {
                ended_at: 1_750_000_000_000,
                id: "work-1".into(),
            })
        );
        assert_eq!(parsed.record_id.as_deref(), Some("work-2"));
        let plain = downtime_query(&request("from=0&to=1&query=&limit=50")).unwrap();
        assert_eq!(plain.cursor, None);
        assert_eq!(plain.record_id, None);

        for bad in [
            "",
            "from=0&to=1",
            "from=0&to=1&query=&limit=0",
            "from=0&to=1&query=&limit=51",
            "from=0&to=1&query=&limit=1&limit=2",
            "from=0&to=1&query=&limit=1&other=x",
            "from=0&to=1&query=&limit=1&cursorId=work",
            "from=not-a-number&to=1&query=&limit=1",
            "from=0&to=1&query=&limit=1&recordId=",
            "from=0&to=1&query=&limit=1&query=x",
            "from=1&to=1&query=&limit=1",
            "from=2&to=1&query=&limit=1",
            "from=-1&to=-2&query=&limit=1",
        ] {
            assert!(
                downtime_query(&request(bad)).is_err(),
                "unbounded query accepted: {bad}"
            );
        }
    }

    #[test]
    fn downtime_query_rejects_empty_and_inverted_windows_before_query() {
        let request = |query: &str| {
            Request::builder()
                .uri(format!(
                    "/api/v1/holdings/acme/maintenance/downtime-evidence?{query}"
                ))
                .body(erpx_platform_runtime_server::public::http_support::Body::empty())
                .unwrap()
        };
        for window in ["from=1&to=1", "from=0&to=0", "from=2&to=1", "from=-1&to=-2"] {
            let error =
                downtime_query(&request(&format!("{window}&query=&limit=1"))).unwrap_err();
            assert_eq!(error.code, "MAINTENANCE_DOWNTIME_QUERY_INVALID", "{window}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{window}");
        }
        let parsed = downtime_query(&request("from=0&to=1&query=&limit=1")).unwrap();
        assert_eq!((parsed.from, parsed.to), (0, 1));
        assert_eq!(parsed.cursor, None);
        assert_eq!(parsed.record_id, None);
    }

    #[test]
    fn downtime_query_counts_text_bounds_in_unicode_scalars() {
        fn pct(value: &str) -> String {
            value.bytes().map(|byte| format!("%{byte:02X}")).collect()
        }
        let request = |query: &str| {
            Request::builder()
                .uri(format!(
                    "/api/v1/holdings/acme/maintenance/downtime-evidence?{query}"
                ))
                .body(erpx_platform_runtime_server::public::http_support::Body::empty())
                .unwrap()
        };
        let thai_200 = pct(&"ก".repeat(200));
        let parsed = downtime_query(&request(&format!(
            "from=0&to=1&query={thai_200}&limit=1"
        )))
        .unwrap();
        assert_eq!(parsed.query.chars().count(), 200);
        assert!(downtime_query(&request(&format!(
            "from=0&to=1&query={}&limit=1",
            pct(&"ก".repeat(201))
        )))
        .is_err());
        let emoji_200 = pct(&"😀".repeat(200));
        let parsed = downtime_query(&request(&format!(
            "from=0&to=1&query=&limit=1&recordId={emoji_200}"
        )))
        .unwrap();
        assert_eq!(parsed.record_id.unwrap().chars().count(), 200);
        assert!(downtime_query(&request(&format!(
            "from=0&to=1&query=&limit=1&recordId={}",
            pct(&"😀".repeat(201))
        )))
        .is_err());
    }

    #[tokio::test]
    async fn downtime_evidence_default_fails_closed_without_a_mounted_backend() {
        let backend = Noop;
        let headers = HeaderMap::new();
        let result = backend
            .downtime_evidence(MaintenanceHttpDowntimeRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                query: MaintenanceDowntimeQuery {
                    from: 0,
                    to: 1,
                    query: String::new(),
                    limit: 1,
                    cursor: None,
                    record_id: None,
                },
            })
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "NATIVE_MAINTENANCE_DOWNTIME_UNAVAILABLE");
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = std::sync::Arc::new(Noop);
        let target = || MaintenanceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(maintenance_router(vec![target()]).is_ok());
        assert!(maintenance_router(vec![target(), target()]).is_err());
        assert!(
            maintenance_router(vec![MaintenanceHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn public_error_preserves_detail_not_found_codes_with_generic_message() {
        for code in ["MAINTENANCE_WORK_NOT_FOUND", "MAINTENANCE_PLAN_NOT_FOUND"] {
            let kept = public_maintenance_error(BusinessError::new(
                FailureKind::NotFound,
                code,
                "Synthetic detail.",
            ));
            assert_eq!(kept.kind, FailureKind::NotFound);
            assert_eq!(kept.code, code);
            assert_eq!(kept.message, "Maintenance record not found in this scope.");
        }
        let generic = public_maintenance_error(BusinessError::new(
            FailureKind::NotFound,
            "SYNTHETIC_NOT_FOUND",
            "Synthetic detail.",
        ));
        assert_eq!(generic.code, "NOT_FOUND");
        assert_eq!(generic.message, "Maintenance record not found in this scope.");
        let source = public_maintenance_error(BusinessError::new(
            FailureKind::NotFound,
            "ASSETS_SOURCE_NOT_FOUND",
            "Synthetic source.",
        ));
        assert_eq!(source.code, "ASSETS_SOURCE_NOT_FOUND");
        assert_eq!(source.message, "Synthetic source.");
        for code in ["MAINTENANCE_WORK_NOT_FOUND", "MAINTENANCE_PLAN_NOT_FOUND"] {
            let wrong_kind = public_maintenance_error(BusinessError::new(
                FailureKind::Conflict,
                code,
                "Synthetic detail leak.",
            ));
            assert_eq!(wrong_kind.kind, FailureKind::Conflict);
            assert_eq!(wrong_kind.code, code);
            assert_eq!(
                wrong_kind.message,
                "Maintenance record not found in this scope."
            );
        }
    }

    struct TypedMissing {
        detail: BusinessError,
        plan: BusinessError,
        generic: BusinessError,
        command: BusinessError,
    }

    impl MaintenanceHttpBackend for TypedMissing {
        fn read<'a>(
            &'a self,
            request: MaintenanceHttpReadRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            let error = match &request.kind {
                MaintenanceHttpReadKind::Detail(_) => self.detail.clone(),
                MaintenanceHttpReadKind::PlanDetail(_) => self.plan.clone(),
                _ => self.generic.clone(),
            };
            Box::pin(async move { Err(error) })
        }

        fn command<'a>(
            &'a self,
            _: MaintenanceHttpCommandRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            let error = self.command.clone();
            Box::pin(async move { Err(error) })
        }
    }

    #[tokio::test]
    async fn public_missing_work_and_plan_reads_and_commands_are_sanitized_private_passthrough() {
        let typed = |kind: FailureKind| TypedMissing {
            detail: BusinessError::new(kind, "MAINTENANCE_WORK_NOT_FOUND", "Synthetic work detail leak."),
            plan: BusinessError::new(kind, "MAINTENANCE_PLAN_NOT_FOUND", "Synthetic plan detail leak."),
            generic: BusinessError::new(kind, "SYNTHETIC_NOT_FOUND", "Synthetic generic detail leak."),
            command: BusinessError::new(kind, "MAINTENANCE_WORK_NOT_FOUND", "Synthetic command detail leak."),
        };
        let target = |host: &str, slug: &str, backend: TypedMissing| MaintenanceHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: std::sync::Arc::new(backend),
        };
        let router = maintenance_router(vec![
            target("acme.example.test", "acme", typed(FailureKind::NotFound)),
            target("wrong.example.test", "wrong", typed(FailureKind::Conflict)),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let transport = |public: bool| {
            if public {
                "x-erpx-api-transport: public\r\n"
            } else {
                ""
            }
        };
        let get = |host: &str, slug: &str, path: &str, public: bool| {
            format!(
                "GET /api/v1/holdings/{slug}/maintenance{path} HTTP/1.1\r\nHost: {host}\r\n{}Connection: close\r\n\r\n",
                transport(public)
            )
        };
        let change = r#"{"id":"missing-work","action":"complete","expectedVersion":1,"resultingCondition":"good","evidence":"Repaired","reason":"Completed repairs"}"#;
        let post = |host: &str, slug: &str, public: bool| {
            format!(
                "POST /api/v1/holdings/{slug}/maintenance HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nIdempotency-Key: maintenance-missing-key\r\nContent-Type: application/json\r\n{}Connection: close\r\nContent-Length: {}\r\n\r\n{change}",
                transport(public),
                change.len()
            )
        };
        let work_sanitized = serde_json::json!({
            "error": {"code": "MAINTENANCE_WORK_NOT_FOUND", "message": "Maintenance record not found in this scope."}
        });
        for raw in [
            get("acme.example.test", "acme", "?id=missing-work", true),
            post("acme.example.test", "acme", true),
        ] {
            let (status, body) = http(addr, raw).await;
            assert_eq!(status, 404);
            assert_eq!(body, work_sanitized);
            assert!(!body.to_string().contains("Synthetic"), "{body}");
        }
        let (status, body) = http(
            addr,
            get("acme.example.test", "acme", "?id=missing-work", false),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MAINTENANCE_WORK_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Synthetic work detail leak.");
        let (status, body) = http(addr, post("acme.example.test", "acme", false)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MAINTENANCE_WORK_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Synthetic command detail leak.");
        let (status, body) = http(
            addr,
            get("acme.example.test", "acme", "/plans?id=missing-plan", true),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({
                "error": {"code": "MAINTENANCE_PLAN_NOT_FOUND", "message": "Maintenance record not found in this scope."}
            })
        );
        let (status, body) = http(
            addr,
            get("acme.example.test", "acme", "/plans?id=missing-plan", false),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MAINTENANCE_PLAN_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Synthetic plan detail leak.");
        let (status, body) = http(addr, get("acme.example.test", "acme", "", true)).await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({
                "error": {"code": "NOT_FOUND", "message": "Maintenance record not found in this scope."}
            })
        );
        for raw in [
            get("wrong.example.test", "wrong", "?id=missing-work", true),
            post("wrong.example.test", "wrong", true),
        ] {
            let (status, body) = http(addr, raw).await;
            assert_eq!(status, 409);
            assert_eq!(body, work_sanitized);
            assert!(!body.to_string().contains("Synthetic"), "{body}");
        }
        let (status, body) = http(
            addr,
            get("wrong.example.test", "wrong", "?id=missing-work", false),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "MAINTENANCE_WORK_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Synthetic work detail leak.");
        server.abort();
    }

    struct Noop;
    impl MaintenanceHttpBackend for Noop {
        fn read<'a>(
            &'a self,
            _: MaintenanceHttpReadRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
        fn command<'a>(
            &'a self,
            _: MaintenanceHttpCommandRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    struct Probe {
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        fail: bool,
    }
    impl MaintenanceHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: MaintenanceHttpReadRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("read:{:?}", request.kind));
                if self.fail {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "MAINTENANCE_READ_CHANGED",
                        "Synthetic changed source.",
                    ));
                }
                Ok(MaintenanceHttpResponse {
                    data: serde_json::json!({"items":[]}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
        fn command<'a>(
            &'a self,
            request: MaintenanceHttpCommandRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "command:{}:{}:{}",
                    request.command.key().as_str(),
                    decoded_operation(&request.command),
                    request.command.change_input().map(|(id, _)| id.as_str()).unwrap_or("create")
                ));
                Ok(MaintenanceHttpResponse {
                    data: serde_json::json!({"id":"work","version":2,"status":"completed"}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
        fn preventive_command<'a>(
            &'a self,
            request: PreventiveHttpCommandRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "preventive:{}:{}:{}",
                    request.command.key().as_str(),
                    decoded_plan_operation(&request.command),
                    request.command.id().as_str()
                ));
                Ok(MaintenanceHttpResponse {
                    data: serde_json::json!({"id":"plan","version":2,"status":"active"}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
        fn downtime_evidence<'a>(
            &'a self,
            request: MaintenanceHttpDowntimeRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "downtime:{}:{}:{}:{}",
                    request.query.from,
                    request.query.to,
                    request.query.query,
                    request.query.limit
                ));
                Ok(MaintenanceHttpResponse {
                    data: serde_json::json!({"rows":[]}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
        fn plan_execute<'a>(
            &'a self,
            request: MaintenanceHttpPlanRequest<'a>,
        ) -> MaintenanceHttpFuture<'a, MaintenanceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "plan:{}:{}:{}:{}",
                    request.kind,
                    request.statement.class.as_str(),
                    serde_json::to_string(&request.values).unwrap(),
                    request.statement.sql
                ));
                Ok(MaintenanceHttpResponse {
                    data: serde_json::json!({
                        "kind": request.kind,
                        "class": request.statement.class.as_str(),
                        "values": request.values,
                        "rows": [{"id": "work-1"}],
                    }),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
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
        (status, serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn command_plan_executes_only_registered_kinds_through_the_backend() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = maintenance_router(vec![MaintenanceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: std::sync::Arc::new(Probe {
                seen: seen.clone(),
                fail: false,
            }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await;
        });
        let post = |host: &str, body: &str| {
            format!(
                "POST /api/v1/holdings/acme/maintenance/command-plan HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        let (status, body) = http(
            addr,
            post(
                "acme.example.test",
                r#"{"kind":"maintenance_rd_work_history","values":["work-1"]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["kind"], "maintenance_rd_work_history");
        assert_eq!(body["data"]["class"], "read");
        assert_eq!(body["data"]["values"], serde_json::json!(["work-1"]));
        assert_eq!(body["data"]["rows"], serde_json::json!([{"id": "work-1"}]));
        assert_eq!(body["context"]["userId"], "user");
        let (status, body) = http(
            addr,
            post(
                "acme.example.test",
                r#"{"kind":"maintenance_gd_attachment_work","values":["work-1","company-1",3]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["class"], "guard");
        assert_eq!(
            body["data"]["values"],
            serde_json::json!(["work-1", "company-1", 3])
        );
        let executed = seen.lock().unwrap().clone();
        assert!(executed.iter().any(|value| value == "plan:maintenance_rd_work_history:read:[\"work-1\"]:SELECT * FROM maintenance_work_events WHERE work_order_id=? ORDER BY version"), "{executed:?}");
        assert!(executed.iter().any(|value| value.starts_with("plan:maintenance_gd_attachment_work:guard:")), "{executed:?}");
        assert_eq!(executed.len(), 2, "{executed:?}");
        for bad in [
            r#"{"kind":"maintenance_rd_work_history","values":[]}"#,
            r#"{"kind":"maintenance_rd_missing","values":[]}"#,
            r#"{"kind":"maintenance_rd_work_history","values":["work-1"],"sql":"SELECT 1"}"#,
            r#"{"kind":"maintenance_rd_work_history"}"#,
            "not-json",
        ] {
            let (status, body) = http(addr, post("acme.example.test", bad)).await;
            assert_eq!(status, 422, "{bad}");
            assert_eq!(body["error"]["code"], "MAINTENANCE_PLAN_QUERY_INVALID");
        }
        let (status, _) = http(addr, post("other.example.test", r#"{"kind":"maintenance_rd_work_history","values":["work-1"]}"#)).await;
        assert_eq!(status, 404);
        assert_eq!(seen.lock().unwrap().len(), 2);
        server.abort();
    }

    #[tokio::test]
    async fn plan_execute_default_fails_closed_without_a_mounted_backend() {
        let backend = Noop;
        let headers = HeaderMap::new();
        let statement = native_read_sql::plan_statement("maintenance_rd_work_history").unwrap();
        let result = backend
            .plan_execute(MaintenanceHttpPlanRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: "maintenance_rd_work_history".into(),
                values: vec![serde_json::json!("work-1")],
                statement: *statement,
            })
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "NATIVE_MAINTENANCE_PLAN_UNAVAILABLE");
    }

    #[tokio::test]
    async fn actual_router_retains_targets_origin_key_body_and_error_mapping() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let probe = std::sync::Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        });
        let failing = std::sync::Arc::new(Probe {
            seen: seen.clone(),
            fail: true,
        });
        let router = maintenance_router(vec![
            MaintenanceHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: probe,
            },
            MaintenanceHttpTarget {
                host: "fail.example.test".into(),
                holding_slug: "fail".into(),
                origin: "https://fail.example.test".into(),
                backend: failing,
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let get = |path: &str| {
            format!(
                "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            )
        };
        let (status, body) = http(addr, get("/api/v1/holdings/acme/maintenance")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["items"], serde_json::json!([]));
        let (status, _) = http(addr, get("/api/v1/holdings/acme/maintenance?id=work")).await;
        assert_eq!(status, 200);
        let (status, _) = http(addr, get("/api/v1/holdings/acme/maintenance/plans?id=plan")).await;
        assert_eq!(status, 200);
        let (status, _) = http(addr, get("/api/v1/holdings/acme/maintenance?cursor=2%3Awork-1")).await;
        assert_eq!(status, 200);
        let (status, body) = http(
            addr,
            get("/api/v1/holdings/acme/maintenance?cursor=2%3Awork-1&cursor=3%3Awork-2"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MAINTENANCE_REQUEST_INVALID");
        let (status, body) = http(
            addr,
            get("/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=1800000000000&query=Bearing&limit=2"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["rows"], serde_json::json!([]));
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=1800000000000&query=Bearing&limit=2 HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-api-transport: public\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["rows"], serde_json::json!([]));
        assert!(body.get("context").is_none());
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=1&query=&limit=99 HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-api-transport: public\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MAINTENANCE_DOWNTIME_QUERY_INVALID");
        let (status, body) = http(
            addr,
            get("/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=1&query=&limit=99"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MAINTENANCE_DOWNTIME_QUERY_INVALID");
        let (status, body) = http(
            addr,
            get("/api/v1/holdings/acme/maintenance?id=work&id=other"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MAINTENANCE_REQUEST_INVALID");
        let (status, _) = http(addr, get("/api/v1/holdings/missing/maintenance")).await;
        assert_eq!(status, 404);
        let (status, body) = http(
            addr,
            "GET /api/v1/holdings/fail/maintenance HTTP/1.1\r\nHost: fail.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "MAINTENANCE_READ_CHANGED");

        let post = |host: &str, origin: &str, key: Option<&str>, content: &str, body: &str| {
            format!(
                "POST /api/v1/holdings/{}/maintenance HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: {content}\r\n{}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                if host.starts_with("fail") { "fail" } else { "acme" },
                key.map(|key| format!("Idempotency-Key: {key}\r\n")).unwrap_or_default(),
                body.len()
            )
        };
        let change = serde_json::json!({"id":"work","action":"complete","expectedVersion":1,"resultingCondition":"good","evidence":"Repaired","reason":"Completed repairs"}).to_string();
        let (status, body) = http(
            addr,
            post("acme.example.test", "https://acme.example.test", Some("maintenance-key-1"), "application/json", &change),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "completed");
        let create = serde_json::json!({"assetId":"asset","assetVersion":1,"title":"Synthetic work","priority":"normal","ownerId":"user","scheduledAt":null,"reason":"Synthetic reason"}).to_string();
        let (status, _) = http(
            addr,
            post("acme.example.test", "https://acme.example.test", Some("maintenance-key-2"), "application/json", &create),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = http(
            addr,
            post("acme.example.test", "https://evil.example.test", Some("maintenance-key-3"), "application/json", &change),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, body) = http(
            addr,
            post("acme.example.test", "https://acme.example.test", None, "application/json", &change),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, body) = http(
            addr,
            post("acme.example.test", "https://acme.example.test", Some("maintenance-key-3"), "text/plain", &change),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MAINTENANCE_COMMAND_REQUIRED");
        let oversized = format!(r#"{{"id":"work","reason":"{}"}}"#, "x".repeat(70_000));
        let (status, body) = http(
            addr,
            post("acme.example.test", "https://acme.example.test", Some("maintenance-key-4"), "application/json", &oversized),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "BODY_TOO_LARGE");
        let post_plans_origin = |key: &str, origin: &str, body: &str| {
            format!(
                "POST /api/v1/holdings/acme/maintenance/plans HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: {origin}\r\nIdempotency-Key: {key}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        let post_plans = |key: &str, body: &str| {
            post_plans_origin(key, "https://acme.example.test", body)
        };
        let plan_create = serde_json::json!({"assetId":"asset","assetVersion":1,"title":"Daily safety inspection","priority":"normal","ownerId":"user","intervalDays":1,"firstDueAt":1772868659000i64,"timeZone":"America/New_York","reason":"Recurring inspection"}).to_string();
        let (status, body) = http(addr, post_plans("plan-key-1", &plan_create)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "active");
        let plan_action = serde_json::json!({"id":"plan","action":"activate","expectedVersion":1,"reason":"Independent review"}).to_string();
        let (status, _) = http(addr, post_plans("plan-key-2", &plan_action)).await;
        assert_eq!(status, 200);
        let (status, body) = http(
            addr,
            post_plans_origin("plan-key-3", "https://evil.example.test", &plan_create),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let seen = seen.lock().unwrap().clone();
        assert!(seen.iter().any(|value| value == "preventive:plan-key-1:maintenance.plan.create:maintenance-plan-plan-key-1"));
        assert!(seen.iter().any(|value| value == "preventive:plan-key-2:maintenance.plan.activate:plan"));
        assert!(seen.iter().any(|value| value == "read:Workspace(None)"));
        assert!(seen.iter().any(|value| value == "read:Workspace(Some(\"2:work-1\"))"));
        assert!(seen.iter().any(|value| value == "read:Detail(\"work\")"));
        assert!(seen.iter().any(|value| value == "read:PlanDetail(\"plan\")"));
        assert!(seen.iter().any(|value| value == "downtime:0:1800000000000:Bearing:2"));
        assert!(seen.iter().any(|value| value == "command:maintenance-key-1:maintenance.complete:work"));
        assert!(seen.iter().any(|value| value == "command:maintenance-key-2:maintenance.create:create"));
        server.abort();
    }

    /// Census pin: every retained Maintenance route family is mounted on the
    /// native router, and no other maintenance subpath is. Families pinned
    /// here are the four on `maintenance_router`; lane-36 attachment-target,
    /// org-nodes and owner-options are pinned by their own router tests.
    #[tokio::test]
    async fn route_family_census_is_exactly_the_retained_families() {
        let router = maintenance_router(vec![MaintenanceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: std::sync::Arc::new(Probe {
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                fail: false,
            }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await;
        });
        let get = |path: &str| {
            format!(
                "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            )
        };
        for path in [
            "/api/v1/holdings/acme/maintenance",
            "/api/v1/holdings/acme/maintenance/plans",
            "/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=1&query=&limit=1",
        ] {
            let (status, _) = http(addr, get(path)).await;
            assert_eq!(status, 200, "{path}");
        }
        let (status, _) = http(
            addr,
            get("/api/v1/holdings/acme/maintenance/command-plan"),
        )
        .await;
        assert_eq!(status, 405, "command-plan is POST-only");
        let (status, _) = http(
            addr,
            get("/api/v1/holdings/acme/maintenance/no-such-family"),
        )
        .await;
        assert_eq!(status, 404, "unregistered maintenance subpaths stay unrouted");
        server.abort();
    }

    fn plan_access(module: bool) -> MaintenancePlanAccess {
        use erpx_platform_shared_server::public::{AssignmentId, RecordId, UserId};
        MaintenancePlanAccess {
            company_id: erpx_platform_shared_server::public::CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: Some(RecordId::new("dept-1").unwrap()),
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "maintainer".to_owned(),
            maintenance_module: module,
            can_read: true,
            can_write: true,
        }
    }

    struct AllowResolver;
    impl MaintenancePlanAccessResolver for AllowResolver {
        fn access<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> MaintenanceHttpFuture<'a, MaintenancePlanAccess> {
            Box::pin(async { Ok(plan_access(true)) })
        }
    }

    struct DenyModuleResolver;
    impl MaintenancePlanAccessResolver for DenyModuleResolver {
        fn access<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> MaintenanceHttpFuture<'a, MaintenancePlanAccess> {
            Box::pin(async { Ok(plan_access(false)) })
        }
    }

    struct FailResolver;
    impl MaintenancePlanAccessResolver for FailResolver {
        fn access<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> MaintenanceHttpFuture<'a, MaintenancePlanAccess> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ))
            })
        }
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    fn plan_backend<R: MaintenancePlanAccessResolver + 'static>(
        resolver: R,
    ) -> (
        MaintenancePlanBackend,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let inner: std::sync::Arc<dyn MaintenanceHttpBackend> =
            std::sync::Arc::new(Probe {
                seen: seen.clone(),
                fail: false,
            });
        (
            MaintenancePlanBackend::new(inner, lazy_pool(), std::sync::Arc::new(resolver)),
            seen,
        )
    }

    fn plan_request<'a>(
        headers: &'a HeaderMap,
        kind: &str,
        values: Vec<serde_json::Value>,
    ) -> MaintenanceHttpPlanRequest<'a> {
        let statement = native_read_sql::plan_statement(kind).unwrap();
        MaintenanceHttpPlanRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            kind: kind.into(),
            values,
            statement: *statement,
        }
    }

    #[tokio::test]
    async fn plan_backend_delegates_non_plan_paths_to_inner() {
        let (backend, seen) = plan_backend(AllowResolver);
        let headers = HeaderMap::new();
        let reply = backend
            .read(MaintenanceHttpReadRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: MaintenanceHttpReadKind::Workspace(None),
            })
            .await
            .unwrap();
        assert_eq!(reply.data, serde_json::json!({"items":[]}));
        let create = br#"{"assetId":"asset","assetVersion":1,"title":"Synthetic work","priority":"normal","ownerId":"user","scheduledAt":null,"reason":"Synthetic reason"}"#;
        let reply = backend
            .command(MaintenanceHttpCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                command: decode_command(create, key()).unwrap(),
            })
            .await
            .unwrap();
        assert_eq!(reply.data["id"], "work");
        let plan_create = br#"{"assetId":"asset","assetVersion":1,"title":"Daily safety inspection","priority":"normal","ownerId":"user","intervalDays":1,"firstDueAt":1772868659000,"timeZone":"America/New_York","reason":"Recurring inspection"}"#;
        let reply = backend
            .preventive_command(PreventiveHttpCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                command: decode_plan_command(plan_create, key()).unwrap(),
            })
            .await
            .unwrap();
        assert_eq!(reply.data["id"], "plan");
        let reply = backend
            .downtime_evidence(MaintenanceHttpDowntimeRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                query: MaintenanceDowntimeQuery {
                    from: 0,
                    to: 1,
                    query: String::new(),
                    limit: 1,
                    cursor: None,
                    record_id: None,
                },
            })
            .await
            .unwrap();
        assert_eq!(reply.data, serde_json::json!({"rows":[]}));
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 4, "{seen:?}");
        for prefix in ["read:", "command:", "preventive:", "downtime:"] {
            assert!(
                seen.iter().any(|value| value.starts_with(prefix)),
                "{seen:?}"
            );
        }
    }

    #[tokio::test]
    async fn plan_backend_denies_missing_module_before_execution() {
        let (backend, seen) = plan_backend(DenyModuleResolver);
        let headers = HeaderMap::new();
        let error = backend
            .plan_execute(plan_request(
                &headers,
                "maintenance_gd_attachment_work",
                vec![
                    serde_json::json!("work-1"),
                    serde_json::json!("company-foreign"),
                    serde_json::json!(3),
                ],
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MODULE_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_backend_fails_closed_for_unscoped_kind() {
        let (backend, _) = plan_backend(AllowResolver);
        let headers = HeaderMap::new();
        let error = backend
            .plan_execute(plan_request(
                &headers,
                "maintenance_wr_attachment_work_version",
                vec![
                    serde_json::json!(11),
                    serde_json::json!("work-1"),
                    serde_json::json!(3),
                ],
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MAINTENANCE_PLAN_QUERY_INVALID");
    }

    #[tokio::test]
    async fn plan_backend_work_history_fails_unavailable_when_db_unreachable() {
        let (backend, _) = plan_backend(AllowResolver);
        let headers = HeaderMap::new();
        let error = backend
            .plan_execute(plan_request(
                &headers,
                "maintenance_rd_work_history",
                vec![serde_json::json!("work-1")],
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_MAINTENANCE_PLAN_UNAVAILABLE");
    }

    #[tokio::test]
    async fn plan_backend_propagates_resolver_failure() {
        let (backend, seen) = plan_backend(FailResolver);
        let headers = HeaderMap::new();
        let error = backend
            .plan_execute(plan_request(
                &headers,
                "maintenance_gd_attachment_work",
                vec![
                    serde_json::json!("work-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!(3),
                ],
            ))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert!(seen.lock().unwrap().is_empty());
    }
}

