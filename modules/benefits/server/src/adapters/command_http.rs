//! Native Benefits command HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin, one Idempotency-Key, bounded JSON object and business-error mapping.
//! Normal Account session resolution, current IAM, package admission and the
//! serializable owner transaction remain composition responsibilities behind
//! [`BenefitsCommandHttpBackend`].
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use crate::adapters::native_benefit_lock_sql::lock_statement;
use crate::adapters::benefits_plan_execute::{PlanDispatch, command_plan_executes};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use crate::adapters::benefit_source_read_scope::{
    BenefitSourceReadScopeActor, BenefitSourceReadScopeAuthority, benefit_source_read_scope_inbox,
    benefit_source_read_scope_records, benefit_source_read_scope_staff,
};
use crate::adapters::native_owner_read_sql::{is_eng, plan_eng_statement, read_statement, write_statement};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type BenefitsCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BenefitsCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a serde_json::Value,
    pub key: &'a CommandKey,
}

#[derive(Clone, Debug)]
pub struct BenefitsCommandHttpResponse {
    /// Owner command result. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl BenefitsCommandHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account/IAM/package/owner-unit adapter. The router never
/// mints a session, actor, Company, permission, purchase or Learning receipt.
pub trait BenefitsCommandHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: BenefitsCommandHttpRequest<'a>,
    ) -> BenefitsCommandHttpFuture<'a, BenefitsCommandHttpResponse>;
}

pub type BenefitsPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct BenefitsPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [serde_json::Value],
}

pub trait BenefitsPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: BenefitsPlanExecuteRequest<'a>,
    ) -> BenefitsPlanExecuteFuture<'a>;
}

pub struct BenefitsCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BenefitsCommandHttpBackend>,
}

struct BenefitsCommandHttpState {
    targets: BTreeMap<(String, String), BenefitsCommandHttpTarget>,
    plan_executor: Option<Arc<dyn BenefitsPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "BENEFITS_COMMAND_REQUEST_INVALID",
        "Use one bounded Benefits command.",
    )
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "BENEFITS_COMMAND_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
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
    state: &'a BenefitsCommandHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a BenefitsCommandHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn benefits_command_http_router(
    targets: Vec<BenefitsCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    benefits_command_http_router_with_plan_executor(targets, None)
}

pub fn benefits_command_http_router_with_plan_executor(
    targets: Vec<BenefitsCommandHttpTarget>,
    plan_executor: Option<Arc<dyn BenefitsPlanExecutePort>>,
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
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/benefits",
            post(run_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/benefits/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(BenefitsCommandHttpState {
            targets: configured,
            plan_executor,
        })))
}

pub fn benefits_command_http_router_for_holdings(
    targets: Vec<(BenefitsCommandHttpTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut plain = Vec::with_capacity(targets.len());
    let mut pools = Vec::with_capacity(targets.len());
    for (target, pool) in targets {
        pools.push((
            (target.host.clone(), target.holding_slug.clone()),
            pool,
        ));
        plain.push(target);
    }
    benefits_command_http_router_with_plan_executor(
        plain,
        Some(Arc::new(PlanDispatch::pools(pools))),
    )
}

fn scope_text(value: &serde_json::Value, key: &str) -> Result<Option<String>, BusinessError> {
    match value.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) if text.chars().count() <= 512 => Ok(Some(text.clone())),
        _ => Err(malformed()),
    }
}
fn scope_required(value: &serde_json::Value, key: &str) -> Result<String, BusinessError> {
    scope_text(value, key)?.filter(|text| !text.is_empty() && text.chars().count() <= 256).ok_or_else(malformed)
}
fn scope_int(value: &serde_json::Value, key: &str) -> Result<Option<i64>, BusinessError> {
    match value.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(number)) => number.as_i64().map(Some).ok_or_else(malformed),
        _ => Err(malformed()),
    }
}
fn scope_strings(value: &serde_json::Value, key: &str) -> Result<Vec<String>, BusinessError> {
    let items = value.get(key).and_then(serde_json::Value::as_array).filter(|items| items.len() <= 256).ok_or_else(malformed)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item.as_str().filter(|text| text.chars().count() <= 256).ok_or_else(malformed)?;
        out.push(text.to_owned());
    }
    Ok(out)
}
/// Structured actor-facts scope-fragment plan: the Rust owner renders the
/// registered `benefits_rd_scope_fragment_<surface>_*` fragment (or its ENG
/// template with `scheduled` spliced) and binds, exactly as the in-process
/// `benefit_source_read_scope_*` fns do for records search. Only bounded
/// actor facts and the scheduled string cross the wire; no SQL does.
fn plan_source_scope(scope: &serde_json::Value) -> Result<serde_json::Value, BusinessError> {
    let surface = scope_required(scope, "surface")?;
    let scheduled = scope.get("scheduled").and_then(serde_json::Value::as_str).filter(|text| text.chars().count() <= 32768).ok_or_else(malformed)?.to_owned();
    let actor = scope.get("actor").filter(|value| value.is_object()).ok_or_else(malformed)?;
    let authority = match actor.get("authority") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) if value.is_object() => Some(BenefitSourceReadScopeAuthority {
            session_id: scope_required(value, "sessionId")?,
            revision: scope_int(value, "revision")?.ok_or_else(malformed)?,
            assignment_version: scope_int(value, "assignmentVersion")?.ok_or_else(malformed)?,
        }),
        _ => return Err(malformed()),
    };
    let facts = BenefitSourceReadScopeActor {
        company_id: scope_required(actor, "companyId")?,
        branch_id: scope_text(actor, "branchId")?,
        department_id: scope_text(actor, "departmentId")?,
        assignment_id: scope_required(actor, "assignmentId")?,
        user_id: scope_required(actor, "userId")?,
        role: scope_required(actor, "role")?,
        permissions: scope_strings(actor, "permissions")?,
        modules: scope_strings(actor, "modules")?,
        authority,
        queued_assignment_version: scope_int(actor, "queuedAssignmentVersion")?,
        role_revision: scope_int(actor, "roleRevision")?,
        identity_version: scope_int(actor, "identityVersion")?,
        emergency_until: scope_int(actor, "emergencyUntil")?,
        hr_appointment_version: scope_int(actor, "hrAppointmentVersion")?,
    };
    let (sql, binds) = match surface.as_str() {
        "records" => benefit_source_read_scope_records(&facts, &scheduled)?,
        "staff" => benefit_source_read_scope_staff(&facts, &scheduled)?,
        "inbox" => benefit_source_read_scope_inbox(&facts, &scheduled)?,
        _ => return Err(malformed()),
    };
    let values: Vec<serde_json::Value> = binds.iter().map(|bind| match bind {
        Some(text) => serde_json::json!(text),
        None => serde_json::Value::Null,
    }).collect();
    Ok(serde_json::json!({"statements": [{"sql": sql, "values": values}]}))
}

/// Resolve one allow-listed read, lock, write or engineering-template
/// kind. Only the typed kind and its positional values cross the wire; the
/// caller executes the planned statement on its own open unit.
fn plan_read_body(body: &[u8]) -> Result<serde_json::Value, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| malformed())?;
    if let Some(scope) = value.get("sourceScope") {
        return plan_source_scope(scope);
    }
    let kind = value
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(malformed)?;
    let values = value
        .get("values")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(malformed)?;
    // Cap 72 mirrors the bridge: widest plan is the auth+hr drilldown
    // (67 binds, 69 with two ENG scheduled values), far under BODY_LIMIT.
    if values.len() > 72 {
        return Err(malformed());
    }
    if is_eng(kind) {
        // Engineering template kinds carry one trailing scheduled value;
        // the planner strictly validates and splices it (see registry).
        return plan_eng_statement(kind, values.clone())
            .map(|(sql, binds)| {
                serde_json::json!({
                    "statements": [{ "sql": sql, "values": binds }]
                })
            })
            .ok_or_else(malformed);
    }
    let (sql, bind_count) = match read_statement(kind) {
        Some(statement) => (statement.sql, statement.bind_count),
        None => match lock_statement(kind) {
            Some(statement) => (statement.sql, statement.bind_count),
            None => match write_statement(kind) {
                Some(statement) => (statement.sql, statement.bind_count),
                None => return Err(malformed()),
            },
        },
    };
    if values.len() != bind_count {
        return Err(malformed());
    }
    Ok(serde_json::json!({
        "statements": [{ "sql": sql, "values": values }]
    }))
}

async fn planned_with_rows(
    state: &BenefitsCommandHttpState,
    target: &BenefitsCommandHttpTarget,
    headers: &HeaderMap,
    body: &[u8],
    data: serde_json::Value,
) -> Result<serde_json::Value, BusinessError> {
    let Some(executor) = &state.plan_executor else {
        return Ok(data);
    };
    let parsed: serde_json::Value = serde_json::from_slice(body).map_err(|_| malformed())?;
    let Some(kind) = parsed.get("kind").and_then(serde_json::Value::as_str) else {
        return Ok(data);
    };
    let values = parsed
        .get("values")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !command_plan_executes(kind, &values) {
        return Ok(data);
    }
    let result = executor
        .execute_plan(BenefitsPlanExecuteRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            kind,
            values: &values,
        })
        .await?;
    let mut data = data;
    if let serde_json::Value::Object(object) = &mut data {
        match &result {
            serde_json::Value::Object(_) if result.get("affected").is_some() => {
                object.insert("affected".to_owned(), result["affected"].clone());
            }
            _ => {
                object.insert("rows".to_owned(), result);
            }
        }
    }
    Ok(data)
}

async fn plan_read(
    State(state): State<Arc<BenefitsCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let data = plan_read_body(&body)?;
        planned_with_rows(&state, target, &headers, &body, data).await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

async fn run_command(
    State(state): State<Arc<BenefitsCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let Some(origin) = unique_header(request.headers(), ORIGIN_HEADER)? else {
            return Err(forbidden());
        };
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = unique_header(request.headers(), KEY_HEADER)?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                )
            })
            .and_then(CommandKey::new)?;
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
        if !body.is_object() {
            return Err(malformed());
        }
        target
            .backend
            .command(BenefitsCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: &body,
                key: &key,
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
    use crate::adapters::native_benefit_lock_sql::{
        LK_PACKAGE_OBLIGATIONS_SHARE, LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE,
        LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE,
    };
    use crate::adapters::native_owner_read_sql::{
        GUARD_ATTACHMENT_PLAN_VERSION, RD_ATTACHMENT_BENEFIT_DEPENDENTS,
        RD_ATTACHMENT_BENEFIT_ELECTIONS, RD_EXEC_METRIC_ACTIVE_ELECTIONS_SOURCE_ENG_PERM_AUTH_HR_REV,
        RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN, RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR,
        RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR,
        RD_WORKSPACE_RECORD_READ_PERM_REV_NOAUTH_NOHR,
        WRITE_ATTACHMENT_VERSION_STEP_DEPENDENT, WRITE_ATTACHMENT_VERSION_STEP_ELECTION,
        WRITE_ATTACHMENT_VERSION_STEP_PLAN,
    };

    fn body(kind: &str, values: &[serde_json::Value]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "kind": kind, "values": values })).unwrap()
    }

    #[test]
    fn plans_the_registered_sensitive_fact_reads() {
        for kind in [RD_ATTACHMENT_BENEFIT_DEPENDENTS, RD_ATTACHMENT_BENEFIT_ELECTIONS] {
            let values = [
                serde_json::json!("user-1"),
                serde_json::json!("target-1"),
                serde_json::json!("company-1"),
            ];
            let reply = plan_read_body(&body(kind, &values)).expect("allowed read plan");
            let statements = reply["statements"].as_array().expect("one statement");
            assert_eq!(statements.len(), 1);
            let statement = &statements[0];
            let registered = read_statement(kind).expect("registered kind");
            assert_eq!(statement["sql"], registered.sql);
            assert_eq!(statement["values"], serde_json::json!(values));
        }
    }

    #[test]
    fn plans_the_registered_lock_kinds() {
        for kind in [
            LK_PACKAGE_OBLIGATIONS_SHARE,
            LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE,
            LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE,
        ] {
            let reply = plan_read_body(&body(kind, &[])).expect("allowed lock plan");
            let statements = reply["statements"].as_array().expect("one statement");
            assert_eq!(statements.len(), 1);
            let statement = &statements[0];
            let registered = lock_statement(kind).expect("registered lock kind");
            assert_eq!(statement["sql"], registered.sql);
            assert_eq!(statement["values"], serde_json::json!([]));
            assert!(registered.sql.starts_with("LOCK TABLE "));
        }
        assert!(
            plan_read_body(&body(LK_PACKAGE_OBLIGATIONS_SHARE, &[serde_json::json!(1)])).is_err()
        );
    }

    #[test]
    fn plans_the_registered_write_kinds() {
        for kind in [
            WRITE_ATTACHMENT_VERSION_STEP_PLAN,
            WRITE_ATTACHMENT_VERSION_STEP_DEPENDENT,
            WRITE_ATTACHMENT_VERSION_STEP_ELECTION,
        ] {
            let values = [
                serde_json::json!(123456),
                serde_json::json!("target-1"),
                serde_json::json!(7),
            ];
            let reply = plan_read_body(&body(kind, &values)).expect("allowed write plan");
            let statements = reply["statements"].as_array().expect("one statement");
            assert_eq!(statements.len(), 1);
            let statement = &statements[0];
            let registered = write_statement(kind).expect("registered write kind");
            assert_eq!(statement["sql"], registered.sql);
            assert_eq!(statement["values"], serde_json::json!(values));
            assert!(statement["sql"].as_str().expect("sql").starts_with("UPDATE benefit_"));
            assert!(read_statement(kind).is_none(), "{kind} must stay out of read_statement");
        }
        assert!(plan_read_body(&body(
            WRITE_ATTACHMENT_VERSION_STEP_PLAN,
            &[serde_json::json!(1)],
        ))
        .is_err());
    }

    #[test]
    fn plans_the_registered_eng_kinds() {
        let binds: Vec<serde_json::Value> = (0..26).map(|_| serde_json::json!("x")).collect();
        let mut with_false = binds.clone();
        with_false.push(serde_json::json!("FALSE"));
        let reply = plan_read_body(&body(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &with_false))
            .expect("allowed eng plan");
        let statements = reply["statements"].as_array().expect("one statement");
        assert_eq!(statements.len(), 1);
        let statement = &statements[0];
        let dev = read_statement(RD_WORKSPACE_RECORD_READ_PERM_REV_NOAUTH_NOHR)
            .expect("registered dev kind")
            .sql;
        assert_eq!(
            statement["sql"],
            dev.replace("AND TRUE) allowed", "AND FALSE) allowed")
        );
        assert_eq!(statement["values"], serde_json::json!(binds));
        assert!(plan_read_body(&body(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &binds)).is_err());
        let mut bad = binds.clone();
        bad.push(serde_json::json!("FALSE; DROP"));
        assert!(plan_read_body(&body(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &bad)).is_err());
    }

    #[test]
    fn plans_the_registered_drilldown_eng_kind_at_raised_cap() {
        let mut values: Vec<serde_json::Value> = (0..67).map(|_| serde_json::json!("x")).collect();
        values.push(serde_json::json!("FALSE"));
        values.push(serde_json::json!("FALSE"));
        let reply = plan_read_body(&body(
            RD_EXEC_METRIC_ACTIVE_ELECTIONS_SOURCE_ENG_PERM_AUTH_HR_REV,
            &values,
        ))
        .expect("allowed drilldown eng plan at 69 values");
        let statements = reply["statements"].as_array().expect("one statement");
        assert_eq!(statements[0]["values"].as_array().expect("binds").len(), 67);
        assert!(statements[0]["sql"].as_str().expect("sql").contains("AND FALSE) AND e.status<>"));
        assert!(statements[0]["sql"].as_str().expect("sql").contains("AND FALSE) GROUP BY"));
    }

    #[test]
    fn rejects_unknown_kinds_and_wrong_bind_counts() {
        assert!(plan_read_body(&body("benefits_rd_attachment_benefit_plans", &[])).is_err());
        assert!(plan_read_body(&body(
            RD_ATTACHMENT_BENEFIT_DEPENDENTS,
            &[serde_json::json!("user-1")],
        ))
        .is_err());
        assert!(plan_read_body(b"{not-json").is_err());
    }

    fn scope_body(surface: &str, scheduled: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "sourceScope": {
                "surface": surface,
                "scheduled": scheduled,
                "actor": {
                    "companyId": "company-1",
                    "branchId": "branch-1",
                    "departmentId": "department-1",
                    "assignmentId": "assignment-1",
                    "userId": "user-1",
                    "role": "benefits_role",
                    "permissions": ["records.read"],
                    "modules": ["benefits"],
                    "authority": null,
                    "queuedAssignmentVersion": null,
                    "roleRevision": null,
                    "identityVersion": null,
                    "emergencyUntil": null,
                    "hrAppointmentVersion": null,
                },
            },
        }))
        .unwrap()
    }

    #[test]
    fn plans_source_scope_per_surface_with_ts_bind_order() {
        use crate::adapters::benefit_source_read_scope::{
            BenefitSourceReadScopeActor, benefit_source_read_scope_inbox,
            benefit_source_read_scope_records, benefit_source_read_scope_staff,
        };
        let actor = BenefitSourceReadScopeActor {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("department-1".into()),
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "benefits_role".into(),
            permissions: vec!["records.read".into()],
            modules: vec!["benefits".into()],
            authority: None,
            queued_assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        };
        for (surface, direct) in [
            ("records", benefit_source_read_scope_records(&actor, "TRUE")),
            ("staff", benefit_source_read_scope_staff(&actor, "TRUE")),
            ("inbox", benefit_source_read_scope_inbox(&actor, "TRUE")),
        ] {
            let (sql, binds) = direct.expect("registered surface kind");
            let reply = plan_read_body(&scope_body(surface, "TRUE")).expect("source scope plan");
            let statements = reply["statements"].as_array().expect("one statement");
            assert_eq!(statements.len(), 1, "{surface}");
            assert_eq!(statements[0]["sql"], sql, "{surface}");
            let expected: Vec<serde_json::Value> = binds
                .iter()
                .map(|bind| match bind {
                    Some(text) => serde_json::json!(text),
                    None => serde_json::Value::Null,
                })
                .collect();
            assert_eq!(statements[0]["values"], serde_json::json!(expected), "{surface}");
            assert_eq!(expected.len(), 22, "{surface} base bind census");
        }
        // Retired TS scopeFacts bind order for this actor (branch,
        // department, current-assignment args, role/company, assignment,
        // user; integer pins were numbers there, decimal text here).
        let reply = plan_read_body(&scope_body("records", "TRUE")).expect("source scope plan");
        assert_eq!(
            reply["statements"][0]["values"],
            serde_json::json!([
                "branch-1", "department-1", "assignment-1", "user-1", "benefits_role",
                null, null, null, null, null, "company-1", "user-1", null, "company-1",
                "user-1", null, null, null, "benefits_role", "company-1", "assignment-1",
                "user-1",
            ])
        );
    }

    #[test]
    fn plans_source_scope_eng_scheduled_through_template() {
        let reply = plan_read_body(&scope_body("inbox", "FALSE")).expect("eng source scope plan");
        let sql = reply["statements"][0]["sql"].as_str().expect("sql");
        assert!(!sql.contains("__ENG_SCHEDULED__"));
        let values = reply["statements"][0]["values"].as_array().expect("binds");
        assert_eq!(values.len(), 22);
        assert!(plan_read_body(&scope_body("inbox", "true")).is_err());
    }

    #[test]
    fn rejects_malformed_source_scope_facts() {
        assert!(plan_read_body(&scope_body("unknown", "TRUE")).is_err());
        let mut missing_company: serde_json::Value =
            serde_json::from_slice(&scope_body("staff", "TRUE")).unwrap();
        missing_company["sourceScope"]["actor"].as_object_mut().unwrap().remove("companyId");
        assert!(plan_read_body(&serde_json::to_vec(&missing_company).unwrap()).is_err());
        let mut float_pin: serde_json::Value =
            serde_json::from_slice(&scope_body("staff", "TRUE")).unwrap();
        float_pin["sourceScope"]["actor"]["roleRevision"] = serde_json::json!(1.5);
        assert!(plan_read_body(&serde_json::to_vec(&float_pin).unwrap()).is_err());
        let mut bad_authority: serde_json::Value =
            serde_json::from_slice(&scope_body("staff", "TRUE")).unwrap();
        bad_authority["sourceScope"]["actor"]["authority"] =
            serde_json::json!({"sessionId": "session-1", "assignmentVersion": 7});
        assert!(plan_read_body(&serde_json::to_vec(&bad_authority).unwrap()).is_err());
        let mut bad_permissions: serde_json::Value =
            serde_json::from_slice(&scope_body("staff", "TRUE")).unwrap();
        bad_permissions["sourceScope"]["actor"]["permissions"] = serde_json::json!([1]);
        assert!(plan_read_body(&serde_json::to_vec(&bad_permissions).unwrap()).is_err());
    }

    #[test]
    fn slug_bound_counts_unicode_scalars() {
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(!valid_slug(&"é".repeat(128)));
        assert!(!valid_slug(&"é".repeat(129)));
    }

    #[test]
    fn scope_text_bounds_count_unicode_scalars() {
        let role = |text: String| serde_json::json!({ "role": text });
        assert!(scope_required(&role("😀".repeat(256)), "role").is_ok());
        assert!(scope_required(&role("😀".repeat(257)), "role").is_err());
        let permissions = |text: String| serde_json::json!({ "permissions": [text] });
        assert!(scope_strings(&permissions("ก".repeat(256)), "permissions").is_ok());
        assert!(scope_strings(&permissions("😀".repeat(257)), "permissions").is_err());
        assert!(scope_text(&role("😀".repeat(512)), "role").is_ok());
        assert!(scope_text(&role("😀".repeat(513)), "role").is_err());
    }

    struct Probe;

    impl BenefitsCommandHttpBackend for Probe {
        fn command<'a>(
            &'a self,
            _request: BenefitsCommandHttpRequest<'a>,
        ) -> BenefitsCommandHttpFuture<'a, BenefitsCommandHttpResponse> {
            Box::pin(async {
                Ok(BenefitsCommandHttpResponse {
                    data: serde_json::Value::Null,
                    context: serde_json::Value::Null,
                })
            })
        }
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::str::FromStr;
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgres://erpx_test@127.0.0.1:5432/erpx_test_fixture",
        )
        .unwrap();
        let config = DatabaseConfig::from_options(options).unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    fn holdings_target(host: &str, slug: &str) -> BenefitsCommandHttpTarget {
        BenefitsCommandHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: format!("https://{host}"),
            backend: Arc::new(Probe),
        }
    }

    #[tokio::test]
    async fn holdings_router_rejects_empty_and_duplicate_targets() {
        let empty = benefits_command_http_router_for_holdings(Vec::new()).unwrap_err();
        assert_eq!(empty.code, "BENEFITS_COMMAND_CONFIGURATION_INVALID");
        let duplicate = benefits_command_http_router_for_holdings(vec![
            (
                holdings_target("acme.example.test", "acme"),
                lazy_pool(),
            ),
            (
                holdings_target("acme.example.test", "acme"),
                lazy_pool(),
            ),
        ])
        .unwrap_err();
        assert_eq!(duplicate.code, "BENEFITS_COMMAND_CONFIGURATION_INVALID");
    }

    struct RecordingExecutor {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        fail: bool,
    }

    impl BenefitsPlanExecutePort for RecordingExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: BenefitsPlanExecuteRequest<'a>,
        ) -> BenefitsPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(request.kind.to_owned());
                if self.fail {
                    return Err(crate::adapters::benefits_plan_execute::unavailable());
                }
                Ok(serde_json::json!([{"allowed": true}]))
            })
        }
    }

    fn plan_state(
        executor: RecordingExecutor,
    ) -> BenefitsCommandHttpState {
        BenefitsCommandHttpState {
            targets: BTreeMap::new(),
            plan_executor: Some(Arc::new(executor)),
        }
    }

    fn plan_target() -> BenefitsCommandHttpTarget {
        BenefitsCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe),
        }
    }

    async fn planned(
        state: &BenefitsCommandHttpState,
        raw: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let data = plan_read_body(raw)?;
        planned_with_rows(
            state,
            &plan_target(),
            &HeaderMap::new(),
            raw,
            data,
        )
        .await
    }

    #[tokio::test]
    async fn plan_route_executes_only_reads_and_guards() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let state = plan_state(RecordingExecutor {
            seen: seen.clone(),
            fail: false,
        });
        let read = planned(
            &state,
            &body(
                RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
                &[serde_json::json!("company-1")],
            ),
        )
        .await
        .expect("read executes");
        assert_eq!(read["rows"], serde_json::json!([{"allowed": true}]));
        let guard = planned(
            &state,
            &body(
                GUARD_ATTACHMENT_PLAN_VERSION,
                &[
                    serde_json::json!("target-1"),
                    serde_json::json!("company-1"),
                    serde_json::json!(7),
                ],
            ),
        )
        .await
        .expect("guard executes");
        assert_eq!(guard["rows"], serde_json::json!([{"allowed": true}]));
        let mut eng_values: Vec<serde_json::Value> =
            (0..26).map(|_| serde_json::json!("x")).collect();
        eng_values.push(serde_json::json!("FALSE"));
        let eng = planned(
            &state,
            &body(RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR, &eng_values),
        )
        .await
        .expect("eng read executes");
        assert_eq!(eng["rows"], serde_json::json!([{"allowed": true}]));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
                GUARD_ATTACHMENT_PLAN_VERSION,
                RD_WORKSPACE_RECORD_ENG_PERM_REV_NOAUTH_NOHR,
            ]
        );
    }

    #[tokio::test]
    async fn plan_route_keeps_locks_writes_and_fragments_plan_only() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let state = plan_state(RecordingExecutor {
            seen: seen.clone(),
            fail: false,
        });
        let lock = planned(&state, &body(LK_PACKAGE_OBLIGATIONS_SHARE, &[]))
            .await
            .expect("lock plan");
        assert!(lock.get("rows").is_none());
        let write = planned(
            &state,
            &body(
                WRITE_ATTACHMENT_VERSION_STEP_PLAN,
                &[
                    serde_json::json!(1_700_000_000_000_i64),
                    serde_json::json!("target-1"),
                    serde_json::json!(1),
                ],
            ),
        )
        .await
        .expect("write plan");
        assert!(write.get("rows").is_none());
        assert!(write.get("affected").is_none());
        let fragment_values: Vec<serde_json::Value> =
            (0..24).map(|_| serde_json::json!("x")).collect();
        let fragment = planned(
            &state,
            &body(
                RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_NOAUTH_NOHR,
                &fragment_values,
            ),
        )
        .await
        .expect("fragment plan");
        assert!(fragment.get("rows").is_none());
        let scope = planned(&state, &scope_body("records", "TRUE"))
            .await
            .expect("source scope plan");
        assert!(scope.get("rows").is_none());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_route_read_failure_fails_closed_without_fallback_rows() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let state = plan_state(RecordingExecutor {
            seen: seen.clone(),
            fail: true,
        });
        let error = planned(
            &state,
            &body(
                RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN,
                &[serde_json::json!("company-1")],
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BENEFITS_PLAN_EXECUTE_UNAVAILABLE");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [RD_EXEC_METRIC_PUBLISHED_PLANS_OPEN]
        );
    }

    #[tokio::test]
    async fn holdings_router_accepts_distinct_targets() {
        let router = benefits_command_http_router_for_holdings(vec![
            (
                holdings_target("acme.example.test", "acme"),
                lazy_pool(),
            ),
            (
                holdings_target("globex.example.test", "globex"),
                lazy_pool(),
            ),
        ]);
        assert!(router.is_ok());
    }
}
