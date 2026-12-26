//! Native Records registry HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded module
//! path and strict list/page query. Normal Account session resolution, selected
//! Company/branch/department scope, current IAM authority, cross-owner row
//! admission and the serializable read-only owner unit remain composition
//! responsibilities behind [`RecordsRegistryHttpBackend`].
use crate::domain::record_context::valid_module;
use crate::domain::record_registry::RegistryQuery;
use crate::domain::record_social::{
    AddPrincipalMentionInput, SuggestionDecisionInput, SuggestionInput, decision_input_invalid,
    mention_input_invalid, suggestion_input_invalid, validate_decision_input,
    validate_mention_input, validate_suggestion_input,
};
use crate::domain::record_write::{
    ArchiveRecordInput, CreateRecordInput, MAX_SAFE, ReferenceRecordInput, TransitionRecordInput,
    UpdateRecordInput,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{any, get, patch, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type RecordsRegistryHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum RecordsRegistryHttpCommand {
    List {
        module_id: String,
        section_id: String,
    },
    Page {
        module_id: String,
        section_id: String,
        q: Option<String>,
        cursor: Option<String>,
    },
    Create {
        module_id: String,
        input: CreateRecordInput,
        key: String,
    },
    Update {
        module_id: String,
        record_id: String,
        input: UpdateRecordInput,
        key: String,
    },
    Archive {
        module_id: String,
        record_id: String,
        input: ArchiveRecordInput,
        key: String,
    },
    Reference {
        module_id: String,
        record_id: String,
        input: ReferenceRecordInput,
        key: String,
    },
    Mention {
        module_id: String,
        record_id: String,
        input: AddPrincipalMentionInput,
        key: CommandKey,
    },
    RequestSuggestion {
        module_id: String,
        record_id: String,
        input: SuggestionInput,
        key: CommandKey,
    },
    DecideSuggestion {
        module_id: String,
        record_id: String,
        suggestion_id: String,
        input: SuggestionDecisionInput,
        key: CommandKey,
    },
    Transition {
        module_id: String,
        record_id: String,
        input: TransitionRecordInput,
        key: String,
    },
}

pub struct RecordsRegistryHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: RecordsRegistryHttpCommand,
}

#[derive(Clone, Debug)]
pub struct RecordsRegistryHttpResponse {
    /// Owner list/page data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl RecordsRegistryHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, module or permission.
pub trait RecordsRegistryHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: RecordsRegistryHttpRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, RecordsRegistryHttpResponse>;
}

/// Actor facts for a single-record row read, carried by the TypeScript
/// bridge as a sibling `actorContext` field (never a bind). These are
/// claims to be rechecked by the composition gate, never a grant by
/// themselves. `scope_kind`/`expires_at` are optional on the wire; the
/// composition port derives its defaults when they are absent.
#[derive(Clone, Debug)]
pub struct RecordPointActor {
    pub user_id: String,
    pub assignment_id: String,
    pub assignment_version: Option<i64>,
    pub authority_revision: Option<i64>,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    pub scope_kind: Option<String>,
    pub expires_at: Option<i64>,
    pub session_id: Option<String>,
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    /// Absent is TS undefined (skip); null is TS null; a number is
    /// the captured emergency expiry.
    pub emergency_until: Option<Option<i64>>,
}

/// Composition-owned point-read gate for the single-record row kinds
/// (`records_rd_workspace_record_company`/`_branch`/`_department`).
/// The handler invokes it before returning the planned statement; a
/// denial or probe failure propagates with its kind/code/message intact
/// through [`error_response`]. When no port is mounted, row kinds fail
/// closed. Implementations must stay read-only and idempotent-safe:
/// the TypeScript gate chain may already have run the same probes.
pub trait RecordPointGatePort: Send + Sync {
    fn authorize_point<'a>(
        &'a self,
        slug: &'a str,
        actor: RecordPointActor,
        module_id: &'a str,
        id: &'a str,
    ) -> RecordsRegistryHttpFuture<'a, ()>;
}

pub struct RecordPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [Value],
    pub actor: Option<RecordPointActor>,
}

pub trait RecordPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: RecordPlanExecuteRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, Value>;
}

pub struct RecordsRegistryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn RecordsRegistryHttpBackend>,
}

struct RecordsRegistryHttpState {
    targets: BTreeMap<(String, String), RecordsRegistryHttpTarget>,
    point_gate: Option<Arc<dyn RecordPointGatePort>>,
    plan_executor: Option<Arc<dyn RecordPlanExecutePort>>,
}

const QUERY_LIMIT: usize = 4_096;
const PLAN_BODY_LIMIT: usize = 1024 * 1024;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    crate::domain::record_registry::request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "RECORDS_REGISTRY_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn point_gate_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_POINT_GATE_UNAVAILABLE",
        "The Records point gate is unavailable.",
    )
}

/// The single-record row kinds gated by [`RecordPointGatePort`].
fn row_kind(kind: &str) -> bool {
    use crate::adapters::native_records_read_sql::{
        RD_WORKSPACE_RECORD_BRANCH, RD_WORKSPACE_RECORD_COMPANY, RD_WORKSPACE_RECORD_DEPARTMENT,
    };
    matches!(
        kind,
        RD_WORKSPACE_RECORD_COMPANY | RD_WORKSPACE_RECORD_BRANCH | RD_WORKSPACE_RECORD_DEPARTMENT
    )
}

fn point_actor_required<'v>(
    object: &'v serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'v str, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)
}
fn point_actor_optional_text(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .map(Some)
            .ok_or_else(malformed),
    }
}
fn point_actor_optional_int(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<i64>, BusinessError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or_else(malformed),
    }
}
fn point_actor_emergency_until(
    object: &serde_json::Map<String, Value>,
) -> Result<Option<Option<i64>>, BusinessError> {
    match object.get("emergencyUntil") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(value) => value.as_i64().map(|v| Some(Some(v))).ok_or_else(malformed),
    }
}
fn point_actor_list(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Vec<String>, BusinessError> {
    let values = object
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .ok_or_else(malformed)
        })
        .collect()
}

/// Strictly validate the sibling `actorContext` object. Missing or
/// mistyped required facts fail closed as malformed; the two version
/// facts and the scope/expiry facts may be null or absent.
fn point_actor(value: &Value) -> Result<RecordPointActor, BusinessError> {
    let object = value.as_object().ok_or_else(malformed)?;
    Ok(RecordPointActor {
        user_id: point_actor_required(object, "userId")?.to_owned(),
        assignment_id: point_actor_required(object, "assignmentId")?.to_owned(),
        assignment_version: point_actor_optional_int(object, "assignmentVersion")?,
        authority_revision: point_actor_optional_int(object, "authorityRevision")?,
        role: point_actor_required(object, "role")?.to_owned(),
        company_id: point_actor_required(object, "companyId")?.to_owned(),
        branch_id: point_actor_optional_text(object, "branchId")?,
        department_id: point_actor_optional_text(object, "departmentId")?,
        modules: point_actor_list(object, "modules")?,
        permissions: point_actor_list(object, "permissions")?,
        scope_kind: point_actor_optional_text(object, "scopeKind")?,
        expires_at: point_actor_optional_int(object, "expiresAt")?,
        session_id: point_actor_optional_text(object, "sessionId")?,
        identity_version: point_actor_optional_int(object, "identityVersion")?,
        role_revision: point_actor_optional_int(object, "roleRevision")?,
        hr_appointment_version: point_actor_optional_int(object, "hrAppointmentVersion")?,
        emergency_until: point_actor_emergency_until(object)?,
    })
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
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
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
    let status = if error.code == "REQUEST_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status(error.kind)
    };
    (
        status,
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
/// Resolve an allow-listed owner statement. Reads and guard conditions share
/// the plan route; unknown kinds and writes are never resolvable.
fn planned_statement(kind: &str) -> Option<(&'static str, usize)> {
    if let Some(read) = crate::adapters::native_records_read_sql::read_statement(kind) {
        return Some((read.sql, read.bind_count));
    }
    crate::adapters::native_records_guard_sql::guard_statement(kind)
        .map(|guard| (guard.condition, guard.bind_count))
}

fn with_executed(mut data: Value, executed: Value) -> Result<Value, BusinessError> {
    let unavailable = crate::adapters::record_plan_execute::unavailable;
    let Value::Object(object) = &mut data else {
        return Err(unavailable());
    };
    match executed {
        Value::Array(rows) => {
            if rows.len() > crate::adapters::record_plan_execute::MAX_ROWS
                || !rows.iter().all(Value::is_object)
            {
                return Err(unavailable());
            }
            object.insert("rows".to_owned(), Value::Array(rows));
        }
        Value::Object(values) => {
            if let Some(rows) = values.get("rows") {
                let valid = rows.as_array().is_some_and(|items| {
                    items.len() <= crate::adapters::record_plan_execute::MAX_ROWS
                        && items.iter().all(Value::is_object)
                });
                if !valid {
                    return Err(unavailable());
                }
            }
            if let Some(affected) = values.get("affected")
                && !affected.is_number()
            {
                return Err(unavailable());
            }
            object.extend(values);
        }
        _ => return Err(unavailable()),
    }
    Ok(data)
}

/// Render a Talent source-scope fragment from its nine planned binds
/// `[company, branch, department, assignment, user, role, assignment, user,
/// role]`. Branch/department may be null; company and both assignment
/// triples must be non-empty strings and the two triples must agree.
/// Anything else fails closed (`None`).
fn talent_source_scope_from_values(
    values: &[Value],
    surface: crate::adapters::talent_record_scope::TalentRecordScopeSurface,
    permitted: bool,
) -> Option<crate::adapters::talent_record_scope::TalentSourceReadScope> {
    use crate::adapters::talent_record_scope::{
        TALENT_SOURCE_SCOPE_BIND_COUNT, TalentRecordScopeActor, talent_source_read_scope,
    };
    if values.len() != TALENT_SOURCE_SCOPE_BIND_COUNT {
        return None;
    }
    fn text(value: &Value) -> Option<Option<&str>> {
        if value.is_null() {
            Some(None)
        } else {
            value.as_str().map(Some)
        }
    }
    fn required(values: &[Value], index: usize) -> Option<&str> {
        text(&values[index])?.filter(|value| !value.is_empty())
    }
    let actor = TalentRecordScopeActor {
        company_id: Some(required(values, 0)?),
        branch_id: text(&values[1])?,
        department_id: text(&values[2])?,
        assignment_id: required(values, 3)?,
        user_id: required(values, 4)?,
        role: required(values, 5)?,
    };
    if required(values, 6)? != actor.assignment_id
        || required(values, 7)? != actor.user_id
        || required(values, 8)? != actor.role
    {
        return None;
    }
    Some(talent_source_read_scope(&actor, surface, permitted))
}

/// Render a Talent workspace-record point read from its planned binds: the
/// source probe `[id]` (1) or the scoped read `[id, ...sourceArgs]` (10; the
/// nine actor binds are validated exactly as the fragment binds, with the
/// record id additionally required non-empty). Anything else fails closed
/// (`None`); mode gating and `checkPurchasedCapability` stay caller-side.
fn talent_workspace_record_point_from_values(
    kind: &str,
    values: &[Value],
) -> Option<(String, usize)> {
    use crate::adapters::talent_record_scope::{
        RD_TALENT_WORKSPACE_RECORD_SOURCE, TALENT_WORKSPACE_RECORD_READ_BIND_COUNT,
        TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT, TalentRecordScopeActor,
        talent_workspace_record_read_kind, talent_workspace_record_read_sql,
        talent_workspace_record_source_sql,
    };
    if kind == RD_TALENT_WORKSPACE_RECORD_SOURCE {
        if values.len() != TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT
            || values[0].as_str().is_none_or(|value| value.is_empty())
        {
            return None;
        }
        return Some((
            talent_workspace_record_source_sql(),
            TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT,
        ));
    }
    let permitted = talent_workspace_record_read_kind(kind)?;
    if values.len() != TALENT_WORKSPACE_RECORD_READ_BIND_COUNT
        || values[0].as_str().is_none_or(|value| value.is_empty())
    {
        return None;
    }
    fn text(value: &Value) -> Option<Option<&str>> {
        if value.is_null() {
            Some(None)
        } else {
            value.as_str().map(Some)
        }
    }
    fn required(values: &[Value], index: usize) -> Option<&str> {
        text(&values[index])?.filter(|value| !value.is_empty())
    }
    let actor = TalentRecordScopeActor {
        company_id: Some(required(values, 1)?),
        branch_id: text(&values[2])?,
        department_id: text(&values[3])?,
        assignment_id: required(values, 4)?,
        user_id: required(values, 5)?,
        role: required(values, 6)?,
    };
    if required(values, 7)? != actor.assignment_id
        || required(values, 8)? != actor.user_id
        || required(values, 9)? != actor.role
    {
        return None;
    }
    Some((
        talent_workspace_record_read_sql(&actor, permitted),
        TALENT_WORKSPACE_RECORD_READ_BIND_COUNT,
    ))
}

/// Render a Manufacturing source-scope fragment from its eight planned
/// binds `[department, branch, branch, assignment, user, role, assignment,
/// modules_json]` when enforced, or no binds when unenforced (the TS
/// `{where:"TRUE",args:[]}` answer, so the planner's bind-count check
/// sees `values.len() == scope.args.len()` in both modes). Department and
/// branch may be null and the branch pair must agree; assignment, user,
/// role and modules JSON must be non-empty strings and the assignment
/// repeat must agree. Anything else fails closed (`None`).
fn manufacturing_source_scope_from_values(
    values: &[Value],
    surface: crate::adapters::manufacturing_record_scope::ManufacturingRecordScopeSurface,
    enforced: bool,
) -> Option<crate::adapters::manufacturing_record_scope::ManufacturingSourceReadScope> {
    use crate::adapters::manufacturing_record_scope::{
        MANUFACTURING_SOURCE_SCOPE_BIND_COUNT, ManufacturingRecordScopeActor,
        manufacturing_source_read_scope,
    };
    if !enforced {
        if !values.is_empty() {
            return None;
        }
        let actor = ManufacturingRecordScopeActor {
            department_id: None,
            branch_id: None,
            assignment_id: "",
            user_id: "",
            role: "",
            modules_json: "",
        };
        return Some(manufacturing_source_read_scope(&actor, surface, false));
    }
    fn text(value: &Value) -> Option<Option<&str>> {
        if value.is_null() {
            Some(None)
        } else {
            value.as_str().map(Some)
        }
    }
    fn required(values: &[Value], index: usize) -> Option<&str> {
        text(&values[index])?.filter(|value| !value.is_empty())
    }
    if values.len() != MANUFACTURING_SOURCE_SCOPE_BIND_COUNT {
        return None;
    }
    let actor = ManufacturingRecordScopeActor {
        department_id: text(&values[0])?,
        branch_id: text(&values[1])?,
        assignment_id: required(values, 3)?,
        user_id: required(values, 4)?,
        role: required(values, 5)?,
        modules_json: required(values, 7)?,
    };
    if text(&values[2])? != actor.branch_id || required(values, 6)? != actor.assignment_id {
        return None;
    }
    Some(manufacturing_source_read_scope(&actor, surface, true))
}

/// Render the Field Service partition fragment from its planned binds:
/// the kind binds nothing (`values` must be empty, exactly as the
/// retired TypeScript `args: []`); the holding slug/company resolution
/// already ran in [`plan_read`] via the registered target, and the
/// caller-side company reaches the route only through that resolution.
/// Anything else fails closed (`None`).
fn field_service_source_fragment_from_values(
    kind: &str,
    values: &[Value],
) -> Option<crate::adapters::field_service_record_scope::FieldServiceSourceReadScope> {
    use crate::adapters::field_service_record_scope::field_service_source_scope_fragment;
    let scope = field_service_source_scope_fragment(kind)?;
    if !values.is_empty() {
        return None;
    }
    Some(scope)
}

/// Render the Field workspace-record point probe from its planned binds
/// `[id]`: exactly one non-empty string bind, mirroring the Talent
/// source-probe validation. Anything else fails closed (`None`).
fn field_workspace_record_probe_from_values(
    kind: &str,
    values: &[Value],
) -> Option<(&'static str, usize)> {
    use crate::adapters::field_service_record_scope::{
        FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT, field_workspace_record_probe_sql,
        is_field_workspace_record_probe_kind,
    };
    if !is_field_workspace_record_probe_kind(kind) {
        return None;
    }
    if values.len() != FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT
        || values[0].as_str().is_none_or(|value| value.is_empty())
    {
        return None;
    }
    Some((
        field_workspace_record_probe_sql(),
        FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT,
    ))
}

fn bind_eq(values: &[Value], index: usize, expected: &str) -> bool {
    values.get(index).and_then(Value::as_str) == Some(expected)
}

fn bind_opt_eq(values: &[Value], index: usize, expected: Option<&str>) -> bool {
    match values.get(index) {
        Some(Value::Null) => expected.is_none(),
        Some(value) => value.as_str() == expected,
        None => false,
    }
}

fn actor_bindings_consistent(
    kind: &str,
    values: &[Value],
    actor: &RecordPointActor,
) -> Result<(), BusinessError> {
    use crate::adapters::native_records_read_sql::{
        RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST, RD_EMPLOYEE_REQUEST_CHILDREN,
        RD_EMPLOYEE_REQUEST_EVENTS, RD_EMPLOYEE_REQUEST_ROW, RD_FLOW_ROUTING_DEFINITIONS_REQUEST,
        RD_FLOW_ROUTING_WORKFLOW_REQUESTS, RD_SOURCE_POLICY_ASSIGNMENT_GRANT,
        RD_WORKFLOW_DOCUMENT_PAGE_RECORD, RD_WORKFLOW_DOCUMENT_PAGE_REQUEST,
        RD_WORKFLOW_DOCUMENT_RECORD, RD_WORKFLOW_DOCUMENT_REQUEST, RD_WORKSPACE_RECORD_BRANCH,
        RD_WORKSPACE_RECORD_COMPANY, RD_WORKSPACE_RECORD_DEPARTMENT,
        RD_WORKSPACE_SEARCH_CLOCK_BRANCH, RD_WORKSPACE_SEARCH_CLOCK_COMPANY,
        RD_WORKSPACE_SEARCH_CLOCK_DEPARTMENT, RD_WORKSPACE_SEARCH_NOCLOCK_BRANCH,
        RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY, RD_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT,
    };
    let ok = if crate::adapters::talent_record_scope::talent_source_scope_fragment_kind(kind)
        .is_some()
    {
        bind_eq(values, 0, &actor.company_id)
            && bind_opt_eq(values, 1, actor.branch_id.as_deref())
            && bind_opt_eq(values, 2, actor.department_id.as_deref())
            && bind_eq(values, 3, &actor.assignment_id)
            && bind_eq(values, 4, &actor.user_id)
            && bind_eq(values, 5, &actor.role)
            && bind_eq(values, 6, &actor.assignment_id)
            && bind_eq(values, 7, &actor.user_id)
            && bind_eq(values, 8, &actor.role)
    } else if crate::adapters::talent_record_scope::talent_workspace_record_read_kind(kind)
        .is_some()
    {
        bind_eq(values, 1, &actor.company_id)
            && bind_opt_eq(values, 2, actor.branch_id.as_deref())
            && bind_opt_eq(values, 3, actor.department_id.as_deref())
            && bind_eq(values, 4, &actor.assignment_id)
            && bind_eq(values, 5, &actor.user_id)
            && bind_eq(values, 6, &actor.role)
            && bind_eq(values, 7, &actor.assignment_id)
            && bind_eq(values, 8, &actor.user_id)
            && bind_eq(values, 9, &actor.role)
    } else if crate::adapters::manufacturing_record_scope::manufacturing_source_scope_fragment_kind(
        kind,
    )
    .is_some()
    {
        values.is_empty()
            || (bind_opt_eq(values, 0, actor.department_id.as_deref())
                && bind_opt_eq(values, 1, actor.branch_id.as_deref())
                && bind_opt_eq(values, 2, actor.branch_id.as_deref())
                && bind_eq(values, 3, &actor.assignment_id)
                && bind_eq(values, 4, &actor.user_id)
                && bind_eq(values, 5, &actor.role)
                && bind_eq(values, 6, &actor.assignment_id)
                && values
                    .get(7)
                    .and_then(Value::as_str)
                    .and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
                    .is_some_and(|modules| modules == actor.modules))
    } else if kind == RD_SOURCE_POLICY_ASSIGNMENT_GRANT {
        bind_eq(values, 0, &actor.assignment_id)
            && bind_eq(values, 1, &actor.company_id)
            && bind_eq(values, 2, &actor.user_id)
            && bind_eq(values, 3, &actor.role)
            && values.get(4).and_then(Value::as_i64).is_some()
            && values.get(4).and_then(Value::as_i64) == values.get(5).and_then(Value::as_i64)
    } else if kind == crate::adapters::native_records_guard_sql::GUARD_SOURCE_POLICY_PMS_RECORD {
        bind_eq(values, 1, &actor.company_id)
            && bind_eq(values, 3, &actor.user_id)
            && bind_eq(values, 4, &actor.assignment_id)
    } else if matches!(
        kind,
        crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION
            | crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_OWNER_VERSION
    ) {
        bind_eq(values, 1, &actor.company_id)
    } else if matches!(
        kind,
        RD_WORKSPACE_RECORD_COMPANY
            | RD_WORKSPACE_RECORD_BRANCH
            | RD_WORKSPACE_RECORD_DEPARTMENT
    ) {
        bind_eq(values, 2, &actor.company_id)
            && (kind != RD_WORKSPACE_RECORD_BRANCH
                || bind_opt_eq(values, 3, actor.branch_id.as_deref()))
            && (kind != RD_WORKSPACE_RECORD_DEPARTMENT
                || bind_opt_eq(values, 3, actor.department_id.as_deref()))
    } else if matches!(
        kind,
        RD_EMPLOYEE_REQUEST_ROW
            | RD_EMPLOYEE_REQUEST_EVENTS
            | RD_EMPLOYEE_REQUEST_CHILDREN
            | RD_FLOW_ROUTING_DEFINITIONS_REQUEST
    ) {
        bind_eq(values, 1, &actor.company_id)
    } else if matches!(
        kind,
        RD_WORKFLOW_DOCUMENT_REQUEST
            | RD_WORKFLOW_DOCUMENT_RECORD
            | RD_WORKFLOW_DOCUMENT_PAGE_REQUEST
            | RD_WORKFLOW_DOCUMENT_PAGE_RECORD
            | RD_FLOW_ROUTING_WORKFLOW_REQUESTS
            | RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST
            | RD_WORKSPACE_SEARCH_CLOCK_COMPANY
            | RD_WORKSPACE_SEARCH_CLOCK_BRANCH
            | RD_WORKSPACE_SEARCH_CLOCK_DEPARTMENT
            | RD_WORKSPACE_SEARCH_NOCLOCK_COMPANY
            | RD_WORKSPACE_SEARCH_NOCLOCK_BRANCH
            | RD_WORKSPACE_SEARCH_NOCLOCK_DEPARTMENT
    ) {
        bind_eq(values, 0, &actor.company_id)
    } else {
        true
    };
    if ok {
        Ok(())
    } else {
        Err(malformed())
    }
}

async fn plan_read(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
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
        let bytes = to_bytes(request.into_body(), PLAN_BODY_LIMIT)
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
        if object.contains_key("runtimePredicate") || object.contains_key("moduleCount") {
            return Err(malformed());
        }
        let actor_context = match object.get("actorContext") {
            None | Some(Value::Null) => return Err(malformed()),
            Some(value) => point_actor(value)?,
        };
        let (sql, bind_count) = if let Some((surface, permitted)) =
            crate::adapters::talent_record_scope::talent_source_scope_fragment_kind(kind)
        {
            let scope = talent_source_scope_from_values(&values, surface, permitted)
                .ok_or_else(malformed)?;
            (scope.where_clause, scope.args.len())
        } else if let Some((sql, bind_count)) =
            talent_workspace_record_point_from_values(kind, &values)
        {
            (sql, bind_count)
        } else if let Some((surface, enforced)) =
            crate::adapters::manufacturing_record_scope::manufacturing_source_scope_fragment_kind(
                kind,
            )
        {
            let scope = manufacturing_source_scope_from_values(&values, surface, enforced)
                .ok_or_else(malformed)?;
            (scope.where_clause, scope.args.len())
        } else if let Some(scope) = field_service_source_fragment_from_values(kind, &values) {
            (scope.where_clause, scope.args.len())
        } else if let Some((sql, bind_count)) =
            field_workspace_record_probe_from_values(kind, &values)
        {
            (sql.to_string(), bind_count)
        } else if crate::adapters::native_records_read_sql::is_fragment_read(kind) {
            return Err(malformed());
        } else {
            let (sql, bind_count) = planned_statement(kind).ok_or_else(malformed)?;
            (sql.to_string(), bind_count)
        };
        if values.len() != bind_count {
            return Err(malformed());
        }
        actor_bindings_consistent(kind, &values, &actor_context)?;
        if row_kind(kind) {
            // Single-record row kinds are point-gated: an actor context is
            // required, and the composition gate must authorize
            // (moduleId, id) before the planned statement is returned.
            // A missing port fails closed; a gate error propagates with
            // its kind/code/message intact via error_response.
            if values.len() < 2 {
                return Err(malformed());
            }
            let module_id = values[0]
                .as_str()
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?;
            let id = values[1]
                .as_str()
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?;
            let actor = actor_context.clone();
            let gate = state.point_gate.as_ref().ok_or_else(point_gate_unavailable)?;
            gate.authorize_point(&slug, actor, module_id, id).await?;
        }
        let fragment_only = crate::adapters::record_plan_execute::is_fragment_kind(kind);
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        if !fragment_only {
            if let Some(executor) = &state.plan_executor {
                let executed = executor
                    .execute_plan(RecordPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &slug,
                        headers: &headers,
                        kind,
                        sql: &sql,
                        values: &values,
                        actor: Some(actor_context.clone()),
                    })
                    .await?;
                data = with_executed(data, executed)?;
            }
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

fn target<'a>(
    state: &'a RecordsRegistryHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RecordsRegistryHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(malformed)?;
                let low = bytes
                    .get(index + 2)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(malformed)?;
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            value => {
                out.push(value);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

fn query_values(
    query: Option<&str>,
    allow_expected_version: bool,
) -> Result<BTreeMap<String, String>, BusinessError> {
    let raw = query.unwrap_or_default();
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut values = BTreeMap::new();
    for pair in raw.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
        let key = percent_decode(key)?;
        let value = percent_decode(value)?;
        let allowed = matches!(key.as_str(), "paged" | "section" | "q" | "cursor")
            || (allow_expected_version && key == "expectedVersion");
        if !allowed || values.insert(key, value).is_some() {
            return Err(malformed());
        }
    }
    Ok(values)
}

fn command(
    module_id: &str,
    values: &BTreeMap<String, String>,
) -> Result<RecordsRegistryHttpCommand, BusinessError> {
    if !valid_module(module_id) {
        return Err(missing());
    }
    let section_id = values
        .get("section")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    match values.get("paged").map(String::as_str) {
        None => {
            if values.contains_key("q") || values.contains_key("cursor") {
                return Err(malformed());
            }
            RegistryQuery::list(module_id, section_id)?;
            Ok(RecordsRegistryHttpCommand::List {
                module_id: module_id.to_owned(),
                section_id: section_id.clone(),
            })
        }
        Some("1") => {
            let query = RegistryQuery::page(
                module_id,
                section_id,
                values.get("q").map(String::as_str),
                values.get("cursor").map(String::as_str),
            )?;
            Ok(RecordsRegistryHttpCommand::Page {
                module_id: query.module_id().to_owned(),
                section_id: query.section_id().to_owned(),
                q: query.q().map(str::to_owned),
                cursor: query.cursor().map(str::to_owned),
            })
        }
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

/// Next derived OPTIONS as 204 + `Allow` for the retired collection route.
/// Keep that contract on the native entry so browser preflights do not change.
/// Axum's `get` already serves HEAD with the body removed.
async fn collection_options() -> Response {
    options_response("GET, HEAD, OPTIONS, POST")
}

async fn record_options() -> Response {
    options_response("DELETE, GET, HEAD, OPTIONS, PATCH")
}

async fn command_options() -> Response {
    options_response("OPTIONS, POST")
}

async fn read_action_body<T: serde::de::DeserializeOwned>(
    request: Request,
) -> Result<T, BusinessError> {
    let public = request
        .headers()
        .get("x-erpx-api-transport")
        .is_some_and(|value| value == "public");
    let bytes = to_bytes(request.into_body(), 64 * 1024)
        .await
        .map_err(|_| {
            if public {
                BusinessError::invalid("REQUEST_TOO_LARGE", "This record is too large.")
            } else {
                malformed()
            }
        })?;
    serde_json::from_slice(&bytes).map_err(|_| malformed())
}

fn options_response(allow: &'static str) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    response
}

pub fn records_registry_http_router(
    targets: Vec<RecordsRegistryHttpTarget>,
) -> Result<Router, BusinessError> {
    records_registry_http_router_with_point_gate(targets, None)
}

/// Mount with a composition point gate for the single-record row kinds.
/// Without a gate, row-kind plans fail closed (503); all other kinds are
/// unaffected.
pub fn records_registry_http_router_with_point_gate(
    targets: Vec<RecordsRegistryHttpTarget>,
    point_gate: Option<Arc<dyn RecordPointGatePort>>,
) -> Result<Router, BusinessError> {
    records_registry_http_router_with_plan_executor(targets, point_gate, None)
}

pub fn records_registry_http_router_with_plan_executor(
    targets: Vec<RecordsRegistryHttpTarget>,
    point_gate: Option<Arc<dyn RecordPointGatePort>>,
    plan_executor: Option<Arc<dyn RecordPlanExecutePort>>,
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
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/records/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}",
            get(read_registry)
                .post(create_record)
                .options(collection_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}",
            patch(update_record)
                .delete(delete_record)
                .options(record_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}/references",
            post(add_reference).options(command_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}/mentions",
            any(|| async { StatusCode::METHOD_NOT_ALLOWED })
                .post(add_mention)
                .options(command_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}/suggestions",
            any(|| async { StatusCode::METHOD_NOT_ALLOWED })
                .post(add_suggestion)
                .options(command_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}/suggestions/{suggestion_id}",
            any(|| async { StatusCode::METHOD_NOT_ALLOWED })
                .post(decide_suggestion)
                .options(command_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}/transition",
            post(transition_record).options(command_options),
        )
        .with_state(Arc::new(RecordsRegistryHttpState {
            targets: configured,
            point_gate,
            plan_executor,
        })))
}

async fn read_registry(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let values = query_values(request.uri().query(), false)?;
        let command = command(&module_id, &values)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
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

async fn create_record(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Provide a command key to create this record.",
                )
            })?;
        CommandKey::new(key.to_owned()).map_err(|_| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Provide a command key to create this record.",
            )
        })?;
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(BusinessError::invalid(
                "JSON_REQUIRED",
                "Submit the record as JSON.",
            ));
        }
        if !valid_module(&module_id) {
            return Err(missing());
        }
        let bytes = to_bytes(request.into_body(), 64 * 1024)
            .await
            .map_err(|_| malformed())?;
        let input: CreateRecordInput = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsRegistryHttpCommand::Create {
                    module_id,
                    input,
                    key: key.to_owned(),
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

async fn delete_record(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Provide a command key to archive this record.",
                )
            })?;
        CommandKey::new(key.to_owned()).map_err(|_| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Provide a command key to archive this record.",
            )
        })?;
        if !valid_module(&module_id) || !crate::domain::record_context::valid_id(&record_id) {
            return Err(missing());
        }
        let values = query_values(query.as_deref(), true)?;
        if values.len() != 1 {
            return Err(malformed());
        }
        let expected_version = values
            .get("expectedVersion")
            .ok_or_else(malformed)?
            .parse::<i64>()
            .map_err(|_| malformed())?;
        if !(1..=MAX_SAFE).contains(&expected_version) {
            return Err(malformed());
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsRegistryHttpCommand::Archive {
                    module_id,
                    record_id,
                    input: ArchiveRecordInput { expected_version },
                    key: key.to_owned(),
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

async fn add_reference(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Provide a command key to add this reference.",
                )
            })?;
        CommandKey::new(key.to_owned()).map_err(|_| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Provide a command key to add this reference.",
            )
        })?;
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(BusinessError::invalid(
                "JSON_REQUIRED",
                "Submit the reference as JSON.",
            ));
        }
        if !valid_module(&module_id) || !crate::domain::record_context::valid_id(&record_id) {
            return Err(missing());
        }
        let input: ReferenceRecordInput = read_action_body(request).await?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsRegistryHttpCommand::Reference {
                    module_id,
                    record_id,
                    input,
                    key: key.to_owned(),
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

async fn add_mention(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if !valid_module(&module_id) || !crate::domain::record_context::valid_id(&record_id) {
            return Err(missing());
        }
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Provide a command key to add this mention.",
                )
            })?;
        let key = CommandKey::new(key.to_owned()).map_err(|_| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Provide a command key to add this mention.",
            )
        })?;
        let input = read_action_body(request).await.map_err(|error| {
            if error.code == "REQUEST_TOO_LARGE" {
                error
            } else {
                mention_input_invalid()
            }
        })?;
        validate_mention_input(&input)?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsRegistryHttpCommand::Mention {
                    module_id,
                    record_id,
                    input,
                    key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => {
            let mut response = bounded(serde_json::json!({"data": reply.data}));
            *response.status_mut() = StatusCode::CREATED;
            response
        }
        Err(error) => error_response(error),
    }
}

async fn add_suggestion(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    write_suggestion(state, slug, module_id, record_id, None, request).await
}

async fn decide_suggestion(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id, suggestion_id)): Path<(String, String, String, String)>,
    request: Request,
) -> Response {
    write_suggestion(
        state,
        slug,
        module_id,
        record_id,
        Some(suggestion_id),
        request,
    )
    .await
}

async fn write_suggestion(
    state: Arc<RecordsRegistryHttpState>,
    slug: String,
    module_id: String,
    record_id: String,
    suggestion_id: Option<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let status = if suggestion_id.is_some() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let valid_id = crate::domain::record_context::valid_id;
        if !valid_module(&module_id)
            || !valid_id(&record_id)
            || suggestion_id.as_deref().is_some_and(|id| !valid_id(id))
        {
            return Err(missing());
        }
        let key_message = if suggestion_id.is_some() {
            "Provide a command key to decide this suggestion."
        } else {
            "Provide a command key to request this suggestion."
        };
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", key_message))?;
        let key = CommandKey::new(key.to_owned())
            .map_err(|_| BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", key_message))?;
        let invalid = if suggestion_id.is_some() {
            decision_input_invalid
        } else {
            suggestion_input_invalid
        };
        let input_error = |error: BusinessError| {
            if error.code == "REQUEST_TOO_LARGE" {
                error
            } else {
                invalid()
            }
        };
        let command = match suggestion_id {
            Some(suggestion_id) => {
                let input = read_action_body(request).await.map_err(input_error)?;
                validate_decision_input(&input)?;
                RecordsRegistryHttpCommand::DecideSuggestion {
                    module_id,
                    record_id,
                    suggestion_id,
                    input,
                    key,
                }
            }
            None => {
                let input = read_action_body(request).await.map_err(input_error)?;
                validate_suggestion_input(&input)?;
                RecordsRegistryHttpCommand::RequestSuggestion {
                    module_id,
                    record_id,
                    input,
                    key,
                }
            }
        };
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => {
            let mut response = bounded(serde_json::json!({"data": reply.data}));
            *response.status_mut() = status;
            response
        }
        Err(error) => error_response(error),
    }
}

async fn transition_record(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Provide a command key to transition this record.",
                )
            })?;
        CommandKey::new(key.to_owned()).map_err(|_| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Provide a command key to transition this record.",
            )
        })?;
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(BusinessError::invalid(
                "JSON_REQUIRED",
                "Submit the transition as JSON.",
            ));
        }
        if !valid_module(&module_id) || !crate::domain::record_context::valid_id(&record_id) {
            return Err(missing());
        }
        let input: TransitionRecordInput = read_action_body(request).await?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsRegistryHttpCommand::Transition {
                    module_id,
                    record_id,
                    input,
                    key: key.to_owned(),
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

async fn update_record(
    State(state): State<Arc<RecordsRegistryHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)?.is_none_or(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Provide a command key to update this record.",
                )
            })?;
        CommandKey::new(key.to_owned()).map_err(|_| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Provide a command key to update this record.",
            )
        })?;
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(BusinessError::invalid(
                "JSON_REQUIRED",
                "Submit the record as JSON.",
            ));
        }
        if !valid_module(&module_id) || !crate::domain::record_context::valid_id(&record_id) {
            return Err(missing());
        }
        let input: UpdateRecordInput = read_action_body(request).await?;
        target
            .backend
            .execute(RecordsRegistryHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsRegistryHttpCommand::Update {
                    module_id,
                    record_id,
                    input,
                    key: key.to_owned(),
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
mod wire_parity_tests {
    use super::*;
    use crate::domain::record_context::RecordView;
    use crate::domain::record_registry::RegistryPage;
    use erpx_platform_runtime_server::public::http_support::Body;
    use std::sync::Mutex;

    struct PlanBackend;

    impl RecordsRegistryHttpBackend for PlanBackend {
        fn execute<'a>(
            &'a self,
            _request: RecordsRegistryHttpRequest<'a>,
        ) -> RecordsRegistryHttpFuture<'a, RecordsRegistryHttpResponse> {
            Box::pin(async { Err(malformed()) })
        }
    }

    struct PlanGate {
        seen: Mutex<Vec<String>>,
        deny: bool,
    }

    impl RecordPointGatePort for PlanGate {
        fn authorize_point<'a>(
            &'a self,
            slug: &'a str,
            actor: RecordPointActor,
            module_id: &'a str,
            id: &'a str,
        ) -> RecordsRegistryHttpFuture<'a, ()> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{slug}|{}|{module_id}|{id}", actor.user_id));
                if self.deny {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "POINT_DENIED",
                        "Denied.",
                    ))
                } else {
                    Ok(())
                }
            })
        }
    }

    struct PlanExecutor {
        seen: Mutex<Vec<String>>,
    }

    impl RecordPlanExecutePort for PlanExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: RecordPlanExecuteRequest<'a>,
        ) -> RecordsRegistryHttpFuture<'a, Value> {
            Box::pin(async move {
                let actor = request
                    .actor
                    .as_ref()
                    .map(|actor| actor.user_id.as_str())
                    .unwrap_or_default();
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.holding_slug,
                    request.kind,
                    request.sql,
                    serde_json::to_string(request.values).unwrap(),
                    actor
                ));
                Ok(serde_json::json!([{"id": "rec-1"}]))
            })
        }
    }

    fn plan_state(
        gate: Option<Arc<dyn RecordPointGatePort>>,
        executor: Option<Arc<dyn RecordPlanExecutePort>>,
    ) -> Arc<RecordsRegistryHttpState> {
        let mut targets = BTreeMap::new();
        targets.insert(
            ("holding.erpxbrowser.test".to_owned(), "acme".to_owned()),
            RecordsRegistryHttpTarget {
                host: "holding.erpxbrowser.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(PlanBackend),
            },
        );
        Arc::new(RecordsRegistryHttpState {
            targets,
            point_gate: gate,
            plan_executor: executor,
        })
    }

    fn plan_request(body: &Value) -> Request {
        Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/records/command-plan")
            .header("host", "holding.erpxbrowser.test")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(body).unwrap()))
            .unwrap()
    }

    async fn plan_call(
        state: Arc<RecordsRegistryHttpState>,
        slug: &str,
        body: &Value,
    ) -> (StatusCode, Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), plan_request(body)).await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn row_plan_body() -> Value {
        serde_json::json!({
            "kind": crate::adapters::native_records_read_sql::RD_WORKSPACE_RECORD_COMPANY,
            "values": ["operations", "rec-1", "company-1"],
            "actorContext": {
                "userId": "actor-1",
                "assignmentId": "assign-1",
                "role": "recruiter",
                "companyId": "company-1",
                "modules": ["operations"],
                "permissions": ["records.read"]
            }
        })
    }

    fn keys(value: &Value) -> Vec<&str> {
        let mut names = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        names.sort_unstable();
        names
    }

    #[test]
    fn reply_is_the_exact_owner_data_context_envelope() {
        let reply = RecordsRegistryHttpResponse {
            data: serde_json::json!({"id": "rec-1", "version": 1}),
            context: serde_json::json!({"userId": "actor", "revision": 9}),
        }
        .value();
        assert_eq!(keys(&reply), vec!["context", "data"]);
        assert_eq!(reply["data"]["id"], "rec-1");
        assert_eq!(reply["data"]["version"], 1);
        assert_eq!(reply["context"]["userId"], "actor");
        assert_eq!(reply["context"]["revision"], 9);
    }

    #[test]
    fn wire_shapes_have_no_link_fields_for_typescript_to_reshape() {
        let view = RecordView {
            module_id: "operations".into(),
            id: "rec-1".into(),
            section_id: "overview".into(),
            title: "Title".into(),
            description: "Description".into(),
            status: "draft".into(),
            fields: serde_json::json!([{"key":"total","label":"Total","type":"number","value":3}]),
            version: 1,
            created_by: "actor".into(),
            updated_at: 7,
        }
        .to_wire();
        assert_eq!(
            keys(&view),
            vec![
                "createdBy",
                "description",
                "fields",
                "id",
                "moduleId",
                "sectionId",
                "status",
                "title",
                "updatedAt",
                "version"
            ]
        );
        assert!(
            keys(&view)
                .iter()
                .all(|key| *key != "href" && !key.ends_with("Href") && !key.ends_with("_href"))
        );
        let page = RegistryPage {
            items: Vec::new(),
            next_cursor: None,
            previous_cursor: None,
            has_more: false,
        }
        .to_wire();
        assert_eq!(
            keys(&page),
            vec!["hasMore", "items", "nextCursor", "previousCursor"]
        );
    }

    #[test]
    fn plan_route_resolves_only_registered_reads_and_guards() {
        let (sql, binds) = planned_statement(
            crate::adapters::native_records_read_sql::RD_EMPLOYEE_REQUEST_ROW,
        )
        .expect("read kind");
        assert!(sql.starts_with("SELECT "));
        assert_eq!(binds, 2);
        let (condition, binds) = planned_statement(
            crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION,
        )
        .expect("guard kind");
        assert!(condition.starts_with("EXISTS(SELECT 1"));
        assert_eq!(binds, 5);
        assert!(planned_statement("records_rd_unknown").is_none());
        assert!(planned_statement("records_guard_unknown").is_none());
        assert_ne!(
            planned_statement(crate::adapters::native_records_read_sql::RD_EMPLOYEE_REQUEST_ROW),
            planned_statement(
                crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_OWNER_VERSION
            )
        );
    }

    #[test]
    fn talent_fragment_kinds_render_the_port_fragment_from_planned_binds() {
        use crate::adapters::talent_record_scope::{
            FRAG_TALENT_SOURCE_RECORDS, FRAG_TALENT_SOURCE_STAFF_UNPERMITTED,
            TALENT_SOURCE_SCOPE_BIND_COUNT, talent_source_scope_fragment_kind,
        };
        let binds = |overrides: &[(usize, Value)]| {
            let mut values = vec![
                Value::String("company-1".to_string()),
                Value::Null,
                Value::String("dept-1".to_string()),
                Value::String("assignment-1".to_string()),
                Value::String("user-1".to_string()),
                Value::String("recruiter".to_string()),
                Value::String("assignment-1".to_string()),
                Value::String("user-1".to_string()),
                Value::String("recruiter".to_string()),
            ];
            for (index, value) in overrides {
                values[*index] = value.clone();
            }
            values
        };
        let (surface, permitted) =
            talent_source_scope_fragment_kind(FRAG_TALENT_SOURCE_RECORDS).expect("records kind");
        let scope = talent_source_scope_from_values(&binds(&[]), surface, permitted)
            .expect("valid talent binds");
        assert_eq!(scope.args.len(), TALENT_SOURCE_SCOPE_BIND_COUNT);
        assert_eq!(scope.where_clause.matches('?').count(), scope.args.len());
        assert!(scope
            .where_clause
            .starts_with("(NOT(module_id='talent' AND EXISTS(SELECT "));
        assert!(scope.where_clause.contains("AND TRUE AND"));
        let (surface, permitted) =
            talent_source_scope_fragment_kind(FRAG_TALENT_SOURCE_STAFF_UNPERMITTED)
                .expect("staff kind");
        let scope = talent_source_scope_from_values(&binds(&[]), surface, permitted)
            .expect("valid talent binds");
        assert!(scope.where_clause.contains("AND FALSE AND"));
        assert!(scope
            .where_clause
            .starts_with("(staff_notifications.record_type<>'talent_application' OR EXISTS(WITH "));
        // Mismatched second assignment triple, a missing bind, a null
        // required bind and a non-string bind all fail closed.
        assert!(talent_source_scope_from_values(
            &binds(&[(6, Value::String("assignment-2".to_string()))]),
            surface,
            permitted
        )
        .is_none());
        assert!(talent_source_scope_from_values(&binds(&[])[..8], surface, permitted).is_none());
        assert!(talent_source_scope_from_values(
            &binds(&[(0, Value::Null)]),
            surface,
            permitted
        )
        .is_none());
        assert!(talent_source_scope_from_values(
            &binds(&[(3, Value::from(7))]),
            surface,
            permitted
        )
        .is_none());
        assert!(talent_source_scope_fragment_kind("records_frag_talent_source_unknown").is_none());
    }

    #[test]
    fn talent_workspace_record_point_kinds_render_from_planned_binds() {
        use crate::adapters::talent_record_scope::{
            RD_TALENT_WORKSPACE_RECORD_READ, RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED,
            RD_TALENT_WORKSPACE_RECORD_SOURCE, TALENT_WORKSPACE_RECORD_READ_BIND_COUNT,
            TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT,
        };
        let binds = |overrides: &[(usize, Value)]| {
            let mut values = vec![
                Value::String("record-1".to_string()),
                Value::String("company-1".to_string()),
                Value::Null,
                Value::String("dept-1".to_string()),
                Value::String("assignment-1".to_string()),
                Value::String("user-1".to_string()),
                Value::String("recruiter".to_string()),
                Value::String("assignment-1".to_string()),
                Value::String("user-1".to_string()),
                Value::String("recruiter".to_string()),
            ];
            for (index, value) in overrides {
                values[*index] = value.clone();
            }
            values
        };
        let (sql, count) = talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_SOURCE,
            &binds(&[])[..1],
        )
        .expect("source binds");
        assert_eq!(count, TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT);
        assert!(sql.starts_with("SELECT capability,company_id FROM (SELECT r.id,"));
        assert!(sql.ends_with("actual_talent_source WHERE id=? LIMIT 1"));
        assert_eq!(sql.matches('?').count(), count);
        let (sql, count) = talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_READ,
            &binds(&[]),
        )
        .expect("read binds");
        assert_eq!(count, TALENT_WORKSPACE_RECORD_READ_BIND_COUNT);
        assert!(sql.starts_with(
            "SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(WITH "
        ));
        assert!(sql.contains("AND TRUE AND"));
        assert_eq!(sql.matches('?').count(), count);
        let (sql, _) = talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED,
            &binds(&[]),
        )
        .expect("unpermitted binds");
        assert!(sql.contains("AND FALSE AND"));
        // Wrong bind counts, a mismatched repeat triple, a null/empty required
        // bind and unknown kinds all fail closed.
        assert!(talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_SOURCE,
            &binds(&[])
        )
        .is_none());
        assert!(talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_SOURCE,
            &binds(&[(0, Value::Null)])[..1]
        )
        .is_none());
        assert!(talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_READ,
            &binds(&[])[..9]
        )
        .is_none());
        assert!(talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_READ,
            &binds(&[(9, Value::String("recruiter-2".to_string()))])
        )
        .is_none());
        assert!(talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_READ,
            &binds(&[(1, Value::Null)])
        )
        .is_none());
        assert!(talent_workspace_record_point_from_values(
            RD_TALENT_WORKSPACE_RECORD_READ,
            &binds(&[(0, Value::String(String::new()))])
        )
        .is_none());
        assert!(talent_workspace_record_point_from_values(
            "records_rd_talent_unknown",
            &binds(&[])
        )
        .is_none());
    }

    #[test]
    fn manufacturing_fragment_kinds_render_the_port_fragment_from_planned_binds() {
        use crate::adapters::manufacturing_record_scope::{
            FRAG_MANUFACTURING_SOURCE_RECORDS, FRAG_MANUFACTURING_SOURCE_STAFF_UNENFORCED,
            MANUFACTURING_SOURCE_SCOPE_BIND_COUNT, manufacturing_source_scope_fragment_kind,
        };
        let binds = |overrides: &[(usize, Value)]| {
            let mut values = vec![
                Value::String("dept-1".to_string()),
                Value::Null,
                Value::Null,
                Value::String("assignment-1".to_string()),
                Value::String("user-1".to_string()),
                Value::String("planner".to_string()),
                Value::String("assignment-1".to_string()),
                Value::String("[\"manufacturing\"]".to_string()),
            ];
            for (index, value) in overrides {
                values[*index] = value.clone();
            }
            values
        };
        let (surface, enforced) =
            manufacturing_source_scope_fragment_kind(FRAG_MANUFACTURING_SOURCE_RECORDS)
                .expect("records kind");
        let scope = manufacturing_source_scope_from_values(&binds(&[]), surface, enforced)
            .expect("valid manufacturing binds");
        assert_eq!(scope.args.len(), MANUFACTURING_SOURCE_SCOPE_BIND_COUNT);
        assert_eq!(scope.where_clause.matches('?').count(), scope.args.len());
        assert!(scope.where_clause.starts_with(
            "(NOT (EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_specifications UNION ALL "
        ));
        let (surface, enforced) =
            manufacturing_source_scope_fragment_kind(FRAG_MANUFACTURING_SOURCE_STAFF_UNENFORCED)
                .expect("staff unenforced kind");
        let scope = manufacturing_source_scope_from_values(&[], surface, enforced)
            .expect("unenforced binds are empty");
        assert_eq!(scope.where_clause, "TRUE");
        assert!(scope.args.is_empty());
        // A mismatched branch repeat or assignment repeat, a missing bind,
        // a null or empty required bind and a non-string bind all fail
        // closed, as do the eight enforced binds on an unenforced kind.
        assert!(manufacturing_source_scope_from_values(
            &binds(&[(2, Value::String("branch-2".to_string()))]),
            surface,
            true
        )
        .is_none());
        assert!(manufacturing_source_scope_from_values(
            &binds(&[(6, Value::String("assignment-2".to_string()))]),
            surface,
            true
        )
        .is_none());
        assert!(manufacturing_source_scope_from_values(&binds(&[])[..7], surface, true).is_none());
        assert!(manufacturing_source_scope_from_values(
            &binds(&[(3, Value::Null)]),
            surface,
            true
        )
        .is_none());
        assert!(manufacturing_source_scope_from_values(
            &binds(&[(7, Value::String(String::new()))]),
            surface,
            true
        )
        .is_none());
        assert!(manufacturing_source_scope_from_values(
            &binds(&[(7, Value::from(7))]),
            surface,
            true
        )
        .is_none());
        assert!(
            manufacturing_source_scope_from_values(&binds(&[]), surface, enforced).is_none()
        );
        assert!(
            manufacturing_source_scope_fragment_kind("records_frag_manufacturing_source_unknown")
                .is_none()
        );
    }

    #[test]
    fn field_service_kinds_render_from_planned_binds() {
        use crate::adapters::field_service_record_scope::{
            FRAG_FIELD_SERVICE_SOURCE_RECORDS, RD_FIELD_WORKSPACE_RECORD_PROBE,
            field_service_source_scope_fragment_kind,
        };
        // Fragment kind: zero binds render the partition wrapper around
        // the owner-fixed scope probe; any bind fails closed.
        assert_eq!(
            field_service_source_scope_fragment_kind(FRAG_FIELD_SERVICE_SOURCE_RECORDS),
            Some(())
        );
        let scope = field_service_source_fragment_from_values(
            FRAG_FIELD_SERVICE_SOURCE_RECORDS,
            &[],
        )
        .expect("empty field binds");
        assert!(scope.args.is_empty());
        assert_eq!(scope.where_clause.matches('?').count(), 0);
        assert!(scope.where_clause.starts_with(
            "(workspace_records.module_id<>'field_service' AND NOT EXISTS(SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id))"
        ));
        assert!(field_service_source_fragment_from_values(
            FRAG_FIELD_SERVICE_SOURCE_RECORDS,
            &[Value::String("company-1".to_string())],
        )
        .is_none());
        assert!(field_service_source_fragment_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[],
        )
        .is_none());
        // Point probe: exactly one non-empty string id bind renders the
        // owner-fixed probe; wrong counts, null/empty/non-string ids and
        // unknown kinds all fail closed.
        let (sql, count) = field_workspace_record_probe_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[Value::String("order-1".to_string())],
        )
        .expect("id bind");
        assert_eq!(count, 1);
        assert_eq!(
            sql,
            "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?"
        );
        assert!(field_workspace_record_probe_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[],
        )
        .is_none());
        assert!(field_workspace_record_probe_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[
                Value::String("order-1".to_string()),
                Value::String("extra".to_string()),
            ],
        )
        .is_none());
        assert!(field_workspace_record_probe_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[Value::Null],
        )
        .is_none());
        assert!(field_workspace_record_probe_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[Value::String(String::new())],
        )
        .is_none());
        assert!(field_workspace_record_probe_from_values(
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &[Value::from(7)],
        )
        .is_none());
        assert!(field_workspace_record_probe_from_values(
            "records_rd_field_unknown",
            &[Value::String("order-1".to_string())],
        )
        .is_none());
        assert!(field_service_source_scope_fragment_kind(
            "records_frag_field_service_unknown"
        )
        .is_none());
    }

    #[tokio::test]
    async fn collection_options_preserves_the_retired_next_preflight() {
        let response = collection_options().await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            response.headers().get(header::ALLOW).unwrap(),
            "GET, HEAD, OPTIONS, POST"
        );
    }

    #[tokio::test]
    async fn record_and_command_options_preserve_the_retired_next_preflights() {
        let response = record_options().await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            response.headers().get(header::ALLOW).unwrap(),
            "DELETE, GET, HEAD, OPTIONS, PATCH"
        );
        let response = command_options().await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            response.headers().get(header::ALLOW).unwrap(),
            "OPTIONS, POST"
        );
    }

    #[test]
    fn oversized_public_bodies_map_to_payload_too_large() {
        let response = error_response(BusinessError::invalid(
            "REQUEST_TOO_LARGE",
            "This record is too large.",
        ));
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            error_response(malformed()).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[test]
    fn bounded_responses_carry_the_private_cache_contract() {
        let response = bounded(serde_json::json!({"data": {"id": "rec-1"}}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
    }

    #[test]
    fn owner_failure_statuses_are_the_exact_transport_contract() {
        for (kind, expected) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            assert_eq!(status(kind), expected);
        }
    }

    #[tokio::test]
    async fn plan_executes_with_full_payload_after_the_point_gate() {
        let gate = Arc::new(PlanGate {
            seen: Mutex::new(Vec::new()),
            deny: false,
        });
        let executor = Arc::new(PlanExecutor {
            seen: Mutex::new(Vec::new()),
        });
        let state = plan_state(Some(gate.clone()), Some(executor.clone()));
        let (status, body) = plan_call(state, "acme", &row_plan_body()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["data"]["rows"],
            serde_json::json!([{"id": "rec-1"}])
        );
        assert!(body["data"]["statements"][0]["sql"]
            .as_str()
            .unwrap()
            .starts_with("SELECT module_id"));
        assert_eq!(
            body["data"]["statements"][0]["values"],
            serde_json::json!(["operations", "rec-1", "company-1"])
        );
        assert_eq!(
            gate.seen.lock().unwrap().as_slice(),
            ["acme|actor-1|operations|rec-1"]
        );
        let seen = executor.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0].starts_with(
                "acme|records_rd_workspace_record_company|SELECT module_id"
            ),
            "{}",
            seen[0]
        );
        assert!(
            seen[0].ends_with(r#"|["operations","rec-1","company-1"]|actor-1"#),
            "{}",
            seen[0]
        );
    }

    #[tokio::test]
    async fn plan_execution_never_precedes_gate_target_or_kind_checks() {
        let gate = Arc::new(PlanGate {
            seen: Mutex::new(Vec::new()),
            deny: true,
        });
        let executor = Arc::new(PlanExecutor {
            seen: Mutex::new(Vec::new()),
        });
        let state = plan_state(Some(gate.clone()), Some(executor.clone()));
        let (status, body) = plan_call(state.clone(), "acme", &row_plan_body()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"]["code"], "POINT_DENIED");
        assert_eq!(gate.seen.lock().unwrap().len(), 1);
        assert!(executor.seen.lock().unwrap().is_empty());

        let (status, body) = plan_call(state.clone(), "other", &row_plan_body()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(executor.seen.lock().unwrap().is_empty());

        let unknown = serde_json::json!({"kind": "records_rd_unknown", "values": []});
        let (status, _) = plan_call(state.clone(), "acme", &unknown).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(executor.seen.lock().unwrap().is_empty());

        let gateless = plan_state(None, Some(executor.clone()));
        let (status, body) = plan_call(gateless, "acme", &row_plan_body()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"]["code"], "RECORDS_POINT_GATE_UNAVAILABLE");
        assert!(executor.seen.lock().unwrap().is_empty());
    }

    struct ObjectExecutor {
        seen: Mutex<Vec<String>>,
        reply: Value,
    }

    impl RecordPlanExecutePort for ObjectExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: RecordPlanExecuteRequest<'a>,
        ) -> RecordsRegistryHttpFuture<'a, Value> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{}|{}", request.kind, request.sql));
                Ok(self.reply.clone())
            })
        }
    }

    #[tokio::test]
    async fn plan_guard_executes_and_merges_allowed_rows() {
        let executor = Arc::new(ObjectExecutor {
            seen: Mutex::new(Vec::new()),
            reply: serde_json::json!({"rows": [{"allowed": true}]}),
        });
        let state = plan_state(None, Some(executor.clone()));
        let body_in = serde_json::json!({
            "kind": crate::adapters::native_records_guard_sql::GUARD_EMPLOYEE_REQUEST_VERSION,
            "values": ["rec-1", "company-1", 2, "draft", 1],
            "actorContext": {
                "userId": "actor-1",
                "assignmentId": "assign-1",
                "role": "recruiter",
                "companyId": "company-1",
                "modules": ["talent"],
                "permissions": ["records.read"]
            }
        });
        let (status, body) = plan_call(state, "acme", &body_in).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["rows"][0]["allowed"], true);
        assert!(
            body["data"]["statements"][0]["sql"]
                .as_str()
                .unwrap()
                .starts_with("EXISTS(SELECT 1")
        );
        let seen = executor.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].starts_with(
            "records_guard_employee_request_version|EXISTS(SELECT 1"
        ));
    }

    #[tokio::test]
    async fn plan_fragment_kind_stays_plan_only_with_executor_mounted() {
        let executor = Arc::new(ObjectExecutor {
            seen: Mutex::new(Vec::new()),
            reply: serde_json::json!({"rows": [{"id": "rec-1"}]}),
        });
        let state = plan_state(None, Some(executor.clone()));
        let body_in = serde_json::json!({
            "kind": crate::adapters::talent_record_scope::FRAG_TALENT_SOURCE_RECORDS,
            "values": ["company-1", null, "dept-1", "assignment-1", "user-1", "recruiter", "assignment-1", "user-1", "recruiter"],
            "actorContext": {
                "userId": "user-1",
                "assignmentId": "assignment-1",
                "role": "recruiter",
                "companyId": "company-1",
                "departmentId": "dept-1",
                "modules": ["talent"],
                "permissions": ["records.read"]
            }
        });
        let (status, body) = plan_call(state, "acme", &body_in).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["data"]["statements"][0]["sql"].is_string());
        assert!(body["data"].get("rows").is_none(), "{}", body["data"]);
        assert!(executor.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_executor_affected_reply_merges_into_data() {
        let executor = Arc::new(ObjectExecutor {
            seen: Mutex::new(Vec::new()),
            reply: serde_json::json!({"affected": 3}),
        });
        let state = plan_state(None, Some(executor.clone()));
        let (status, body) = plan_call(state, "acme", &row_plan_body()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"]["code"], "RECORDS_POINT_GATE_UNAVAILABLE");

        let gated = Arc::new(PlanGate {
            seen: Mutex::new(Vec::new()),
            deny: false,
        });
        let state = plan_state(Some(gated), Some(executor.clone()));
        let (status, body) = plan_call(state, "acme", &row_plan_body()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["affected"], 3);
        assert!(body["data"].get("rows").is_none());
    }

    #[tokio::test]
    async fn plan_without_executor_keeps_the_plan_only_reply() {
        let state = plan_state(None, None);
        let body_in = serde_json::json!({
            "kind": crate::adapters::native_records_read_sql::RD_EMPLOYEE_REQUEST_ROW,
            "values": ["rec-1", "company-1"],
            "actorContext": {
                "userId": "actor-1",
                "assignmentId": "assign-1",
                "role": "recruiter",
                "companyId": "company-1",
                "modules": ["talent"],
                "permissions": ["records.read"]
            }
        });
        let (status, body) = plan_call(state, "acme", &body_in).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["data"],
            serde_json::json!({"statements": [{"sql": "SELECT * FROM employee_requests WHERE id=? AND company_id=?", "values": ["rec-1", "company-1"]}]})
        );
    }
    #[tokio::test]
    async fn plan_requires_actor_context_for_every_kind() {
        let state = plan_state(None, None);
        let body_in = serde_json::json!({
            "kind": crate::adapters::native_records_read_sql::RD_EMPLOYEE_REQUEST_ROW,
            "values": ["rec-1", "company-1"]
        });
        let (status, _) = plan_call(state, "acme", &body_in).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn plan_rejects_runtime_predicate_and_module_count() {
        let state = plan_state(None, None);
        let mut body_in = row_plan_body();
        body_in["runtimePredicate"] = serde_json::json!("TRUE");
        let (status, _) = plan_call(state.clone(), "acme", &body_in).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let mut body_in = row_plan_body();
        body_in["moduleCount"] = serde_json::json!(3);
        let (status, _) = plan_call(state, "acme", &body_in).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn plan_rejects_binds_that_disagree_with_actor_context() {
        let state = plan_state(None, None);
        let mut body_in = row_plan_body();
        body_in["values"] = serde_json::json!(["operations", "rec-1", "company-2"]);
        let (status, _) = plan_call(state.clone(), "acme", &body_in).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let body_in = serde_json::json!({
            "kind": crate::adapters::talent_record_scope::FRAG_TALENT_SOURCE_RECORDS,
            "values": ["company-1", null, "dept-1", "assignment-1", "user-2", "recruiter", "assignment-1", "user-2", "recruiter"],
            "actorContext": {
                "userId": "user-1",
                "assignmentId": "assignment-1",
                "role": "recruiter",
                "companyId": "company-1",
                "departmentId": "dept-1",
                "modules": ["talent"],
                "permissions": ["records.read"]
            }
        });
        let (status, _) = plan_call(state, "acme", &body_in).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

}
