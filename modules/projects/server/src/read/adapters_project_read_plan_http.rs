use crate::native_lane_27::LaneTarget;
use crate::native_lane_27::domain::{invalid, valid_slug};
use crate::read::adapters_native_read_plan as native_read_plan;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub(crate) const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");

pub(crate) fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub(crate) fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECT_ACTUALS_LANE27_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub(crate) fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub(crate) fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

pub(crate) fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(crate) fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

pub(crate) fn bounded(body: serde_json::Value) -> Response {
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

struct PlanState {
    targets: BTreeMap<(String, String), ()>,
}

fn state_from_targets(targets: Vec<LaneTarget>) -> Result<PlanState, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), ())
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(PlanState { targets: configured })
}

fn router_from_state(state: PlanState) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(state))
}

pub fn router_for_holdings(targets: Vec<LaneTarget>) -> Result<Router, BusinessError> {
    Ok(router_from_state(state_from_targets(targets)?))
}

fn target_known(state: &PlanState, request: &Request, slug: &str) -> Result<(), BusinessError> {
    let host = unique_header(request.headers(), header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    if state.targets.contains_key(&(host.to_owned(), slug.to_owned())) {
        Ok(())
    } else {
        Err(missing())
    }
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
    if let Some(guard) = crate::read::adapters_native_guard_sql::guard_statement(kind) {
        return Some((PlanBranch::Guard, guard.condition, guard.bind_count));
    }
    if let Some(write) = crate::read::adapters_native_read_sql::write_statement(kind) {
        return Some((PlanBranch::Write, write.sql, write.bind_count));
    }
    if let Some(lock) = crate::read::adapters_native_lock_sql::lock_statement(kind) {
        return Some((PlanBranch::Lock, lock.sql, lock.bind_count));
    }
    let read = crate::read::adapters_native_read_sql::read_statement(kind)?;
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
    State(state): State<Arc<PlanState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        target_known(&state, &request, &slug)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::Body;
    use erpx_platform_shared_server::public::HoldingId;

    #[test]
    fn plan_route_resolves_only_registered_reads_guards_locks_and_writes() {
        assert_eq!(
            plan_branch(crate::read::adapters_native_read_sql::RD_TASK_ALERT_IMAGE)
                .unwrap()
                .0,
            PlanBranch::Read
        );
        assert_eq!(
            plan_branch(crate::read::adapters_native_guard_sql::GUARD_ATTACHMENT_PROJECT_VERSION)
                .unwrap()
                .0,
            PlanBranch::Guard
        );
        assert_eq!(
            plan_branch(crate::read::adapters_native_lock_sql::PROJECTS_LOCK_ALERT_SOURCE)
                .unwrap()
                .0,
            PlanBranch::Lock
        );
        assert_eq!(
            plan_branch(crate::read::adapters_native_read_sql::WRITE_ATTACHMENT_VERSION_STEP)
                .unwrap()
                .0,
            PlanBranch::Write
        );
        assert_eq!(
            plan_branch(crate::read::adapters_native_read_sql::RD_FRAGMENT_TASK_OWNER_HT)
                .unwrap()
                .0,
            PlanBranch::Fragment
        );
        assert!(plan_branch("projects_rd_unknown").is_none());
        let (sql, binds) =
            planned_statement(crate::read::adapters_native_read_sql::RD_TASK_ALERT_IMAGE).unwrap();
        assert!(sql.starts_with("SELECT "));
        assert_eq!(binds, 2);
        let (condition, binds) =
            planned_statement(crate::read::adapters_native_guard_sql::GUARD_ATTACHMENT_PROJECT_VERSION)
                .unwrap();
        assert!(condition.starts_with("EXISTS(SELECT 1"));
        assert_eq!(binds, 3);
        let (lock, binds) =
            planned_statement(crate::read::adapters_native_lock_sql::PROJECTS_LOCK_ALERT_SOURCE).unwrap();
        assert!(lock.ends_with("FOR UPDATE OF t"));
        assert_eq!(binds, 2);
        let (write, binds) =
            planned_statement(crate::read::adapters_native_read_sql::WRITE_ATTACHMENT_VERSION_STEP).unwrap();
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
    fn plan_router_refuses_invalid_targets() {
        let valid = LaneTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: HoldingId::new("holding-acme").unwrap(),
        };
        assert!(router_for_holdings(vec![valid.clone()]).is_ok());
        let cases = vec![
            vec![],
            vec![valid.clone(), valid.clone()],
            vec![LaneTarget {
                host: String::new(),
                ..valid.clone()
            }],
            vec![LaneTarget {
                holding_slug: "Acme".into(),
                ..valid
            }],
        ];
        for targets in cases {
            assert_eq!(
                router_for_holdings(targets).err().unwrap().code,
                "PROJECT_ACTUALS_LANE27_CONFIG_INVALID"
            );
        }
    }

    fn plan_state() -> Arc<PlanState> {
        Arc::new(
            state_from_targets(vec![LaneTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                holding_id: HoldingId::new("holding-acme").unwrap(),
            }])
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

    async fn planned_with(
        state: Arc<PlanState>,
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
        let (status, payload) = planned_with(plan_state(), "acme", post_plan("acme.jesadakorn.com", body)).await;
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
        let (status, payload) = planned_with(plan_state(), "acme", post_plan("acme.jesadakorn.com", &body)).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["\u{0e01}task-\u{1f600}", "company-1"])
        );
        assert!(payload["data"].get("rows").is_none());
    }

    #[tokio::test]
    async fn guards_locks_and_writes_plan_without_execution() {
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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
        let state = plan_state();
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

    #[tokio::test]
    async fn purchase_and_optional_sites_resolve_actor_and_reject_invalid() {
        let state = plan_state();
        let cases = [
            (
                r#"{"kind":"projects_rd_purchase_target_milestone","values":["company-2","milestone-1"]}"#,
                serde_json::json!(["company-1", "milestone-1"]),
            ),
            (
                r#"{"kind":"projects_rd_purchase_target_work_date","values":["company-2","project-1","2027-01-01","user-2"]}"#,
                serde_json::json!(["company-1", "project-1", "2027-01-01", "user-1"]),
            ),
            (
                r#"{"kind":"projects_rd_command_receipt_operation","values":["key-1","user-2","company-2"]}"#,
                serde_json::json!(["key-1", "user-1", "company-1"]),
            ),
            (
                r#"{"kind":"projects_rd_optional_project_reference","values":["company-2"]}"#,
                serde_json::json!(["company-1"]),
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
        let source_body = r#"{"kind":"projects_rd_purchase_source","values":["project-1","company-2",true,"user-2","user-3"]}"#;
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", source_body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["statements"][0]["values"][0], "project-1");
        assert_eq!(payload["data"]["statements"][0]["values"][1], "company-1");
        assert_eq!(payload["data"]["statements"][0]["values"][3], "user-1");
        assert_eq!(payload["data"]["statements"][0]["values"][4], "user-1");
        let authority_body = r#"{"kind":"projects_rd_purchase_assignment_authority","values":["assignment-2","user-2","role-2","projects.purchase.read","company-2","branch-1","department-1"]}"#;
        let authority_request = Request::builder()
            .method("POST")
            .header(header::HOST, "acme.jesadakorn.com")
            .header(CONTEXT_COMPANY, "company-1")
            .header(CONTEXT_USER, "user-1")
            .header(CONTEXT_ASSIGNMENT, "assignment-1")
            .header(CONTEXT_ROLE, "role-1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(authority_body.to_owned()))
            .unwrap();
        let (status, payload) = planned_with(state.clone(), "acme", authority_request).await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["assignment-1", "user-1", "role-1", "projects.purchase.read", "company-1", "branch-1", "department-1"])
        );
        for body in [
            r#"{"kind":"projects_rd_purchase_target_milestone","values":["company-1","milestone-1"]}"#,
            r#"{"kind":"projects_rd_purchase_source","values":["project-1","company-1",true,"user-1","user-1"]}"#,
            r#"{"kind":"projects_rd_command_receipt_operation","values":["key-1","user-1","company-1"]}"#,
            r#"{"kind":"projects_rd_optional_project_reference","values":["company-1"]}"#,
            r#"{"kind":"projects_rd_purchase_assignment_authority","values":["assignment-1","user-1","role-1","projects.purchase.read","company-1","branch-1","department-1"]}"#,
        ] {
            let mut request = post_plan("acme.jesadakorn.com", body);
            request.headers_mut().remove(CONTEXT_USER);
            let (status, payload) =
                planned_with(state.clone(), "acme", request).await;
            assert_eq!(status, 401, "{body}");
            assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED", "{body}");
            assert!(payload["data"].is_null(), "{body}");
            let mut request = post_plan("acme.jesadakorn.com", body);
            request.headers_mut().remove(CONTEXT_COMPANY);
            let (status, payload) =
                planned_with(state.clone(), "acme", request).await;
            assert_eq!(status, 401, "{body}");
            assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED", "{body}");
            assert!(payload["data"].is_null(), "{body}");
        }
        let mut malformed = post_plan(
            "acme.jesadakorn.com",
            r#"{"kind":"projects_rd_command_receipt_operation","values":["key-1","user-1","company-1"]}"#,
        );
        malformed
            .headers_mut()
            .insert(CONTEXT_ASSIGNMENT, HeaderValue::from_static("not a valid id"));
        let (status, payload) = planned_with(state.clone(), "acme", malformed).await;
        assert_eq!(status, 401);
        assert_eq!(payload["error"]["code"], "SIGN_IN_REQUIRED");
        for body in [
            r#"{"kind":"projects_rd_purchase_target_milestone","values":["company-1"]}"#,
            r#"{"kind":"projects_rd_purchase_source","values":["project-1","company-1",true,"user-1"]}"#,
            r#"{"kind":"projects_rd_command_receipt_operation","values":["key-1","user-1"]}"#,
            r#"{"kind":"projects_rd_optional_project_reference","values":[]}"#,
            r#"{"kind":"projects_rd_purchase_assignment_authority","values":["assignment-1","user-1","role-1","projects.purchase.read","company-1","branch-1"]}"#,
        ] {
            let (status, payload) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
            assert_eq!(status, 422, "{body}");
            assert!(payload["data"].is_null(), "{body}");
        }
    }
}
