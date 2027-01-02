//! Native axum command ingress for the Inventory owner-write slice.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};
use crate::adapters::transit_guard;
use crate::domain::native_command::{ActorScope, changed, unauthenticated};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    /// Optional workflow-compatible receipt envelope. The kind still selects
    /// the owner statement; these fields carry the caller replay identity so
    /// the ledger is written under the caller Idempotency-Key.
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub authority: Option<Value>,
}

impl NativeCommand {
    /// Whether this command carries any receipt fact.
    pub fn has_envelope(&self) -> bool {
        self.operation.is_some()
            || self.record_id.is_some()
            || self.request_hash.is_some()
            || self.result.is_some()
            || self.authority.is_some()
    }
}

/// Validated caller envelope carried by one native command.
#[derive(Clone, Debug)]
pub struct NativeEnvelope {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

pub fn envelope(command: &NativeCommand) -> Result<NativeEnvelope, BusinessError> {
    let operation = command
        .operation
        .as_deref()
        .filter(|value| !value.is_empty() && value.chars().count() <= 180)
        .filter(|value| {
            value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
        .ok_or_else(invalid)?
        .to_owned();
    let record_id = command
        .record_id
        .as_deref()
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .filter(|value| !value.bytes().any(|byte| byte.is_ascii_control()))
        .ok_or_else(invalid)?
        .to_owned();
    let request_hash = command
        .request_hash
        .as_deref()
        .filter(|value| value.chars().count() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(invalid)?
        .to_owned();
    if request_hash != crate::domain::native_command::fingerprint(&command.kind, &command.values) {
        return Err(invalid());
    }
    let result = command.result.clone().ok_or_else(invalid)?;
    if serde_json::to_string(&result)
        .map(|text| text.chars().count() > 64 * 1024)
        .unwrap_or(true)
    {
        return Err(invalid());
    }
    let authority = command.authority.clone().ok_or_else(invalid)?;
    if !authority.is_object()
        || serde_json::to_string(&authority)
            .map(|text| text.chars().count() > 16 * 1024)
            .unwrap_or(true)
    {
        return Err(invalid());
    }
    Ok(NativeEnvelope {
        operation,
        record_id,
        request_hash,
        result,
        authority,
    })
}

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;
pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a str,
}
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;
}
pub struct NativeCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommandHttpBackend>,
}
pub type InventoryPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;
pub struct InventoryPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company_id: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub actor: Option<crate::domain::native_command::ActorScope>,
}
pub trait InventoryPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: InventoryPlanExecuteRequest<'a>,
    ) -> InventoryPlanExecuteFuture<'a>;
}
struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
    company_origins: BTreeMap<String, String>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
}
fn with_executed(mut data: Value, executed: Value) -> Result<Value, BusinessError> {
    let Value::Object(values) = executed else {
        return Err(crate::adapters::inventory_plan_execute::unavailable());
    };
    if let Some(rows) = values.get("rows") {
        let valid = rows.as_array().is_some_and(|items| {
            items.len() <= crate::adapters::inventory_plan_execute::MAX_ROWS
                && items.iter().all(Value::is_object)
        });
        if !valid {
            return Err(crate::adapters::inventory_plan_execute::unavailable());
        }
    }
    if let Some(affected) = values.get("affected") {
        if !affected.is_number() {
            return Err(crate::adapters::inventory_plan_execute::unavailable());
        }
    }
    if let Value::Object(object) = &mut data {
        object.extend(values);
    }
    Ok(data)
}

use crate::domain::native_command::invalid;
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn status(k: FailureKind) -> StatusCode {
    match k {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn error_response(e: BusinessError) -> Response {
    (
        status(e.kind),
        Json(serde_json::json!({"error":{"code":e.code,"message":e.message}})),
    )
        .into_response()
}
fn bounded(body: Value) -> Response {
    let mut r = (StatusCode::OK, Json(body)).into_response();
    for (n, v) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        r.headers_mut().insert(n, HeaderValue::from_static(v));
    }
    r
}
fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut v = headers.get_all(name).iter();
    let first = v.next();
    if v.next().is_some() {
        return Err(invalid());
    }
    first.map(|x| x.to_str().map_err(|_| invalid())).transpose()
}
fn valid_origin(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        let (h, _) = match rest.rsplit_once(':') {
            Some((h, _)) => (h, Some(())),
            None => (rest, None),
        };
        !h.is_empty()
            && !h
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCommandHttpTarget, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)?;
    let t = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique(headers, ORIGIN_HEADER)?.filter(|v| *v == t.origin).is_none() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(t)
}

fn actor(headers: &HeaderMap) -> Result<crate::domain::native_command::ActorScope, BusinessError> {
    crate::domain::native_command::ActorScope::from_headers(headers, CONTEXT_BRANCH)
}

const HDR_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const HDR_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const HDR_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const HDR_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const HDR_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const HDR_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const HDR_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");

fn actor_unique<'a>(headers: &'a HeaderMap, name: HeaderName) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .map(|value| value.to_str().map_err(|_| unauthenticated()))
        .transpose()
}

fn required<'a>(headers: &'a HeaderMap, name: HeaderName) -> Result<&'a str, BusinessError> {
    actor_unique(headers, name)?
        .filter(|value| !value.is_empty())
        .ok_or_else(unauthenticated)
}

fn list(header: &str) -> Vec<String> {
    header
        .split(',')
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

impl ActorScope {
    pub fn from_headers(
        headers: &HeaderMap,
        branch_header: HeaderName,
    ) -> Result<Self, BusinessError> {
        let branch = match actor_unique(headers, branch_header)? {
            None | Some("") | Some("-") => None,
            Some(value) => Some(value.to_owned()),
        };
        let revision: i64 = required(headers, HDR_REVISION)?
            .parse()
            .map_err(|_| unauthenticated())?;
        let assignment_version: i64 = required(headers, HDR_ASSIGNMENT_VERSION)?
            .parse()
            .map_err(|_| unauthenticated())?;
        let actor = Self {
            user: required(headers, HDR_USER)?.to_owned(),
            company: required(headers, HDR_COMPANY)?.to_owned(),
            branch,
            assignment: required(headers, HDR_ASSIGNMENT)?.to_owned(),
            revision,
            assignment_version,
            permissions: list(required(headers, HDR_PERMISSIONS)?),
            modules: list(required(headers, HDR_MODULES)?),
        };
        actor.validate()?;
        Ok(actor)
    }

    pub fn from_headers_or_session(
        headers: &HeaderMap,
        branch_header: HeaderName,
        session: Option<ActorScope>,
    ) -> Result<Self, BusinessError> {
        if actor_unique(headers, HDR_USER)?.is_some() {
            return Self::from_headers(headers, branch_header);
        }
        let Some(actor) = session else {
            return Err(unauthenticated());
        };
        actor.validate()?;
        let revision = actor_unique(headers, HDR_REVISION)?;
        let assignment = actor_unique(headers, HDR_ASSIGNMENT)?;
        let version = actor_unique(headers, HDR_ASSIGNMENT_VERSION)?;
        let company = actor_unique(headers, HDR_COMPANY)?;
        if revision.is_some() || assignment.is_some() || version.is_some() || company.is_some() {
            let number = |value: Option<&str>| -> Result<Option<i64>, BusinessError> {
                value
                    .map(|value| value.parse::<i64>().map_err(|_| changed()))
                    .transpose()
            };
            if number(revision)? != Some(actor.revision)
                || number(version)? != Some(actor.assignment_version)
                || assignment != Some(actor.assignment.as_str())
                || company != Some(actor.company.as_str())
            {
                return Err(changed());
            }
        }
        Ok(actor)
    }
}
fn bounded_command(raw: &Value) -> Result<NativeCommand, BusinessError> {
    crate::domain::native_command::NativeCommand::parse(raw)?;
    serde_json::from_value(raw.clone()).map_err(|_| invalid())
}
fn decode(raw: Value) -> Result<NativeCommand, BusinessError> {
    let c = bounded_command(&raw)?;
    if c.kind.is_empty()
        || c.kind.chars().count() > 120
        || c.values.len() > 64
        || !crate::adapters::native_command_sql::supported(&c.kind)
    {
        return Err(invalid());
    }
    if c.has_envelope() {
        envelope(&c)?;
    }
    Ok(c)
}
async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        actor(&headers)?
            .require(crate::application::native_command::WRITE_PERMISSION)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        t.backend
            .execute(NativeCommandHttpRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}
async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.companies.get(&company_id).ok_or_else(missing)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        let scope = actor(&headers)?;
        scope.check_company(&company_id)?;
        scope.require(crate::application::native_command::WRITE_PERMISSION)?;
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

async fn plan_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        let is_read = crate::adapters::native_command_sql::read_statement(&command.kind).is_some();
        let statement = crate::adapters::native_command_sql::read_statement(&command.kind)
            .or_else(|| crate::adapters::native_command_sql::write_statement(&command.kind))
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        let scope = actor(&headers)?;
        scope.require(if is_read {
            crate::application::native_command::READ_PERMISSION
        } else {
            crate::application::native_command::WRITE_PERMISSION
        })?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        });
        if crate::adapters::inventory_plan_execute::executes_read(&command.kind) {
            let executor = state
                .plan_executor
                .as_ref()
                .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
            let executed = executor
                .execute_plan(InventoryPlanExecuteRequest {
                    host: &t.host,
                    holding_slug: &t.holding_slug,
                    company_id: &scope.company,
                    headers: &headers,
                    kind: &command.kind,
                    values: &command.values,
                    actor: Some(scope.clone()),
                })
                .await?;
            data = with_executed(data, executed)?;
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

async fn company_plan_read(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        let is_read = crate::adapters::native_command_sql::read_statement(&command.kind).is_some();
        let statement = crate::adapters::native_command_sql::read_statement(&command.kind)
            .or_else(|| crate::adapters::native_command_sql::write_statement(&command.kind))
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        let scope = actor(&headers)?;
        scope.check_company(&company_id)?;
        scope.require(if is_read {
            crate::application::native_command::READ_PERMISSION
        } else {
            crate::application::native_command::WRITE_PERMISSION
        })?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        });
        if crate::adapters::inventory_plan_execute::executes_read(&command.kind) {
            let executor = state
                .plan_executor
                .as_ref()
                .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
            let executed = executor
                .execute_plan(InventoryPlanExecuteRequest {
                    host: "",
                    holding_slug: "",
                    company_id: &company_id,
                    headers: &headers,
                    kind: &command.kind,
                    values: &command.values,
                    actor: Some(scope.clone()),
                })
                .await?;
            data = with_executed(data, executed)?;
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

async fn plan_guard(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let mut command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_guard_") {
            return Err(invalid());
        }
        let guard = crate::adapters::native_command_sql::guard_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != guard.bind_count {
            return Err(invalid());
        }
        let step = command
            .operation
            .as_deref()
            .filter(|value| !value.is_empty() && value.chars().count() <= 180)
            .filter(|value| {
                value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            })
            .ok_or_else(invalid)?
            .to_owned();
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        transit_guard::require_guard(&command.kind, &scope, &command.values, None)?;
        transit_guard::pin_transit_guard_binds(&command.kind, &mut command.values, &scope);
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            guard.condition
        );
        let mut values = Vec::with_capacity(command.values.len() + 2);
        values.push(Value::String(key.as_str().to_owned()));
        values.push(Value::String(step));
        values.extend(command.values.iter().cloned());
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        let executed = executor
            .execute_plan(InventoryPlanExecuteRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                company_id: &scope.company,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                actor: Some(scope.clone()),
            })
            .await?;
        data = with_executed(data, executed)?;
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

async fn plan_lock(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_lock_") {
            return Err(invalid());
        }
        let lock = crate::adapters::native_command_sql::lock_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        scope.require(crate::application::native_command::READ_PERMISSION)?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": lock.sql, "values": command.values }]
        });
        let executed = executor
            .execute_plan(InventoryPlanExecuteRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                company_id: &scope.company,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                actor: Some(scope.clone()),
            })
            .await?;
        data = with_executed(data, executed)?;
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

async fn company_plan_guard(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        let has_query = request.uri().query().is_some();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        if transit_guard::transit_origin(&body) {
            match (
                state.company_origins.get(&company_id),
                unique(&headers, ORIGIN_HEADER)?,
            ) {
                (Some(expected), Some(origin)) if origin == expected.as_str() => {}
                _ => {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "ORIGIN_FORBIDDEN",
                        "Use the application origin.",
                    ));
                }
            }
        }
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if has_query {
            return Err(invalid());
        }
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let mut command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_guard_") {
            return Err(invalid());
        }
        let guard = crate::adapters::native_command_sql::guard_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != guard.bind_count {
            return Err(invalid());
        }
        let step = command
            .operation
            .as_deref()
            .filter(|value| !value.is_empty() && value.chars().count() <= 180)
            .filter(|value| {
                value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            })
            .ok_or_else(invalid)?
            .to_owned();
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        transit_guard::require_guard(&command.kind, &scope, &command.values, Some(&company_id))?;
        transit_guard::pin_transit_guard_binds(&command.kind, &mut command.values, &scope);
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            guard.condition
        );
        let mut values = Vec::with_capacity(command.values.len() + 2);
        values.push(Value::String(key.as_str().to_owned()));
        values.push(Value::String(step));
        values.extend(command.values.iter().cloned());
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        let executed = executor
            .execute_plan(InventoryPlanExecuteRequest {
                host: "",
                holding_slug: "",
                company_id: &company_id,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                actor: Some(scope.clone()),
            })
            .await?;
        data = with_executed(data, executed)?;
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

async fn company_plan_lock(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_lock_") {
            return Err(invalid());
        }
        let lock = crate::adapters::native_command_sql::lock_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        scope.check_company(&company_id)?;
        scope.require(crate::application::native_command::READ_PERMISSION)?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": lock.sql, "values": command.values }]
        });
        let executed = executor
            .execute_plan(InventoryPlanExecuteRequest {
                host: "",
                holding_slug: "",
                company_id: &company_id,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                actor: Some(scope.clone()),
            })
            .await?;
        data = with_executed(data, executed)?;
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

pub fn native_company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_company_command_router_with_plan_executor(companies, backend, None)
}

pub fn native_company_command_router_with_plan_executor(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    company_command_router(companies, backend, plan_executor, Vec::new(), false)
}

pub fn native_company_command_router_with_plan_executor_and_origins(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    origins: Vec<(String, String)>,
) -> Result<Router, BusinessError> {
    company_command_router(companies, backend, plan_executor, origins, true)
}

fn company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    origins: Vec<(String, String)>,
    require_origins: bool,
) -> Result<Router, BusinessError> {
    let pairs = companies
        .into_iter()
        .map(|c| (c, backend.clone()))
        .collect::<BTreeMap<_, _>>();
    if pairs.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use at least one Company target.",
        ));
    }
    let company_origins = origins.iter().cloned().collect::<BTreeMap<_, _>>();
    if require_origins
        && (company_origins.len() != origins.len()
            || company_origins.len() != pairs.len()
            || company_origins.keys().any(|c| !pairs.contains_key(c))
            || company_origins.values().any(|o| !valid_origin(o)))
    {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Company targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/inventory/native-command",
            post(company_write),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/command-plan",
            post(company_plan_read),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/guard-plan",
            post(company_plan_guard),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/lock-plan",
            post(company_plan_lock),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: pairs,
            company_origins,
            plan_executor,
        })))
}

pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    native_command_router_with_plan_executor(targets, None)
}

pub fn native_command_router_with_plan_executor(
    targets: Vec<NativeCommandHttpTarget>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut cfg = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || !valid_slug(&t.holding_slug)
            || !valid_origin(&t.origin)
            || cfg
                .insert((t.host.clone(), t.holding_slug.clone()), t)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if cfg.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/native-command",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/guard-plan",
            post(plan_guard),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(AppState {
            targets: cfg,
            companies: BTreeMap::new(),
            company_origins: BTreeMap::new(),
            plan_executor,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::transit_guard::require_guard;
    use serde_json::json;
    use std::sync::Mutex;
    use crate::domain::native_command::{ActorScope, test_actor};

    struct ProbeBackend {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl NativeCommandHttpBackend for ProbeBackend {
        fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request.command.kind.clone());
                Ok(json!({}))
            })
        }
    }

    struct ProbeExecutor {
        seen: Arc<Mutex<Vec<String>>>,
        result: Value,
        deny: bool,
    }

    impl InventoryPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(&'a self, request: InventoryPlanExecuteRequest<'a>) -> InventoryPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.company_id,
                    request.kind,
                    serde_json::to_string(request.values).unwrap_or_default()
                ));
                if self.deny {
                    return Err(BusinessError::new(FailureKind::Forbidden, "PLAN_DENIED", "Denied."));
                }
                Ok(self.result.clone())
            })
        }
    }

    fn plan_state(
        plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    ) -> (Arc<AppState>, Arc<Mutex<Vec<String>>>) {
        plan_state_with_origins(
            plan_executor,
            BTreeMap::from([(
                "company-1".to_owned(),
                "https://acme.example.test".to_owned(),
            )]),
        )
    }

    fn plan_state_with_origins(
        plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
        company_origins: BTreeMap<String, String>,
    ) -> (Arc<AppState>, Arc<Mutex<Vec<String>>>) {
        let backend_seen = Arc::new(Mutex::new(Vec::new()));
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            NativeCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend { seen: backend_seen.clone() }),
            },
        );
        let mut companies = BTreeMap::new();
        companies.insert(
            "company-1".to_owned(),
            Arc::new(ProbeBackend { seen: backend_seen.clone() }) as Arc<dyn NativeCommandHttpBackend>,
        );
        (
            Arc::new(AppState {
                targets,
                companies,
                company_origins,
                plan_executor,
            }),
            backend_seen,
        )
    }

    fn make_executor(
        result: Value,
        deny: bool,
    ) -> (Arc<dyn InventoryPlanExecutePort>, Arc<Mutex<Vec<String>>>) {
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

    fn post_plan(host: &str, origin: Option<&str>, body: &str, key: Option<&str>) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/command-plan")
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-revision", "1")
            .header("x-erpx-context-assignment-version", "1")
            .header(
                "x-erpx-context-permissions",
                "inventory.read,inventory.write",
            )
            .header("x-erpx-context-modules", "inventory");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER.clone(), key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn planned_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn company_planned_with(state: Arc<AppState>, company_id: &str, request: Request) -> (u16, Value) {
        let response = company_plan_read(State(state), Path(company_id.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn guarded_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_guard(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn locked_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_lock(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn company_guarded_with(state: Arc<AppState>, company_id: &str, request: Request) -> (u16, Value) {
        let response = company_plan_guard(State(state), Path(company_id.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn company_locked_with(state: Arc<AppState>, company_id: &str, request: Request) -> (u16, Value) {
        let response = company_plan_lock(State(state), Path(company_id.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["status"], "draft");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT status FROM inventory_counts WHERE id=? AND company_id=?"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["count-1", "company-1"]));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|company-1|inventory_rd_count_status|[\"count-1\",\"company-1\"]"]
        );
        assert!(backend_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_kinds_return_caller_unit_plan_without_executor_execution() {
        let (executor, seen) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_stmt_9","values":[5,10,"warehouse-1","product-1"]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "UPDATE commerce_stock SET quantity_milli=quantity_milli+$1,value_minor=value_minor+$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], json!([5, 10, "warehouse-1", "product-1"]));
        assert!(seen.lock().unwrap().is_empty());
        let (executor, seen_attach) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let attach_body = r#"{"kind":"inventory_write_attachment_version_counts","values":[1700000000000,"count-1",1]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), attach_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert!(seen_attach.lock().unwrap().is_empty());
        let (executor, seen_stmt) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let stmt_body = r#"{"kind":"inventory_stmt_1","values":["res-1","line-1","warehouse-1","product-1",500,1700003600000,"maker","fixture",1700000000000]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), stmt_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert!(seen_stmt.lock().unwrap().is_empty());
        let (state, _) = plan_state(None);
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["statements"][0]["values"], json!([5, 10, "warehouse-1", "product-1"]));
    }

    #[tokio::test]
    async fn executed_guard_returns_allowed_and_assertion_statement() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, Some("guard-key-1")),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true);
        assert!(payload["data"]["statements"][0]["sql"]
            .as_str()
            .unwrap()
            .starts_with("INSERT INTO command_assertions"));
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!(["guard-key-1", "count.post", "lot-1", "warehouse-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|company-1|inventory_guard_no_lot_balance|[\"lot-1\",\"warehouse-1\"]"]
        );
    }

    #[tokio::test]
    async fn executed_lock_returns_rows_and_affected_with_full_payload() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "count-1"}]}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_lock_count_attachment_count","values":["count-1","company-1"]}"#;
        let (status, payload) = locked_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "count-1");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT id FROM inventory_counts WHERE id=? AND company_id=? FOR SHARE"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["count-1", "company-1"]));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(backend_seen.lock().unwrap().is_empty());
        let (executor, seen_table) = make_executor(json!({"affected": 0}), false);
        let (state, _) = plan_state(Some(executor));
        let table_body = r#"{"kind":"inventory_lock_company_package_grants","values":[]}"#;
        let (status, payload) = locked_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), table_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["affected"], 0);
        assert_eq!(seen_table.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn executed_company_read_carries_company_id() {
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = company_planned_with(
            state,
            "company-1",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["status"], "draft");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["||company-1|inventory_rd_count_status|[\"count-1\",\"company-1\"]"]
        );
        let (executor, seen_missing) = make_executor(json!({"rows": []}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, _) = company_planned_with(
            state,
            "company-unknown",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 404);
        assert!(seen_missing.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executed_company_guard_and_lock_carry_company_id() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!(["guard-key-1", "count.post", "lot-1", "warehouse-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["||company-1|inventory_guard_no_lot_balance|[\"lot-1\",\"warehouse-1\"]"]
        );
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                None,
            ),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(payload["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, _) = company_guarded_with(
            state.clone(),
            "company-unknown",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, seen_lock) = make_executor(json!({"rows": [{"id": "count-1"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let lock_body = r#"{"kind":"inventory_lock_count_attachment_count","values":["count-1","company-1"]}"#;
        let (status, payload) = company_locked_with(
            state.clone(),
            "company-1",
            post_plan("acme.example.test", None, lock_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "count-1");
        assert_eq!(
            seen_lock.lock().unwrap().as_slice(),
            ["||company-1|inventory_lock_count_attachment_count|[\"count-1\",\"company-1\"]"]
        );
        let (status, _) = company_locked_with(
            state,
            "company-unknown",
            post_plan("acme.example.test", None, lock_body, None),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(seen_lock.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn company_guard_non_transit_origin_ignored_retains_head() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let no_lot_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        for origin in [Some("http://acme.example.test"), None, Some("https://acme.example.test")] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan("acme.example.test", origin, no_lot_body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 200, "{origin:?}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 3);
        let mut duplicate = post_plan(
            "acme.example.test",
            Some("https://acme.example.test"),
            no_lot_body,
            Some("guard-key-1"),
        );
        duplicate.headers_mut().append(
            HeaderName::from_static("origin"),
            HeaderValue::from_static("https://acme.example.test"),
        );
        let (status, payload) = company_guarded_with(state.clone(), "company-1", duplicate).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 4);
        let transfers_body = guard_body(
            "inventory_guard_attachment_owner_transfers",
            json!(["transfer-1", "company-2", 3]),
        );
        for origin in [Some("http://acme.example.test"), None] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan("acme.example.test", origin, &transfers_body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 200, "{origin:?}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 6);
        assert!(seen.lock().unwrap()[5].contains("company-2"), "{:?}", seen.lock().unwrap());
        let (status, _) = company_guarded_with(
            state.clone(),
            "company-unknown",
            post_plan(
                "acme.example.test",
                Some("http://acme.example.test"),
                no_lot_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(seen.lock().unwrap().len(), 6);
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("http://acme.example.test"),
                &transfers_body,
                Some("guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN", "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 6);
    }

    #[tokio::test]
    async fn company_guard_non_transit_origin_ignored_without_configured_origin() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state_with_origins(Some(executor), BTreeMap::new());
        let no_lot_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        for origin in [Some("https://acme.example.test"), None] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan("acme.example.test", origin, no_lot_body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 200, "{origin:?}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
        let parent_body = guard_body(
            "inventory_guard_attachment_owner_transfers_transit_parent",
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        for origin in [None, Some("https://acme.example.test")] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan_actor(
                    origin,
                    &parent_body,
                    Some("guard-key-1"),
                    "company-1",
                    Some("inventory.read,inventory.prepare"),
                ),
            )
            .await;
            assert_eq!(status, 403, "{origin:?}: {payload}");
            assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN", "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn company_guard_transit_kinds_require_exact_origin() {
        let mut authority_values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority_values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_transit",
                json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            ),
            (
                "inventory_guard_transit_file_owner",
                json!(["transit-1", "company-1", "transit-image-1"]),
            ),
            (
                "inventory_guard_transit_authority",
                Value::Array(authority_values),
            ),
            (
                "inventory_guard_attachment_owner_transfers_transit_parent",
                json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            ),
        ];
        for (kind, values) in cases {
            let body = guard_body(kind, values.clone());
            for origin in [Some("http://acme.example.test"), None] {
                let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
                let (state, _) = plan_state(Some(executor));
                let (status, payload) = company_guarded_with(
                    state,
                    "company-1",
                    post_plan_actor(
                        origin,
                        &body,
                        Some("transit-guard-key-1"),
                        "company-1",
                        Some("inventory.read,inventory.prepare"),
                    ),
                )
                .await;
                assert_eq!(status, 403, "{kind} {origin:?}: {payload}");
                assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN", "{kind}: {payload}");
                assert!(seen.lock().unwrap().is_empty(), "{kind}: {:?}", seen.lock().unwrap());
            }
            let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
            let (state, _) = plan_state(Some(executor));
            let (status, payload) = company_guarded_with(
                state,
                "company-1",
                post_plan_actor(
                    Some("https://acme.example.test"),
                    &body,
                    Some("transit-guard-key-1"),
                    "company-1",
                    Some("inventory.read,inventory.prepare"),
                ),
            )
            .await;
            assert_eq!(status, 200, "{kind}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{kind}: {payload}");
            assert_eq!(seen.lock().unwrap().len(), 1, "{kind}: {:?}", seen.lock().unwrap());
            assert!(seen.lock().unwrap()[0].contains(kind), "{kind}: {:?}", seen.lock().unwrap());
        }
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_guard_transit_origin_precedes_actor_and_unknown_company() {
        let parent_body = guard_body(
            "inventory_guard_attachment_owner_transfers_transit_parent",
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                Some("http://acme.example.test"),
                &parent_body,
                Some("transit-guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-unknown",
            post_plan_actor(
                Some("http://acme.example.test"),
                &parent_body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 404, "{payload}");
        assert!(seen.lock().unwrap().is_empty());
        let mut duplicate = post_plan_actor(
            Some("https://acme.example.test"),
            &parent_body,
            Some("transit-guard-key-1"),
            "company-1",
            Some("inventory.read,inventory.prepare"),
        );
        duplicate.headers_mut().append(
            HeaderName::from_static("origin"),
            HeaderValue::from_static("https://acme.example.test"),
        );
        let (status, payload) = company_guarded_with(state.clone(), "company-1", duplicate).await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("http://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 401, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_INVALID", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn company_router_with_origins_requires_exact_valid_company_origins() {
        let backend: Arc<dyn NativeCommandHttpBackend> = Arc::new(ProbeBackend {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend.clone(),
                None,
                vec![(
                    "company-1".to_owned(),
                    "https://acme.example.test".to_owned(),
                )],
            )
            .is_ok()
        );
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend.clone(),
                None,
                Vec::new(),
            )
            .is_err()
        );
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend.clone(),
                None,
                vec![(
                    "company-1".to_owned(),
                    "http://acme.example.test".to_owned(),
                )],
            )
            .is_err()
        );
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend,
                None,
                vec![(
                    "company-2".to_owned(),
                    "https://acme.example.test".to_owned(),
                )],
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn company_guard_rejects_stamp_from_other_company() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let mut request = post_plan(
            "acme.example.test",
            Some("https://acme.example.test"),
            guard_body,
            Some("guard-key-1"),
        );
        request.headers_mut().insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        let (status, payload) = company_guarded_with(state, "company-1", request).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn text_bounds_count_unicode_scalars_at_http_entry() {
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let at_limit = "\u{1f600}".repeat(crate::domain::native_command::MAX_VALUE_BYTES - 2);
        let body = format!(
            r#"{{"kind":"inventory_rd_count_status","values":["{at_limit}","company-1"]}}"#
        );
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let over_limit = "\u{00e9}".repeat(crate::domain::native_command::MAX_VALUE_BYTES - 1);
        let body = format!(
            r#"{{"kind":"inventory_rd_count_status","values":["{over_limit}","company-1"]}}"#
        );
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &body, None),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let write_body = format!(
            r#"{{"kind":"inventory_stmt_9","values":[5,10,"{over_limit}","product-1"]}}"#
        );
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &write_body, None),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert!(decode(json!({"kind": "inventory_stmt_9", "values": [5, 10, over_limit, "product-1"]})).is_err());
        assert!(decode(json!({"kind": "inventory_stmt_9", "values": [5, 10, at_limit, "product-1"]})).is_ok());
    }

    #[tokio::test]
    async fn unknown_kinds_and_wrong_arity_never_execute() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        for body in [
            r#"{"kind":"inventory_rd_not_registered","values":["x"]}"#,
            r#"{"kind":"inventory_rd_count_status","values":["only"]}"#,
            r#"{"kind":"inventory_rd_count_status","values":["a","b","c"]}"#,
            r#"{"kind":"SELECT * FROM inventory_counts","values":["x"]}"#,
            r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"]}"#,
            r#"{"kind":"inventory_lock_company_package_grants","values":[]}"#,
        ] {
            let (status, _) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.example.test", Some("https://acme.example.test"), body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 422, "{body}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post_plan("other.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(
            state.clone(),
            "unknown",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 404);
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://evil.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), true);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("rows").is_none());
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, _) = make_executor(json!({"rows": [1, 2]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let oversized_rows: Vec<Value> = (0..=crate::adapters::inventory_plan_execute::MAX_ROWS)
            .map(|_| json!({"id": 1}))
            .collect();
        let (executor, _) = make_executor(json!({"rows": oversized_rows}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn plan_without_executor_fails_closed() {
        let (state, backend_seen) = plan_state(None);
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
        let (status, payload) = company_planned_with(
            state.clone(),
            "company-1",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = guarded_with(
            state.clone(),
            "acme",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let lock_body = r#"{"kind":"inventory_lock_company_package_grants","values":[]}"#;
        let (status, payload) = locked_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), lock_body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let (status, payload) = company_locked_with(
            state.clone(),
            "company-1",
            post_plan("acme.example.test", None, lock_body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        assert!(backend_seen.lock().unwrap().is_empty());
    }

    #[test]
    fn transit_guards_require_read_and_prepare() {
        fn scope(permissions: &[&str]) -> crate::domain::native_command::ActorScope {
            crate::domain::native_command::ActorScope {
                user: "user-1".to_owned(),
                company: "company-1".to_owned(),
                branch: None,
                assignment: "assignment-1".to_owned(),
                revision: 1,
                assignment_version: 1,
                permissions: permissions.iter().map(|v| v.to_string()).collect(),
                modules: vec!["inventory".to_owned()],
            }
        }
        fn branched(permissions: &[&str]) -> crate::domain::native_command::ActorScope {
            crate::domain::native_command::ActorScope {
                branch: Some("branch-1".to_owned()),
                ..scope(permissions)
            }
        }
        let both = scope(&["inventory.read", "inventory.prepare"]);
        let both_branched = branched(&["inventory.read", "inventory.prepare"]);
        let owner = vec![json!("transit-1"), json!("company-1"), json!(1), json!("assignment-1"), json!("user-1"), json!("warehouse_manager"), json!(1)];
        let file = vec![json!("transit-1"), json!("company-1"), json!("witness")];
        let mut authority = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &both,
                &owner,
                None
            )
            .is_ok()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER,
                &both,
                &file,
                None
            )
            .is_ok()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &authority,
                None
            )
            .is_ok()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &scope(&["inventory.read"]),
                &owner,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &scope(&["inventory.prepare"]),
                &owner,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &scope(&["inventory.write"]),
                &owner,
                None
            )
            .is_err()
        );
        let other = vec![json!("transit-1"), json!("company-2"), json!(1), json!("assignment-1"), json!("user-1"), json!("warehouse_manager"), json!(1)];
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &both,
                &other,
                None
            )
            .is_err()
        );
        let other_file = vec![json!("transit-1"), json!("company-2"), json!("witness")];
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER,
                &both,
                &other_file,
                None
            )
            .is_err()
        );
        let mut wrong_company = authority.clone();
        wrong_company[2] = json!("company-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_company,
                None
            )
            .is_err()
        );
        let mut mismatched = authority.clone();
        mismatched[0] = json!("transit-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &mismatched,
                None
            )
            .is_err()
        );
        let mut department = authority.clone();
        department[5] = json!("department-1");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &department,
                None
            )
            .is_err()
        );
        let mut wrong_branch = authority.clone();
        wrong_branch[3] = json!("branch-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_branch,
                None
            )
            .is_err()
        );
        wrong_branch[3] = Value::Null;
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_branch,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both,
                &authority,
                None
            )
            .is_err()
        );
        let mut branchless = authority.clone();
        branchless[3] = Value::Null;
        branchless[4] = Value::Null;
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both,
                &branchless,
                None
            )
            .is_ok()
        );
        let mut wrong_assignment = authority.clone();
        wrong_assignment[15] = json!("assignment-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_assignment,
                None
            )
            .is_err()
        );
        let mut wrong_user = authority.clone();
        wrong_user[7] = json!("user-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_user,
                None
            )
            .is_err()
        );
        let mut numeric_assignment = authority.clone();
        numeric_assignment[6] = json!(1);
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &numeric_assignment,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS,
                &both,
                &owner,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS,
                &scope(&["inventory.write"]),
                &owner,
                None
            )
            .is_ok()
        );
        assert!(require_guard("inventory_guard_no_lot_balance", &both, &owner, None).is_err());
        assert!(
            require_guard(
                "inventory_guard_no_lot_balance",
                &scope(&["inventory.write"]),
                &owner,
                None
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn missing_origin_and_missing_actor_fail_closed() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
        assert!(actor(&HeaderMap::new()).is_err());
        let forged = crate::domain::native_command::fingerprint("inventory_stmt_9", &[json!(1)]);
        let mut command = NativeCommand {
            kind: "inventory_stmt_9".into(),
            values: vec![json!(1)],
            now: 0,
            operation: Some("count.post".into()),
            record_id: Some("count-1".into()),
            request_hash: Some("0".repeat(64)),
            result: Some(json!({})),
            authority: Some(json!({})),
        };
        assert!(envelope(&command).is_err());
        command.request_hash = Some(forged);
        assert!(envelope(&command).is_ok());
        assert_eq!(seen.lock().unwrap().len(), 0);
    }

    fn pinbind_post(body: &str, branch: &str, permissions: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/command-plan")
            .header(header::HOST, "acme.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .header("origin", "https://acme.example.test")
            .header(KEY_HEADER.clone(), "pinbind-guard-key-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-branch", branch)
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-revision", "1")
            .header("x-erpx-context-assignment-version", "1")
            .header("x-erpx-context-permissions", permissions)
            .header("x-erpx-context-modules", "inventory")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    fn pinbind_body(kind: &str, values: Value) -> String {
        json!({"kind": kind, "values": values, "operation": "transit.dispatch"}).to_string()
    }

    async fn pinbind_attempt(
        kind: &str,
        values: Value,
        branch: &str,
        permissions: &str,
    ) -> (u16, Value, Vec<String>) {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = pinbind_body(kind, values);
        let (status, payload) =
            guarded_with(state, "acme", pinbind_post(&body, branch, permissions)).await;
        (status, payload, seen.lock().unwrap().clone())
    }

    fn pinbind_company_state(
        plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    ) -> Arc<AppState> {
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            NativeCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend {
                    seen: Arc::new(Mutex::new(Vec::new())),
                }),
            },
        );
        let mut companies = BTreeMap::new();
        companies.insert(
            "company-1".to_owned(),
            Arc::new(ProbeBackend {
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn NativeCommandHttpBackend>,
        );
        companies.insert(
            "company-2".to_owned(),
            Arc::new(ProbeBackend {
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn NativeCommandHttpBackend>,
        );
        Arc::new(AppState {
            targets,
            companies,
            company_origins: BTreeMap::from([
                (
                    "company-1".to_owned(),
                    "https://acme.example.test".to_owned(),
                ),
                (
                    "company-2".to_owned(),
                    "https://acme.example.test".to_owned(),
                ),
            ]),
            plan_executor,
        })
    }

    async fn pinbind_company_attempt(
        kind: &str,
        values: Value,
        branch: &str,
        permissions: &str,
        company: &str,
    ) -> (u16, Value, Vec<String>) {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let state = pinbind_company_state(Some(executor));
        let body = pinbind_body(kind, values);
        let (status, payload) =
            company_guarded_with(state, company, pinbind_post(&body, branch, permissions)).await;
        (status, payload, seen.lock().unwrap().clone())
    }

    fn pinbind_pinned_authority_values(branch: Value) -> Value {
        let mut values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            branch.clone(),
            branch,
            Value::Null,
        ];
        for _ in 0..4 {
            values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        Value::Array(values)
    }

    #[tokio::test]
    async fn transit_guard_substituted_company_is_rejected_before_execution() {
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_transit",
                json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            ),
            (
                "inventory_guard_transit_file_owner",
                json!(["transit-1", "company-2", "transit-image-1"]),
            ),
        ];
        for (kind, values) in cases {
            let (status, payload, seen) =
                pinbind_attempt(kind, values, "branch-1", "inventory.read,inventory.prepare").await;
            assert_eq!(status, 403, "{kind}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{kind}: {payload}"
            );
            assert!(payload.get("data").is_none(), "{kind}: {payload}");
            assert!(seen.is_empty(), "{kind}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_guard_company_route_path_mismatch_rejected_before_pinning() {
        let values = json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]);
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_attachment_owner_transit",
            values.clone(),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-2",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_attachment_owner_transit",
            values.clone(),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!([
                "pinbind-guard-key-1",
                "transit.dispatch",
                "transit-1",
                "company-1",
                1,
                "assignment-1",
                "user-1",
                "warehouse_manager",
                1
            ]),
            "{payload}"
        );
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].starts_with("||company-1|"), "{seen:?}");
    }

    #[tokio::test]
    async fn transit_guard_distinct_holding_slug_is_rejected_before_actor() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = pinbind_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (status, payload) = guarded_with(
            state,
            "other",
            pinbind_post(&body, "branch-1", "inventory.read,inventory.prepare"),
        )
        .await;
        assert_eq!(status, 404, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn transit_authority_substituted_branch_assignment_and_user_are_rejected() {
        let mut wrong_branch = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_branch.as_array_mut().unwrap()[3] = json!("branch-2");
        wrong_branch.as_array_mut().unwrap()[4] = json!("branch-2");
        let mut null_branch = pinbind_pinned_authority_values(json!("branch-1"));
        null_branch.as_array_mut().unwrap()[3] = Value::Null;
        null_branch.as_array_mut().unwrap()[4] = Value::Null;
        let mut wrong_assignment = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_assignment.as_array_mut().unwrap()[6] = json!("assignment-2");
        let mut wrong_last_assignment = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_last_assignment.as_array_mut().unwrap()[15] = json!("assignment-2");
        let mut wrong_user = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_user.as_array_mut().unwrap()[7] = json!("user-2");
        let cases: Vec<(&str, Value, &str)> = vec![
            ("branch-1", wrong_branch, "branch"),
            ("branch-1", null_branch, "null-branch"),
            (
                "-",
                pinbind_pinned_authority_values(json!("branch-1")),
                "smuggled-branch",
            ),
            ("branch-1", wrong_assignment, "assignment"),
            ("branch-1", wrong_last_assignment, "last-assignment"),
            ("branch-1", wrong_user, "user"),
        ];
        for (branch_header, values, label) in cases {
            let (status, payload, seen) = pinbind_attempt(
                "inventory_guard_transit_authority",
                values,
                branch_header,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 403, "{label}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{label}: {payload}"
            );
            assert!(payload.get("data").is_none(), "{label}: {payload}");
            assert!(seen.is_empty(), "{label}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_authority_matched_branch_and_branchless_binds_pass_through() {
        for (branch_header, branch) in [("branch-1", json!("branch-1")), ("-", Value::Null)] {
            let values = pinbind_pinned_authority_values(branch);
            let (status, payload, seen) = pinbind_attempt(
                "inventory_guard_transit_authority",
                values.clone(),
                branch_header,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 200, "{branch_header}: {payload}");
            assert_eq!(
                payload["data"]["rows"][0]["allowed"], true,
                "{branch_header}: {payload}"
            );
            let mut expected = json!(["pinbind-guard-key-1", "transit.dispatch"]);
            expected
                .as_array_mut()
                .unwrap()
                .extend(values.as_array().unwrap().iter().cloned());
            assert_eq!(
                payload["data"]["statements"][0]["values"], expected,
                "{branch_header}: {payload}"
            );
            assert_eq!(seen.len(), 1, "{branch_header}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_authority_non_null_department_is_invalid_and_target_mismatch_is_forbidden() {
        let mut department = pinbind_pinned_authority_values(json!("branch-1"));
        department.as_array_mut().unwrap()[5] = json!("department-2");
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_transit_authority",
            department,
            "branch-1",
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let mut mismatched = pinbind_pinned_authority_values(json!("branch-1"));
        mismatched.as_array_mut().unwrap()[1] = json!("transit-2");
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_transit_authority",
            mismatched,
            "branch-1",
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
    }

    #[tokio::test]
    async fn parent_transfer_guard_keeps_write_permission_and_unpinned_binds() {
        let values = json!(["transfer-1", "company-2", 3]);
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_attachment_owner_transfers",
            values.clone(),
            "branch-1",
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_attachment_owner_transfers",
            values,
            "branch-1",
            "inventory.read,inventory.prepare,inventory.write",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!([
                "pinbind-guard-key-1",
                "transit.dispatch",
                "transfer-1",
                "company-2",
                3
            ]),
            "{payload}"
        );
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].contains("company-2"), "{seen:?}");
    }

    #[tokio::test]
    async fn transit_authority_company_route_rejects_substituted_binds_and_department() {
        let mut wrong_assignment = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_assignment.as_array_mut().unwrap()[9] = json!("assignment-2");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_transit_authority",
            wrong_assignment,
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let mut department = pinbind_pinned_authority_values(json!("branch-1"));
        department.as_array_mut().unwrap()[5] = json!("department-2");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_transit_authority",
            department,
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_transit_authority",
            pinbind_pinned_authority_values(json!("branch-1")),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(seen.len(), 1, "{seen:?}");
    }

    fn post_plan_actor(
        origin: Option<&str>,
        body: &str,
        key: Option<&str>,
        company: &str,
        permissions: Option<&str>,
    ) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/command-plan")
            .header(header::HOST, "acme.example.test")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(permissions) = permissions {
            builder = builder
                .header("x-erpx-context-user", "user-1")
                .header("x-erpx-context-company", company)
                .header("x-erpx-context-branch", "branch-1")
                .header("x-erpx-context-assignment", "assignment-1")
                .header("x-erpx-context-revision", "1")
                .header("x-erpx-context-assignment-version", "1")
                .header("x-erpx-context-permissions", permissions)
                .header("x-erpx-context-modules", "inventory");
        }
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER.clone(), key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn guard_body(kind: &str, values: Value) -> String {
        json!({"kind": kind, "values": values, "operation": "transit.dispatch"}).to_string()
    }

    async fn transit_guard_attempt(
        kind: &str,
        values: Value,
        permissions: &str,
    ) -> (u16, Value, Vec<String>) {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(kind, values);
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some(permissions),
            ),
        )
        .await;
        (status, payload, seen.lock().unwrap().clone())
    }

    async fn executed_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = write(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn transit_attachment_guard_requires_read_and_prepare_together() {
        let mut authority_values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority_values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_transit",
                json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            ),
            (
                "inventory_guard_transit_file_owner",
                json!(["transit-1", "company-1", "transit-image-1"]),
            ),
            (
                "inventory_guard_transit_authority",
                Value::Array(authority_values),
            ),
        ];
        for (kind, values) in cases {
            for permissions in ["inventory.read", "inventory.prepare"] {
                let (status, payload, seen) =
                    transit_guard_attempt(kind, values.clone(), permissions).await;
                assert_eq!(status, 403, "{kind} {permissions}: {payload}");
                assert_eq!(
                    payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                    "{kind} {permissions}: {payload}"
                );
                assert!(seen.is_empty(), "{kind} {permissions}: {seen:?}");
            }
            let (status, payload, seen) =
                transit_guard_attempt(kind, values.clone(), "inventory.read,inventory.prepare")
                    .await;
            assert_eq!(status, 200, "{kind}: {payload}");
            assert_eq!(
                payload["data"]["rows"][0]["allowed"], true,
                "{kind}: {payload}"
            );
            assert!(
                payload["data"]["statements"][0]["sql"]
                    .as_str()
                    .unwrap()
                    .starts_with("INSERT INTO command_assertions"),
                "{kind}: {payload}"
            );
            let mut expected = json!(["transit-guard-key-1", "transit.dispatch"]);
            expected
                .as_array_mut()
                .unwrap()
                .extend(values.as_array().unwrap().iter().cloned());
            assert_eq!(
                payload["data"]["statements"][0]["values"], expected,
                "{kind}: {payload}"
            );
            assert_eq!(seen.len(), 1, "{kind}: {seen:?}");
            assert!(seen[0].contains(kind), "{kind}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_attachment_guard_absent_actor_and_wrong_company_fail_closed() {
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 401, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_INVALID",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-2",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn transit_attachment_guard_wrong_company_bind_fails_closed() {
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let mut authority_values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority_values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        let mut wrong_company = authority_values.clone();
        wrong_company[2] = json!("company-2");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_transit_authority",
            Value::Array(wrong_company),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let mut mismatched = authority_values;
        mismatched[0] = json!("transit-2");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_transit_authority",
            Value::Array(mismatched),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn transit_attachment_guard_shape_and_ordering_fails_closed() {
        let correct = vec![
            json!("transit-1"),
            json!("company-1"),
            json!(1),
            json!("assignment-1"),
            json!("user-1"),
            json!("warehouse_manager"),
            json!(1),
        ];
        let mut numeric_assignment = correct.clone();
        numeric_assignment[3] = json!(1);
        let mut null_user = correct.clone();
        null_user[4] = Value::Null;
        let mut missing_role = correct.clone();
        missing_role[5] = Value::Null;
        let mut string_version = correct.clone();
        string_version[6] = json!("1");
        let mut wrong_company_numeric = correct.clone();
        wrong_company_numeric[1] = json!("company-2");
        wrong_company_numeric[3] = json!(1);
        let mut wrong_assignment_null_role = correct.clone();
        wrong_assignment_null_role[3] = json!("assignment-2");
        wrong_assignment_null_role[5] = Value::Null;
        let mut wrong_user_string_version = correct.clone();
        wrong_user_string_version[4] = json!("user-2");
        wrong_user_string_version[6] = json!("1");
        let mut truncated = correct.clone();
        truncated.pop();
        let cases: Vec<(&str, Vec<Value>, u16, &str)> = vec![
            ("numeric-assignment", numeric_assignment, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("null-user", null_user, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("missing-role", missing_role, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("string-version", string_version, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-company-numeric-assignment", wrong_company_numeric, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("wrong-assignment-null-role", wrong_assignment_null_role, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("wrong-user-string-version", wrong_user_string_version, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("truncated-six-binds", truncated, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
        ];
        for (label, values, status_code, code) in cases {
            let (status, payload, seen) = transit_guard_attempt(
                "inventory_guard_attachment_owner_transit",
                Value::Array(values),
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, status_code, "{label}: {payload}");
            assert_eq!(payload["error"]["code"], code, "{label}: {payload}");
            assert!(payload.get("data").is_none(), "{label}: {payload}");
            assert!(seen.is_empty(), "{label}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_attachment_guard_without_inner_approval_fails_closed() {
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), true);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED", "{payload}");
        assert!(payload.get("data").is_none(), "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": false}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], false, "{payload}");
        let sql = payload["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(sql.starts_with("INSERT INTO command_assertions"), "{sql}");
        assert!(sql.contains("inventory_transit"), "{sql}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn non_transit_guard_still_requires_write_permission() {
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_counts",
                json!(["count-1", "company-1", 1]),
            ),
            (
                "inventory_guard_attachment_owner_transfers",
                json!(["transfer-1", "company-1", 3]),
            ),
            (
                "inventory_guard_no_lot_balance",
                json!(["lot-1", "warehouse-1"]),
            ),
        ];
        for (kind, values) in cases {
            let (status, payload, seen) =
                transit_guard_attempt(kind, values.clone(), "inventory.read,inventory.prepare")
                    .await;
            assert_eq!(status, 403, "{kind}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{kind}: {payload}"
            );
            assert!(seen.is_empty(), "{kind}: {seen:?}");
            let (status, payload, seen) = transit_guard_attempt(
                kind,
                values,
                "inventory.read,inventory.prepare,inventory.write",
            )
            .await;
            assert_eq!(status, 200, "{kind}: {payload}");
            assert_eq!(seen.len(), 1, "{kind}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn execute_and_write_kind_still_require_write_permission() {
        let write_body = r#"{"kind":"inventory_write_attachment_version_transit","values":[1700000000000,"transit-1",1]}"#;
        let (executor, seen) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let read_prepare = post_plan_actor(
            Some("https://acme.example.test"),
            write_body,
            None,
            "company-1",
            Some("inventory.read,inventory.prepare"),
        );
        let (status, payload) = planned_with(state.clone(), "acme", read_prepare).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_planned_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                None,
                write_body,
                None,
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                write_body,
                None,
                "company-1",
                Some("inventory.read,inventory.prepare,inventory.write"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "UPDATE inventory_transit SET version=version+1,updated_at=? WHERE id=? AND version=?",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let execute_body =
            r#"{"kind":"inventory_stmt_9","values":[5,10,"warehouse-1","product-1"]}"#;
        let (executor, seen) = make_executor(json!({"affected": 1}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let (status, payload) = executed_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                execute_body,
                Some("execute-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(backend_seen.lock().unwrap().is_empty());
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = executed_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                execute_body,
                Some("execute-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare,inventory.write"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(
            backend_seen.lock().unwrap().as_slice(),
            ["inventory_stmt_9"]
        );
    }

    #[tokio::test]
    async fn transit_parent_guard_requires_read_and_prepare_on_dedicated_kind_only() {
        let parent = "inventory_guard_attachment_owner_transfers_transit_parent";
        let values = json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]);
        let (status, payload, seen) =
            transit_guard_attempt(parent, values.clone(), "inventory.read,inventory.prepare").await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].contains(parent), "{seen:?}");
        let sql = payload["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(sql.contains("inventory_transfers"), "{sql}");
        assert!(sql.contains("inventory_transit"), "{sql}");
        assert!(sql.contains("awaiting_dispatch"), "{sql}");
        assert!(sql.contains("posted"), "{sql}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!([
                "transit-guard-key-1",
                "transit.dispatch",
                "transfer-1",
                "company-1",
                3,
                "transit-1",
                1,
                "branch-1",
                "branch-1",
                "assignment-1",
                "user-1",
                1
            ]),
            "{payload}"
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": false}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(parent, values.clone());
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], false, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1, "{seen:?}");
        assert!(seen.lock().unwrap()[0].contains(parent), "{seen:?}");
        for permissions in ["inventory.read", "inventory.prepare", "inventory.write"] {
            let (status, payload, seen) =
                transit_guard_attempt(parent, values.clone(), permissions).await;
            assert_eq!(status, 403, "{permissions}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{permissions}: {payload}"
            );
            assert!(seen.is_empty(), "{permissions}: {seen:?}");
        }
        let (status, payload, seen) = transit_guard_attempt(
            parent,
            json!(["transfer-1", "company-2", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        for bad in [
            json!(["transfer-1", "company-1", 3, 7, 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", "3", "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", "1", "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        ] {
            let (status, payload, seen) =
                transit_guard_attempt(parent, bad, "inventory.read,inventory.prepare").await;
            assert_eq!(status, 422, "{payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID",
                "{payload}"
            );
            assert!(seen.is_empty(), "{seen:?}");
        }
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 401, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_INVALID",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload, seen) = transit_guard_attempt(
            parent,
            values.clone(),
            "inventory.read,inventory.prepare,inventory.write",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].contains(parent), "{seen:?}");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_attachment_owner_transfers",
            json!(["transfer-1", "company-1", 3]),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_attachment_owner_transfers",
            values,
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
    }

    #[tokio::test]
    async fn transit_attachment_guard_wrong_assignment_user_and_stale_version_fail_closed() {
        for values in [
            json!(["transit-1", "company-1", 1, "assignment-2", "user-1", "warehouse_manager", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-2", "warehouse_manager", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 2]),
        ] {
            let (status, payload, seen) = transit_guard_attempt(
                "inventory_guard_attachment_owner_transit",
                values,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 403, "{payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{payload}"
            );
            assert!(payload.get("data").is_none(), "{payload}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_parent_guard_wrong_assignment_user_and_stale_version_fail_closed() {
        for values in [
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-2", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-2", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 2]),
        ] {
            let (status, payload, seen) = transit_guard_attempt(
                "inventory_guard_attachment_owner_transfers_transit_parent",
                values,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 403, "{payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{payload}"
            );
            assert!(payload.get("data").is_none(), "{payload}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_parent_guard_shape_and_ordering_fails_closed() {
        let parent = "inventory_guard_attachment_owner_transfers_transit_parent";
        let correct = vec![
            json!("transfer-1"),
            json!("company-1"),
            json!(3),
            json!("transit-1"),
            json!(1),
            json!("branch-1"),
            json!("branch-1"),
            json!("assignment-1"),
            json!("user-1"),
            json!(1),
        ];
        let mut string_version = correct.clone();
        string_version[9] = json!("1");
        let mut numeric_assignment = correct.clone();
        numeric_assignment[7] = json!(1);
        let mut null_user = correct.clone();
        null_user[8] = Value::Null;
        let mut wrong_branch = correct.clone();
        wrong_branch[5] = json!("branch-2");
        wrong_branch[6] = json!("branch-2");
        let mut numeric_branch = correct.clone();
        numeric_branch[5] = json!(1);
        let mut wrong_company_numeric = correct.clone();
        wrong_company_numeric[1] = json!("company-2");
        wrong_company_numeric[7] = json!(1);
        let mut malformed_transfer_version_wrong_company = correct.clone();
        malformed_transfer_version_wrong_company[1] = json!("company-2");
        malformed_transfer_version_wrong_company[2] = json!("3");
        let mut wrong_assignment_string_version = correct.clone();
        wrong_assignment_string_version[7] = json!("assignment-2");
        wrong_assignment_string_version[9] = json!("1");
        let truncated = vec![
            json!("transfer-1"),
            json!("company-2"),
            json!(3),
            json!("transit-1"),
            json!(1),
        ];
        let cases: Vec<(&str, Vec<Value>, u16, &str)> = vec![
            ("string-version", string_version, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("numeric-assignment", numeric_assignment, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("null-user", null_user, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-branch", wrong_branch, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("numeric-branch", numeric_branch, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-company-numeric-assignment", wrong_company_numeric, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("malformed-transfer-version-wrong-company", malformed_transfer_version_wrong_company, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-assignment-string-version", wrong_assignment_string_version, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("truncated-five-binds-wrong-company", truncated, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
        ];
        for (label, values, status_code, code) in cases {
            let (status, payload, seen) = transit_guard_attempt(
                parent,
                Value::Array(values),
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, status_code, "{label}: {payload}");
            assert_eq!(payload["error"]["code"], code, "{label}: {payload}");
            assert!(payload.get("data").is_none(), "{label}: {payload}");
            assert!(seen.is_empty(), "{label}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_parent_guard_company_route_requires_same_company() {
        let parent = "inventory_guard_attachment_owner_transfers_transit_parent";
        let body = guard_body(
            parent,
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1, "{seen:?}");
        assert!(seen.lock().unwrap()[0].contains(parent), "{seen:?}");
        let sql = payload["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(sql.contains("inventory_transit"), "{sql}");
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-2",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let substituted = guard_body(
            parent,
            json!(["transfer-1", "company-2", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &substituted,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    fn header_map(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn stamped_headers() -> HeaderMap {
        header_map(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-permissions", "inventory.read"),
            ("x-erpx-context-modules", "inventory"),
        ])
    }

    #[test]
    fn headers_or_session_keeps_header_validation_when_stamped() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let built = ActorScope::from_headers_or_session(
            &stamped_headers(),
            branch.clone(),
            Some(test_actor()),
        )
        .unwrap();
        assert_eq!(built.user, "user-1");
        let mut missing_modules = stamped_headers();
        missing_modules.remove("x-erpx-context-modules");
        let error = ActorScope::from_headers_or_session(
            &missing_modules,
            branch.clone(),
            Some(test_actor()),
        )
        .unwrap_err();
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
        let mut duplicated = stamped_headers();
        duplicated.append(
            HeaderName::from_static("x-erpx-context-user"),
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "user-2",
            ),
        );
        let error =
            ActorScope::from_headers_or_session(&duplicated, branch, Some(test_actor())).unwrap_err();
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
    }

    #[test]
    fn headers_or_session_derives_actor_from_session_without_owner_headers() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let built =
            ActorScope::from_headers_or_session(&HeaderMap::new(), branch.clone(), Some(test_actor()))
                .unwrap();
        assert_eq!(built.assignment, "assignment-1");
        assert_eq!(built.revision, 2);
        let cas_headers = header_map(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let built =
            ActorScope::from_headers_or_session(&cas_headers, branch.clone(), Some(test_actor()))
                .unwrap();
        assert_eq!(built.company, "company-1");
        let stale = header_map(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let error =
            ActorScope::from_headers_or_session(&stale, branch.clone(), Some(test_actor()))
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let partial = header_map(&[("x-erpx-context-revision", "2")]);
        let error =
            ActorScope::from_headers_or_session(&partial, branch, Some(test_actor())).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn headers_or_session_without_session_stays_unauthenticated() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let error =
            ActorScope::from_headers_or_session(&HeaderMap::new(), branch, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
    }
}
