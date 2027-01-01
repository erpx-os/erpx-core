//! Owner-local axum router for the lane 27 Projects actuals read. It follows
//! the Commerce quality-product target/header isolation contract: one exact
//! registered Holding host + slug, one Company identity, no caller SQL.

use super::application::{
    ProjectActualsRead, read_cost_allocations, read_handoff_project, read_handoff_work,
    read_handoffs, read_visible_project_purchased, read_visible_projects_purchased, read_work_logs,
};
use super::domain::{
    HandoffScope, LaneTarget, company_scope, handoff_scope, invalid, scope, valid_slug,
};
use super::postgres::PgProjectActualsRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId, TimestampMillis};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[path = "../native_read_plan.rs"]
mod native_read_plan;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PROJECT: HeaderName = HeaderName::from_static("x-erpx-context-project");
const CONTEXT_HANDOFF: HeaderName = HeaderName::from_static("x-erpx-context-handoff");

struct LaneState {
    targets: BTreeMap<(String, String), Arc<dyn ProjectActualsRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECT_ACTUALS_LANE27_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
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

/// The reader-injection path: every target carries its own reader, so distinct
/// Holdings can be backed by distinct pools. Host + slug remain the exact map
/// key and duplicates are refused before any router is built.
fn state_from_readers(
    targets: Vec<(LaneTarget, Arc<dyn ProjectActualsRead>)>,
) -> Result<LaneState, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(LaneState { targets: configured })
}

fn router_from_state(state: LaneState) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects/actuals/work-logs",
            get(work_logs),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/actuals/cost-allocations",
            get(cost_allocations),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/handoffs",
            get(handoffs),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/handoff-work",
            get(handoff_work),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/handoff-project",
            get(handoff_project),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/visible-project",
            get(visible_project),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/visible-projects",
            get(visible_projects),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(state))
}

const PLAN_BODY_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum PlanBranch {
    Read,
    Guard,
    Lock,
    Write,
    Fragment,
}

fn is_fragment(kind: &str) -> bool {
    kind.starts_with("projects_rd_fragment_")
}

fn plan_branch(kind: &str) -> Option<(PlanBranch, &'static str, usize)> {
    if let Some(guard) = crate::adapters::native_guard_sql::guard_statement(kind) {
        return Some((PlanBranch::Guard, guard.condition, guard.bind_count));
    }
    if let Some(write) = crate::adapters::native_read_sql::write_statement(kind) {
        return Some((PlanBranch::Write, write.sql, write.bind_count));
    }
    if let Some(lock) = crate::adapters::native_lock_sql::lock_statement(kind) {
        return Some((PlanBranch::Lock, lock.sql, lock.bind_count));
    }
    let read = crate::adapters::native_read_sql::read_statement(kind)?;
    let branch = if is_fragment(kind) {
        PlanBranch::Fragment
    } else {
        PlanBranch::Read
    };
    Some((branch, read.sql, read.bind_count))
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to use Projects commands.",
    )
}

#[derive(Clone, Debug)]
struct ActorContext {
    company: String,
    user: String,
    assignment: Option<String>,
    role: Option<String>,
}

fn actor_context(headers: &HeaderMap) -> Result<ActorContext, BusinessError> {
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_id(value))
        .ok_or_else(unauthenticated)?
        .to_owned();
    let user = unique_header(headers, CONTEXT_USER)?
        .filter(|value| valid_id(value))
        .ok_or_else(unauthenticated)?
        .to_owned();
    let assignment = match unique_header(headers, CONTEXT_ASSIGNMENT)? {
        None => None,
        Some(value) if valid_id(value) => Some(value.to_owned()),
        Some(_) => return Err(unauthenticated()),
    };
    let role = match unique_header(headers, CONTEXT_ROLE)? {
        None => None,
        Some(value) if valid_id(value) => Some(value.to_owned()),
        Some(_) => return Err(unauthenticated()),
    };
    Ok(ActorContext {
        company,
        user,
        assignment,
        role,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BindClass {
    Company,
    User,
    Assignment,
    Role,
    Bypass,
}

fn placeholder_positions(sql: &str) -> Vec<usize> {
    let bytes = sql.as_bytes();
    let mut positions = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' | b'"' => {
                let quote = bytes[index];
                index += 1;
                while index < bytes.len() {
                    if bytes[index] == quote {
                        if bytes.get(index + 1) == Some(&quote) {
                            index += 2;
                            continue;
                        }
                        index += 1;
                        break;
                    }
                    index += 1;
                }
            }
            b'?' => {
                positions.push(index);
                index += 1;
            }
            _ => index += 1,
        }
    }
    positions
}

fn trailing_identifier(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, character)| character.is_ascii_alphanumeric() || *character == '_')
        .last()
        .map(|(at, _)| at)
        .unwrap_or(text.len());
    &text[start..]
}

fn alias_after(lower: &str, at: usize) -> Option<String> {
    let mut suffix = &lower[at + 1..];
    suffix = suffix.trim_start();
    for cast in ["::text", "::varchar"] {
        if let Some(rest) = suffix.strip_prefix(cast) {
            suffix = rest.trim_start();
            break;
        }
    }
    if let Some(rest) = suffix.strip_prefix("as") {
        if rest.starts_with(|character: char| character.is_whitespace()) {
            suffix = rest.trim_start();
        }
    }
    let identifier: String = suffix
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    if identifier.is_empty() {
        None
    } else {
        Some(identifier)
    }
}

fn iam_bind_classes(
    lower: &str,
    positions: &[usize],
    classes: &mut [Option<BindClass>],
) -> Result<(), BusinessError> {
    let mut from = 0;
    while let Some(found) = lower[from..].find("iam_same_person(") {
        let open = from + found + "iam_same_person".len();
        let bytes = lower.as_bytes();
        let mut spans = Vec::new();
        let mut start = open + 1;
        let mut depth = 1_i32;
        let mut index = start;
        while index < bytes.len() && depth > 0 {
            match bytes[index] {
                b'\'' | b'"' => {
                    let quote = bytes[index];
                    index += 1;
                    while index < bytes.len() && bytes[index] != quote {
                        index += 1;
                    }
                    if index < bytes.len() {
                        index += 1;
                    }
                }
                b'(' => {
                    depth += 1;
                    index += 1;
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        spans.push((start, index));
                    } else {
                        index += 1;
                    }
                }
                b',' if depth == 1 => {
                    spans.push((start, index));
                    start = index + 1;
                    index += 1;
                }
                _ => index += 1,
            }
        }
        for (argument, (arg_start, arg_end)) in spans.into_iter().enumerate() {
            let class = match argument {
                0 | 1 => BindClass::User,
                2 => BindClass::Company,
                _ => continue,
            };
            let text = &lower[arg_start..arg_end];
            let trimmed = text.trim_start();
            let bind_at = arg_start + (text.len() - trimmed.len());
            if trimmed.starts_with('?') {
                let Some(slot) = positions.iter().position(|at| *at == bind_at) else {
                    continue;
                };
                if classes[slot].is_some_and(|existing| existing != class) {
                    return Err(invalid());
                }
                classes[slot] = Some(class);
            }
        }
        from = open + 1;
    }
    Ok(())
}

fn viewer_assignment_alias(lower: &str) -> Option<String> {
    let from = lower.find("from assignments")?;
    let rest = lower[from + "from assignments".len()..].trim_start();
    let alias: String = rest
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    if alias == "where" {
        if lower.contains("user_id=") && lower.contains("role=") && lower.contains("company_id=") {
            return Some(String::new());
        }
        return None;
    }
    if alias.is_empty()
        || !lower.contains(&format!("{alias}.user_id"))
        || !lower.contains(&format!("{alias}.role"))
    {
        return None;
    }
    Some(alias)
}

fn classify_binds(sql: &str, positions: &[usize]) -> Result<Vec<Option<BindClass>>, BusinessError> {
    let lower = sql.to_ascii_lowercase();
    let mut classes = vec![None; positions.len()];
    iam_bind_classes(&lower, positions, &mut classes)?;
    let viewer = viewer_assignment_alias(&lower);
    for (slot, at) in positions.iter().enumerate() {
        let suffix = &lower[at + 1..];
        let mut candidate = if suffix.starts_with("::boolean") || suffix.starts_with("::bool") {
            Some(BindClass::Bypass)
        } else {
            match alias_after(&lower, *at).as_deref() {
                Some("company_id") => Some(BindClass::Company),
                Some("user_id" | "actor_id") => Some(BindClass::User),
                Some("assignment_id") => Some(BindClass::Assignment),
                Some("role") => Some(BindClass::Role),
                _ => None,
            }
        };
        if candidate.is_none() {
            let mut prefix = lower[..*at].trim_end();
            if let Some(stripped) = prefix.strip_suffix('=') {
                prefix = stripped.trim_end();
            }
            let identifier = trailing_identifier(prefix);
            candidate = if prefix.ends_with("'companyid'") {
                Some(BindClass::Company)
            } else if identifier.ends_with("company_id") {
                Some(BindClass::Company)
            } else if identifier == "user_id" || identifier == "actor_id" || identifier.ends_with("_user_id") {
                Some(BindClass::User)
            } else if identifier == "assignment_id" {
                Some(BindClass::Assignment)
            } else if identifier == "role" {
                Some(BindClass::Role)
            } else if identifier == "id"
                && viewer.as_ref().is_some_and(|alias| {
                    if alias.is_empty() {
                        prefix.ends_with("where id")
                    } else {
                        prefix.ends_with(&format!("{alias}.id"))
                    }
                })
            {
                Some(BindClass::Assignment)
            } else {
                None
            };
        }
        if let Some(class) = candidate {
            if classes[slot].is_some_and(|existing| existing != class) {
                return Err(invalid());
            }
            classes[slot] = Some(class);
        }
    }
    Ok(classes)
}

fn resolve_identity_binds(
    sql: &str,
    values: &[serde_json::Value],
    actor: &ActorContext,
) -> Result<Vec<serde_json::Value>, BusinessError> {
    let positions = placeholder_positions(sql);
    if positions.len() != values.len() {
        return Err(invalid());
    }
    let classes = classify_binds(sql, &positions)?;
    values
        .iter()
        .zip(classes.iter())
        .map(|(value, class)| match class {
            Some(BindClass::Company) => Ok(serde_json::Value::String(actor.company.clone())),
            Some(BindClass::User) => Ok(serde_json::Value::String(actor.user.clone())),
            Some(BindClass::Assignment) => actor
                .assignment
                .clone()
                .map(serde_json::Value::String)
                .ok_or_else(unauthenticated),
            Some(BindClass::Role) => actor
                .role
                .clone()
                .map(serde_json::Value::String)
                .ok_or_else(unauthenticated),
            Some(BindClass::Bypass) => Ok(serde_json::Value::Bool(false)),
            None => Ok(value.clone()),
        })
        .collect()
}

fn plan_ref(kind: &str, values: &[serde_json::Value]) -> String {
    let canonical = format!(
        "{kind}\n{}",
        serde_json::to_string(values).unwrap_or_default()
    );
    let mut first = 0xcbf2_9ce4_8422_2325_u64;
    let mut second = 0x8422_2325_cbf2_9ce4_u64;
    for byte in canonical.bytes() {
        first ^= u64::from(byte);
        first = first.wrapping_mul(0x0000_0100_0000_01b3);
        second = second.wrapping_mul(0x0000_0100_0000_01b3);
        second ^= u64::from(byte);
    }
    format!("{first:016x}{second:016x}")
}

fn branch_name(branch: PlanBranch) -> &'static str {
    match branch {
        PlanBranch::Read => "read",
        PlanBranch::Guard => "guard",
        PlanBranch::Lock => "lock",
        PlanBranch::Write => "write",
        PlanBranch::Fragment => "fragment",
    }
}

fn planned_statement(kind: &str) -> Option<(&'static str, usize)> {
    plan_branch(kind).map(|(_, sql, binds)| (sql, binds))
}

async fn plan_read(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _reader = target_reader(&state, &request, &slug)?;
        let actor = actor_context(&headers)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        if !unique_header(&headers, header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), PLAN_BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let object = value.as_object().ok_or_else(invalid)?;
        let kind = object
            .get("kind")
            .and_then(|value| value.as_str())
            .filter(|kind| !kind.is_empty() && kind.chars().count() <= 120)
            .ok_or_else(invalid)?;
        let values = object
            .get("values")
            .and_then(|value| value.as_array())
            .cloned()
            .ok_or_else(invalid)?;
        if values.len() > 64 {
            return Err(invalid());
        }
        if native_read_plan::eng_template(kind).is_some() {
            let planned = native_read_plan::plan_eng_read(kind, &values).map_err(|_| invalid())?;
            let resolved = resolve_identity_binds(&planned.sql, &planned.values, &actor)?;
            return Ok(serde_json::json!({
                "kind": kind,
                "planRef": plan_ref(kind, &resolved),
                "branch": "read",
                "statements": [{ "sql": planned.sql, "values": resolved }]
            }));
        }
        let (branch, sql, bind_count) = plan_branch(kind).ok_or_else(invalid)?;
        if values.len() != bind_count {
            return Err(invalid());
        }
        let resolved = resolve_identity_binds(sql, &values, &actor)?;
        Ok(serde_json::json!({
            "kind": kind,
            "planRef": plan_ref(kind, &resolved),
            "branch": branch_name(branch),
            "statements": [{ "sql": sql, "values": resolved }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

fn now() -> TimestampMillis {
    TimestampMillis::new(
        i64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
        )
        .unwrap_or(i64::MAX),
    )
}

/// Build the native read router with one shared pool. Each target binds its
/// own Holding id for the retained-history check; the catalogue and purchase
/// mode are supplied by the mounting composition. No composition or shared
/// module is edited here.
pub fn router(
    pool: DatabasePool,
    targets: Vec<LaneTarget>,
    catalogue: Arc<CommercialCatalogue>,
    purchase_mode: PackageEnforcementMode,
) -> Result<Router, BusinessError> {
    let readers = targets
        .into_iter()
        .map(|target| {
            let reader: Arc<dyn ProjectActualsRead> = Arc::new(PgProjectActualsRead::new_with_purchase(
                pool.clone(),
                target.holding_id.clone(),
                catalogue.clone(),
                purchase_mode,
            ));
            (target, reader)
        })
        .collect();
    router_with_readers(readers)
}

/// Per-Holding constructor: one `PgProjectActualsRead`, and therefore one
/// database pool, is created for each target. Composition pairs each configured
/// Holding with `pools[i + 1].clone()`; no Holding can observe another's pool.
pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
    catalogue: Arc<CommercialCatalogue>,
    purchase_mode: PackageEnforcementMode,
) -> Result<Router, BusinessError> {
    let readers = targets
        .into_iter()
        .map(|(target, pool)| {
            let reader: Arc<dyn ProjectActualsRead> = Arc::new(PgProjectActualsRead::new_with_purchase(
                pool,
                target.holding_id.clone(),
                catalogue.clone(),
                purchase_mode,
            ));
            (target, reader)
        })
        .collect();
    router_with_readers(readers)
}

/// Same contract with one injected owner reader reused by every target; kept
/// for module tests that need no live database.
pub fn router_with_reader(
    reader: Arc<dyn ProjectActualsRead>,
    targets: Vec<LaneTarget>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

/// Reader-injection path used by both constructors and by the isolation test.
pub(crate) fn router_with_readers(
    targets: Vec<(LaneTarget, Arc<dyn ProjectActualsRead>)>,
) -> Result<Router, BusinessError> {
    Ok(router_from_state(state_from_readers(targets)?))
}

fn target_reader(
    state: &LaneState,
    request: &Request,
    slug: &str,
) -> Result<Arc<dyn ProjectActualsRead>, BusinessError> {
    let host = unique_header(request.headers(), header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    Ok(state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?
        .clone())
}

fn request_scope(
    state: &LaneState,
    request: &Request,
    slug: &str,
) -> Result<(Arc<dyn ProjectActualsRead>, super::domain::ActualsScope), BusinessError> {
    let reader = target_reader(state, request, slug)?;
    let company = unique_header(request.headers(), CONTEXT_COMPANY)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?;
    let user = unique_header(request.headers(), CONTEXT_USER)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?;
    let project = unique_header(request.headers(), CONTEXT_PROJECT)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?;
    let scope = scope(company, user, project)?;
    Ok((reader, scope))
}

/// Company/user-only scope for the visible-project list; no Project identity is
/// accepted or required because the owner query scopes every row by membership.
fn request_company_scope(
    state: &LaneState,
    request: &Request,
    slug: &str,
) -> Result<(Arc<dyn ProjectActualsRead>, super::domain::ActualsScope), BusinessError> {
    let reader = target_reader(state, request, slug)?;
    let company = required_context(request.headers(), CONTEXT_COMPANY)?;
    let user = required_context(request.headers(), CONTEXT_USER)?;
    Ok((reader, company_scope(&company, &user)?))
}

fn required_context(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?;
    Ok(value.to_owned())
}

fn optional_context(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) => {
            if !valid_id(value) {
                return Err(invalid());
            }
            Ok(Some(value.to_owned()))
        }
    }
}

fn request_handoff_scope(
    state: &LaneState,
    request: &Request,
    slug: &str,
    with_project: bool,
    with_handoff: bool,
) -> Result<(Arc<dyn ProjectActualsRead>, HandoffScope), BusinessError> {
    let reader = target_reader(state, request, slug)?;
    let company = required_context(request.headers(), CONTEXT_COMPANY)?;
    let user = required_context(request.headers(), CONTEXT_USER)?;
    let project = if with_project {
        required_context(request.headers(), CONTEXT_PROJECT)?
    } else {
        optional_context(request.headers(), CONTEXT_PROJECT)?.unwrap_or_default()
    };
    let handoff = if with_handoff {
        required_context(request.headers(), CONTEXT_HANDOFF)?
    } else {
        optional_context(request.headers(), CONTEXT_HANDOFF)?.unwrap_or_default()
    };
    Ok((reader, handoff_scope(&company, &user, &project, &handoff)?))
}

async fn work_logs(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_scope(&state, &request, &slug)?;
        let rows = read_work_logs(reader.as_ref(), &scope).await?;
        Ok::<_, BusinessError>(serde_json::json!({"workLogs": rows}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn cost_allocations(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_scope(&state, &request, &slug)?;
        let rows = read_cost_allocations(reader.as_ref(), &scope).await?;
        Ok::<_, BusinessError>(serde_json::json!({"costAllocations": rows}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn handoffs(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_handoff_scope(&state, &request, &slug, true, false)?;
        let rows = read_handoffs(reader.as_ref(), &scope).await?;
        Ok::<_, BusinessError>(serde_json::json!({"handoffs": rows}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn handoff_work(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_handoff_scope(&state, &request, &slug, false, false)?;
        let rows = read_handoff_work(reader.as_ref(), &scope).await?;
        Ok::<_, BusinessError>(serde_json::json!({"handoffs": rows}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn handoff_project(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_handoff_scope(&state, &request, &slug, false, true)?;
        let project = read_handoff_project(reader.as_ref(), &scope).await?;
        Ok::<_, BusinessError>(serde_json::json!({"handoff": project}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn visible_project(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_scope(&state, &request, &slug)?;
        let row = read_visible_project_purchased(reader.as_ref(), &scope, now()).await?;
        Ok::<_, BusinessError>(serde_json::json!({"project": row}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn visible_projects(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, scope) = request_company_scope(&state, &request, &slug)?;
        let rows = read_visible_projects_purchased(reader.as_ref(), &scope, now()).await?;
        Ok::<_, BusinessError>(serde_json::json!({"projects": rows}))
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
    use crate::adapters::native_lane_27::application::ActualsFuture;
    use crate::adapters::native_lane_27::domain::{
        ActualsScope, CostAllocationRow, HandoffProject, HandoffRow, HandoffScope, HandoffWorkRow,
        ProjectRow, WorkLogRow,
    };
    use erpx_platform_runtime_server::public::http_support::Body;
    use erpx_platform_shared_server::public::HoldingId;

    struct Empty;
    impl ProjectActualsRead for Empty {
        fn work_logs<'a>(&'a self, _: &'a ActualsScope) -> ActualsFuture<'a, Vec<WorkLogRow>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn cost_allocations<'a>(
            &'a self,
            _: &'a ActualsScope,
        ) -> ActualsFuture<'a, Vec<CostAllocationRow>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn handoffs<'a>(
            &'a self,
            _: &'a HandoffScope,
        ) -> ActualsFuture<'a, Vec<HandoffRow>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn handoff_project<'a>(
            &'a self,
            _: &'a HandoffScope,
        ) -> ActualsFuture<'a, Option<HandoffProject>> {
            Box::pin(async { Ok(None) })
        }
        fn handoff_work<'a>(
            &'a self,
            _: &'a HandoffScope,
        ) -> ActualsFuture<'a, Vec<HandoffWorkRow>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn visible_project<'a>(
            &'a self,
            _: &'a ActualsScope,
        ) -> ActualsFuture<'a, Option<ProjectRow>> {
            Box::pin(async { Ok(None) })
        }
        fn visible_projects<'a>(
            &'a self,
            _: &'a ActualsScope,
        ) -> ActualsFuture<'a, Vec<ProjectRow>> {
            Box::pin(async { Ok(vec![]) })
        }
        fn wbs_history_allowed<'a>(
            &'a self,
            _: &'a ActualsScope,
            _: TimestampMillis,
        ) -> ActualsFuture<'a, bool> {
            Box::pin(async { Ok(true) })
        }
    }

    #[test]
    fn plan_route_resolves_only_registered_reads_guards_locks_and_writes() {
        assert_eq!(
            plan_branch(crate::adapters::native_read_sql::RD_TASK_ALERT_IMAGE)
                .unwrap()
                .0,
            PlanBranch::Read
        );
        assert_eq!(
            plan_branch(crate::adapters::native_guard_sql::GUARD_ATTACHMENT_PROJECT_VERSION)
                .unwrap()
                .0,
            PlanBranch::Guard
        );
        assert_eq!(
            plan_branch(crate::adapters::native_lock_sql::PROJECTS_LOCK_ALERT_SOURCE)
                .unwrap()
                .0,
            PlanBranch::Lock
        );
        assert_eq!(
            plan_branch(crate::adapters::native_read_sql::WRITE_ATTACHMENT_VERSION_STEP)
                .unwrap()
                .0,
            PlanBranch::Write
        );
        assert_eq!(
            plan_branch(crate::adapters::native_read_sql::RD_FRAGMENT_TASK_OWNER_HT)
                .unwrap()
                .0,
            PlanBranch::Fragment
        );
        assert!(plan_branch("projects_rd_unknown").is_none());
        let (sql, binds) =
            planned_statement(crate::adapters::native_read_sql::RD_TASK_ALERT_IMAGE).unwrap();
        assert!(sql.starts_with("SELECT "));
        assert_eq!(binds, 2);
        let (condition, binds) =
            planned_statement(crate::adapters::native_guard_sql::GUARD_ATTACHMENT_PROJECT_VERSION)
                .unwrap();
        assert!(condition.starts_with("EXISTS(SELECT 1"));
        assert_eq!(binds, 3);
        let (lock, binds) =
            planned_statement(crate::adapters::native_lock_sql::PROJECTS_LOCK_ALERT_SOURCE).unwrap();
        assert!(lock.ends_with("FOR UPDATE OF t"));
        assert_eq!(binds, 2);
        let (write, binds) =
            planned_statement(crate::adapters::native_read_sql::WRITE_ATTACHMENT_VERSION_STEP).unwrap();
        assert_eq!(
            write,
            "UPDATE staff_projects SET version=version+1,updated_at=? WHERE id=? AND version=? AND company_id=?"
        );
        assert_eq!(binds, 4);
        assert!(planned_statement("projects_rd_unknown").is_none());
        assert!(planned_statement("projects_guard_unknown").is_none());
        assert!(planned_statement("projects_lock_unknown").is_none());
        assert!(planned_statement("projects_write_unknown").is_none());
    }

    #[test]
    fn duplicate_targets_are_refused() {
        let reader: Arc<dyn ProjectActualsRead> = Arc::new(Empty);
        let targets = vec![
            LaneTarget { host: "acme.jesadakorn.com".into(), holding_slug: "acme".into(), holding_id: HoldingId::new("holding-acme").unwrap() },
            LaneTarget { host: "acme.jesadakorn.com".into(), holding_slug: "acme".into(), holding_id: HoldingId::new("holding-acme").unwrap() },
        ];
        assert_eq!(
            router_with_reader(reader, targets).err().unwrap().code,
            "PROJECT_ACTUALS_LANE27_CONFIG_INVALID"
        );
    }

    #[test]
    fn no_targets_are_refused() {
        let reader: Arc<dyn ProjectActualsRead> = Arc::new(Empty);
        assert!(router_with_reader(reader, vec![]).is_err());
    }

    #[test]
    fn error_mapping_is_fail_closed() {
        assert_eq!(status(FailureKind::Unavailable), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(status(FailureKind::InvalidInput), StatusCode::UNPROCESSABLE_ENTITY);
    }

    /// Proves the per-target map routes each Holding to its own injected reader
    /// (the same path `router_for_holdings` uses with one pool per Holding).
    #[test]
    fn two_targets_route_to_two_distinct_readers() {
        let acme: Arc<dyn ProjectActualsRead> = Arc::new(Empty);
        let northstar: Arc<dyn ProjectActualsRead> = Arc::new(Empty);
        assert!(!Arc::ptr_eq(&acme, &northstar));
        let pairs = vec![
            (
                LaneTarget { host: "acme.jesadakorn.com".into(), holding_slug: "acme".into(), holding_id: HoldingId::new("holding-acme").unwrap() },
                acme.clone(),
            ),
            (
                LaneTarget { host: "northstar.jesadakorn.com".into(), holding_slug: "northstar".into(), holding_id: HoldingId::new("holding-northstar").unwrap() },
                northstar.clone(),
            ),
        ];
        let state = state_from_readers(pairs.clone()).unwrap();
        assert_eq!(state.targets.len(), 2);
        assert!(router_with_readers(pairs).is_ok());

        let request = |host: &'static str| {
            Request::builder()
                .header(header::HOST, host)
                .header(CONTEXT_COMPANY, "company-1")
                .header(CONTEXT_USER, "user-1")
                .header(CONTEXT_PROJECT, "project-1")
                .body(Body::empty())
                .unwrap()
        };
        let (routed_acme, _) = request_scope(
            &state,
            &request("acme.jesadakorn.com"),
            "acme",
        )
        .unwrap();
        let (routed_northstar, _) = request_scope(
            &state,
            &request("northstar.jesadakorn.com"),
            "northstar",
        )
        .unwrap();
        assert!(Arc::ptr_eq(&routed_acme, &acme));
        assert!(Arc::ptr_eq(&routed_northstar, &northstar));
        assert!(!Arc::ptr_eq(&routed_acme, &routed_northstar));
    }

    #[test]
    fn handoff_routes_require_their_own_bounded_identity() {
        let reader: Arc<dyn ProjectActualsRead> = Arc::new(Empty);
        let state = state_from_readers(vec![(
            LaneTarget { host: "acme.jesadakorn.com".into(), holding_slug: "acme".into(), holding_id: HoldingId::new("holding-acme").unwrap() },
            reader,
        )])
        .unwrap();
        let request = |handoff: bool| {
            let mut builder = Request::builder()
                .header(header::HOST, "acme.jesadakorn.com")
                .header(CONTEXT_COMPANY, "company-1")
                .header(CONTEXT_USER, "user-1");
            if handoff {
                builder = builder.header(CONTEXT_HANDOFF, "handoff-1");
            }
            builder.body(Body::empty()).unwrap()
        };
        assert!(request_handoff_scope(&state, &request(false), "acme", false, false).is_ok());
        assert!(request_handoff_scope(&state, &request(false), "acme", true, false).is_err());
        assert!(request_handoff_scope(&state, &request(false), "acme", false, true).is_err());
        let scoped = request_handoff_scope(&state, &request(true), "acme", false, true).unwrap();
        assert_eq!(scoped.1.handoff, "handoff-1");
        assert_eq!(scoped.1.company, "company-1");
    }

    /// The point read carries a Project identity; the list read carries only
    /// Company + user and must not accept a caller-supplied Project.
    #[test]
    fn visible_project_scopes_are_bounded_per_route() {
        let reader: Arc<dyn ProjectActualsRead> = Arc::new(Empty);
        let state = state_from_readers(vec![(
            LaneTarget { host: "acme.jesadakorn.com".into(), holding_slug: "acme".into(), holding_id: HoldingId::new("holding-acme").unwrap() },
            reader,
        )])
        .unwrap();
        let request = |with_project: bool| {
            let mut builder = Request::builder()
                .header(header::HOST, "acme.jesadakorn.com")
                .header(CONTEXT_COMPANY, "company-1")
                .header(CONTEXT_USER, "user-1");
            if with_project {
                builder = builder.header(CONTEXT_PROJECT, "project-1");
            }
            builder.body(Body::empty()).unwrap()
        };
        assert!(request_scope(&state, &request(false), "acme").is_err());
        let (_, point) = request_scope(&state, &request(true), "acme").unwrap();
        assert_eq!(point.project, "project-1");
        let (_, list) = request_company_scope(&state, &request(false), "acme").unwrap();
        assert!(list.project.is_empty());
        assert_eq!(list.company, "company-1");
    }

    fn plan_state(
        reader: Arc<dyn ProjectActualsRead>,
    ) -> Arc<LaneState> {
        Arc::new(
            state_from_readers(vec![(
                LaneTarget {
                    host: "acme.jesadakorn.com".into(),
                    holding_slug: "acme".into(),
                    holding_id: HoldingId::new("holding-acme").unwrap(),
                },
                reader,
            )])
            .unwrap(),
        )
    }

    fn post_plan(host: &str, body: &str) -> Request {
        Request::builder()
            .method("POST")
            .header(header::HOST, host)
            .header(CONTEXT_COMPANY, "company-1")
            .header(CONTEXT_USER, "user-1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    fn empty_plan_state() -> Arc<LaneState> {
        plan_state(Arc::new(Empty))
    }

    async fn planned_with(
        state: Arc<LaneState>,
        slug: &str,
        request: Request,
    ) -> (u16, serde_json::Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn plan_returns_metadata_without_execution_and_resolves_company() {
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-2"]}"#;
        let (status, payload) = planned_with(empty_plan_state(), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["kind"], "projects_rd_task_alert_image");
        assert_eq!(payload["data"]["branch"], "read");
        assert_eq!(
            payload["data"]["planRef"],
            plan_ref("projects_rd_task_alert_image", &[serde_json::json!("task-1"), serde_json::json!("company-1")])
        );
        assert!(payload["data"]["statements"][0]["sql"].as_str().unwrap().starts_with("SELECT "));
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["task-1", "company-1"])
        );
        assert!(payload["data"].get("rows").is_none());
        assert!(payload["data"].get("affected").is_none());
    }

    #[tokio::test]
    async fn plan_carries_unicode_values_verbatim() {
        let body = serde_json::json!({
            "kind": "projects_rd_task_alert_image",
            "values": ["\u{0e01}task-\u{1f600}", "company-2"]
        })
        .to_string();
        let (status, payload) = planned_with(empty_plan_state(), "acme", post_plan("acme.jesadakorn.com", &body)).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["\u{0e01}task-\u{1f600}", "company-1"])
        );
        assert!(payload["data"].get("rows").is_none());
    }

    #[tokio::test]
    async fn guards_locks_and_writes_plan_without_execution() {
        let state = empty_plan_state();
        let guard_body =
            r#"{"kind":"projects_guard_attachment_project_version","values":["project-1","company-2",3]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", guard_body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["branch"], "guard");
        assert_eq!(payload["data"]["statements"][0]["values"], serde_json::json!(["project-1", "company-1", 3]));
        assert!(payload["data"].get("rows").is_none());
        let lock_body =
            r#"{"kind":"projects_lock_project_share","values":["project-1","company-2"]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", lock_body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["branch"], "lock");
        assert!(payload["data"]["statements"][0]["sql"].as_str().unwrap().ends_with("FOR SHARE"));
        assert_eq!(payload["data"]["statements"][0]["values"], serde_json::json!(["project-1", "company-1"]));
        assert!(payload["data"].get("rows").is_none());
        let table_lock_body =
            r#"{"kind":"projects_lock_project_members_share","values":[]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", table_lock_body)).await;
        assert_eq!(status, 200);
        assert!(payload["data"]["statements"][0]["sql"].as_str().unwrap().starts_with("LOCK TABLE"));
        assert!(payload["data"].get("rows").is_none());
        assert!(payload["data"].get("affected").is_none());
        let write_body =
            r#"{"kind":"projects_write_attachment_version_step","values":["now","project-1",1,"company-2"]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", write_body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["branch"], "write");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "UPDATE staff_projects SET version=version+1,updated_at=? WHERE id=? AND version=? AND company_id=?"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], serde_json::json!(["now", "project-1", 1, "company-1"]));
        assert!(payload["data"].get("affected").is_none());
        assert!(payload["data"].get("rows").is_none());
    }

    #[tokio::test]
    async fn fragments_stay_planned_without_execution() {
        let state = empty_plan_state();
        for body in [
            r#"{"kind":"projects_rd_fragment_task_owner_ht","values":[]}"#,
            r#"{"kind":"projects_rd_fragment_handover_p","values":[]}"#,
            r#"{"kind":"projects_rd_fragment_audience_tail","values":[]}"#,
            r#"{"kind":"projects_rd_fragment_task_purchase_head","values":[]}"#,
        ] {
            let (status, payload) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
            assert_eq!(status, 200, "{body}");
            assert_eq!(payload["data"]["branch"], "fragment", "{body}");
            assert!(payload["data"]["statements"][0]["sql"].is_string(), "{body}");
            assert!(payload["data"].get("rows").is_none(), "{body}");
            assert!(payload["data"].get("affected").is_none(), "{body}");
        }
    }

    #[tokio::test]
    async fn authorization_gates_precede_planning() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-1"]}"#;
        let (status, _) =
            planned_with(state.clone(), "acme", post_plan("other.jesadakorn.com", body)).await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(state.clone(), "northstar", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 404);
        for bad in [
            r#"{"kind":"projects_rd_unknown","values":[]}"#,
            r#"{"kind":"projects_rd_task_alert_image","values":["task-1"]}"#,
            r#"{"kind":"projects_write_attachment_version_step","values":["now","project-1",1]}"#,
            r#"{"kind":"projects_guard_attachment_project_version","values":["project-1","company-1"]}"#,
            r#"{"kind":"projects_lock_project_share","values":["project-1"]}"#,
            r#"{"kind":"SELECT * FROM staff_projects","values":[]}"#,
        ] {
            let (status, _) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", bad)).await;
            assert_eq!(status, 422, "{bad}");
        }
    }

    #[tokio::test]
    async fn plan_without_actor_context_is_unauthenticated() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-1"]}"#;
        let mut request = post_plan("acme.jesadakorn.com", body);
        request.headers_mut().remove(CONTEXT_USER);
        let (status, payload) = planned_with(state.clone(), "acme", request).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
        let fragment_body = r#"{"kind":"projects_rd_fragment_task_owner_ht","values":[]}"#;
        let mut fragment_request = post_plan("acme.jesadakorn.com", fragment_body);
        fragment_request.headers_mut().remove(CONTEXT_USER);
        let (status, payload) =
            planned_with(state.clone(), "acme", fragment_request).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        let missing_host_request = Request::builder()
            .method("POST")
            .header(header::HOST, "other.jesadakorn.com")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let (status, _) = planned_with(state, "acme", missing_host_request).await;
        assert_eq!(status, 404);
    }

    #[tokio::test]
    async fn identity_and_bypass_binds_resolve_from_context() {
        let state = empty_plan_state();
        let purchase_body = r#"{"kind":"projects_rd_purchase_source","values":["project-1","company-2",true,"user-2","user-3"]}"#;
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", purchase_body)).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["project-1", "company-1", false, "user-1", "user-1"])
        );
        assert!(payload["data"].get("rows").is_none());
        let owner_body = r#"{"kind":"projects_rd_attachment_project_owner","values":["user-2","project-1","company-2","user-3","user-4"]}"#;
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", owner_body)).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["user-1", "project-1", "company-1", "user-1", "user-1"])
        );
        let receipt_body = r#"{"kind":"projects_rd_command_receipt_operation","values":["command-1","user-2","company-2"]}"#;
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", receipt_body)).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["command-1", "user-1", "company-1"])
        );
    }

    #[tokio::test]
    async fn assignment_and_role_binds_require_actor_context() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_assignment_version","values":["assignment-2","user-2","company-2","role-2"]}"#;
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        let request = Request::builder()
            .method("POST")
            .header(header::HOST, "acme.jesadakorn.com")
            .header(CONTEXT_COMPANY, "company-1")
            .header(CONTEXT_USER, "user-1")
            .header(CONTEXT_ASSIGNMENT, "assignment-1")
            .header(CONTEXT_ROLE, "role-1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let (status, payload) = planned_with(state, "acme", request).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["assignment-1", "user-1", "company-1", "role-1"])
        );
    }

    #[test]
    fn plan_ref_is_stable_and_value_bound() {
        let first = plan_ref("projects_rd_task_image", &[serde_json::json!("task-1")]);
        assert_eq!(first, plan_ref("projects_rd_task_image", &[serde_json::json!("task-1")]));
        assert_ne!(first, plan_ref("projects_rd_task_image", &[serde_json::json!("task-2")]));
        assert_ne!(first, plan_ref("projects_rd_task_alert_image", &[serde_json::json!("task-1")]));
        assert_eq!(first.len(), 32);
    }

    #[test]
    fn resolve_identity_binds_covers_viewer_cte_and_quoted_placeholders() {
        let actor = ActorContext {
            company: "company-1".into(),
            user: "user-1".into(),
            assignment: Some("assignment-1".into()),
            role: Some("role-1".into()),
        };
        let sql = "SELECT ?::text user_id,?::text assignment_id,?::text role,?::text company_id,'?',?::boolean";
        let resolved = resolve_identity_binds(
            sql,
            &[
                serde_json::json!("user-x"),
                serde_json::json!("assignment-x"),
                serde_json::json!("role-x"),
                serde_json::json!("company-x"),
                serde_json::json!(true),
            ],
            &actor,
        )
        .unwrap();
        assert_eq!(
            serde_json::Value::Array(resolved),
            serde_json::json!(["user-1", "assignment-1", "role-1", "company-1", false])
        );
        let without_assignment = ActorContext {
            assignment: None,
            ..actor.clone()
        };
        let error = resolve_identity_binds(
            sql,
            &[
                serde_json::json!("user-x"),
                serde_json::json!("assignment-x"),
                serde_json::json!("role-x"),
                serde_json::json!("company-x"),
                serde_json::json!(true),
            ],
            &without_assignment,
        )
        .unwrap_err();
        assert_eq!(error.code, "SIGN_IN_REQUIRED");
    }

    #[tokio::test]
    async fn optional_project_reference_resolves_company_from_context() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_optional_project_reference","values":["company-2"]}"#;
        let (status, payload) =
            planned_with(state, "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["kind"], "projects_rd_optional_project_reference");
        assert_eq!(payload["data"]["branch"], "read");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT (TRUE AND TRUE) allowed FROM (SELECT ?::text company_id) project_reference"
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["company-1"])
        );
        assert_eq!(
            payload["data"]["planRef"],
            plan_ref(
                "projects_rd_optional_project_reference",
                &[serde_json::json!("company-1")]
            )
        );
    }

    #[tokio::test]
    async fn optional_project_reference_without_actor_context_is_unauthenticated() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_optional_project_reference","values":["company-1"]}"#;
        let mut missing_user = post_plan("acme.jesadakorn.com", body);
        missing_user.headers_mut().remove(CONTEXT_USER);
        let (status, payload) = planned_with(state.clone(), "acme", missing_user).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
        let mut missing_company = post_plan("acme.jesadakorn.com", body);
        missing_company.headers_mut().remove(CONTEXT_COMPANY);
        let (status, payload) = planned_with(state, "acme", missing_company).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
    }

    #[tokio::test]
    async fn optional_project_reference_rejects_wrong_bind_count() {
        let state = empty_plan_state();
        for body in [
            r#"{"kind":"projects_rd_optional_project_reference","values":[]}"#,
            r#"{"kind":"projects_rd_optional_project_reference","values":["company-1","extra"]}"#,
        ] {
            let (status, payload) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
            assert_eq!(status, 422, "{body}");
            assert!(payload["data"].is_null());
        }
    }

    #[tokio::test]
    async fn optional_project_reference_rejects_malformed_optional_context() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_optional_project_reference","values":["company-1"]}"#;
        let mut request = post_plan("acme.jesadakorn.com", body);
        request
            .headers_mut()
            .insert(CONTEXT_ASSIGNMENT, HeaderValue::from_static("not a valid id"));
        let (status, payload) = planned_with(state, "acme", request).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
    }

    #[tokio::test]
    async fn purchase_target_binds_resolve_actor_company() {
        let state = empty_plan_state();
        let cases = [
            (
                r#"{"kind":"projects_rd_purchase_target_milestone","values":["company-2","milestone-1"]}"#,
                serde_json::json!(["company-1", "milestone-1"]),
            ),
            (
                r#"{"kind":"projects_rd_purchase_target_work_log","values":["company-2","work-log-1"]}"#,
                serde_json::json!(["company-1", "work-log-1"]),
            ),
            (
                r#"{"kind":"projects_rd_purchase_target_work_date","values":["company-2","project-1","2027-01-01","user-2"]}"#,
                serde_json::json!(["company-1", "project-1", "2027-01-01", "user-1"]),
            ),
            (
                r#"{"kind":"projects_rd_purchase_target_allocation","values":["company-2","allocation-1"]}"#,
                serde_json::json!(["company-1", "allocation-1"]),
            ),
            (
                r#"{"kind":"projects_rd_purchase_target_cost_line","values":["company-2","project-1","journal-1"]}"#,
                serde_json::json!(["company-1", "project-1", "journal-1"]),
            ),
            (
                r#"{"kind":"projects_rd_purchase_target_handoff","values":["company-2","handoff-1"]}"#,
                serde_json::json!(["company-1", "handoff-1"]),
            ),
        ];
        for (body, expected) in cases {
            let (status, payload) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
            assert_eq!(status, 200, "{body}");
            assert_eq!(payload["data"]["branch"], "read", "{body}");
            assert_eq!(payload["data"]["statements"][0]["values"], expected, "{body}");
            assert!(payload["data"].get("rows").is_none(), "{body}");
        }
    }

    #[tokio::test]
    async fn purchase_assignment_authority_binds_resolve_actor_context() {
        let state = empty_plan_state();
        let body = r#"{"kind":"projects_rd_purchase_assignment_authority","values":["assignment-2","user-2","role-2","projects.purchase.read","company-2","branch-1","department-1"]}"#;
        let request = Request::builder()
            .method("POST")
            .header(header::HOST, "acme.jesadakorn.com")
            .header(CONTEXT_COMPANY, "company-1")
            .header(CONTEXT_USER, "user-1")
            .header(CONTEXT_ASSIGNMENT, "assignment-1")
            .header(CONTEXT_ROLE, "role-1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let (status, payload) = planned_with(state.clone(), "acme", request).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["kind"], "projects_rd_purchase_assignment_authority");
        assert_eq!(payload["data"]["branch"], "read");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["assignment-1", "user-1", "role-1", "projects.purchase.read", "company-1", "branch-1", "department-1"])
        );
        assert_eq!(
            payload["data"]["planRef"],
            plan_ref(
                "projects_rd_purchase_assignment_authority",
                &[
                    serde_json::json!("assignment-1"),
                    serde_json::json!("user-1"),
                    serde_json::json!("role-1"),
                    serde_json::json!("projects.purchase.read"),
                    serde_json::json!("company-1"),
                    serde_json::json!("branch-1"),
                    serde_json::json!("department-1"),
                ]
            )
        );
        assert!(payload["data"].get("rows").is_none());
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
        let missing_role = Request::builder()
            .method("POST")
            .header(header::HOST, "acme.jesadakorn.com")
            .header(CONTEXT_COMPANY, "company-1")
            .header(CONTEXT_USER, "user-1")
            .header(CONTEXT_ASSIGNMENT, "assignment-1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let (status, payload) = planned_with(state.clone(), "acme", missing_role).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
        let mut missing_user = post_plan("acme.jesadakorn.com", body);
        missing_user.headers_mut().remove(CONTEXT_USER);
        let (status, payload) = planned_with(state.clone(), "acme", missing_user).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(payload["data"].is_null());
        for bad in [
            r#"{"kind":"projects_rd_purchase_assignment_authority","values":["assignment-1","user-1","role-1","projects.purchase.read","company-1","branch-1"]}"#,
            r#"{"kind":"projects_rd_purchase_assignment_authority","values":["assignment-1","user-1","role-1","projects.purchase.read","company-1","branch-1","department-1","extra"]}"#,
        ] {
            let (status, payload) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", bad)).await;
            assert_eq!(status, 422, "{bad}");
            assert!(payload["data"].is_null());
        }
    }
}
