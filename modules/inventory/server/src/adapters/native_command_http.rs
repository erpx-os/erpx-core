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
use crate::domain::native_command::{ActorScope, changed, unauthenticated};
mod guard;
mod plan;
mod router;

pub use router::{native_command_router, native_command_router_with_plan_executor, native_company_command_router, native_company_command_router_with_plan_executor, native_company_command_router_with_plan_executor_and_origins};

#[cfg(test)]
mod tests;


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
