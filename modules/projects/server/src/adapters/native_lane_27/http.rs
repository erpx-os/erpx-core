//! Owner-local axum router for the lane 27 Projects actuals read. It follows
//! the Commerce quality-product target/header isolation contract: one exact
//! registered Holding host + slug, one Company identity, no caller SQL.

use super::application::{
    ProjectActualsRead, ProjectPlanExecuteRequest, read_cost_allocations, read_handoff_project,
    read_handoff_work, read_handoffs, read_visible_project_purchased,
    read_visible_projects_purchased, read_work_logs,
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

enum PlanResult {
    Rows(serde_json::Value),
    Affected(serde_json::Value),
}

async fn plan_execute_branch(
    reader: &Arc<dyn ProjectActualsRead>,
    kind: &str,
    values: &[serde_json::Value],
    branch: PlanBranch,
    sql: &str,
) -> Result<Option<PlanResult>, BusinessError> {
    if branch == PlanBranch::Fragment {
        return Ok(None);
    }
    let executed = reader
        .plan_execute(&ProjectPlanExecuteRequest {
            kind,
            values,
            guard: branch == PlanBranch::Guard,
            write: branch == PlanBranch::Write,
        })
        .await?;
    let table_lock = branch == PlanBranch::Lock
        && sql
            .trim_start()
            .get(..4)
            .is_some_and(|head| head.eq_ignore_ascii_case("lock"));
    if branch == PlanBranch::Write || table_lock {
        let affected = executed
            .get("affected")
            .filter(|value| value.as_u64().is_some_and(|count| count <= i64::MAX as u64))
            .cloned();
        return match affected {
            Some(affected) => Ok(Some(PlanResult::Affected(affected))),
            None => Err(crate::adapters::project_plan_execute::unavailable()),
        };
    }
    let valid = executed.as_array().is_some_and(|items| {
        items.len() <= crate::adapters::project_plan_execute::MAX_ROWS
            && items.iter().all(serde_json::Value::is_object)
    });
    if !valid {
        return Err(crate::adapters::project_plan_execute::unavailable());
    }
    Ok(Some(PlanResult::Rows(executed)))
}

fn with_result(
    mut data: serde_json::Value,
    result: Option<PlanResult>,
) -> serde_json::Value {
    if let Some(result) = result {
        if let serde_json::Value::Object(object) = &mut data {
            match result {
                PlanResult::Rows(rows) => {
                    object.insert("rows".to_owned(), rows);
                }
                PlanResult::Affected(affected) => {
                    object.insert("affected".to_owned(), affected);
                }
            }
        }
    }
    data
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
        let reader = target_reader(&state, &request, &slug)?;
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
            let result =
                plan_execute_branch(&reader, kind, &values, PlanBranch::Read, &planned.sql)
                    .await?;
            return Ok(with_result(
                serde_json::json!({
                    "statements": [{ "sql": planned.sql, "values": planned.values }]
                }),
                result,
            ));
        }
        let (branch, sql, bind_count) = plan_branch(kind).ok_or_else(invalid)?;
        if values.len() != bind_count {
            return Err(invalid());
        }
        let result = plan_execute_branch(&reader, kind, &values, branch, sql).await?;
        Ok(with_result(
            serde_json::json!({
                "statements": [{ "sql": sql, "values": values }]
            }),
            result,
        ))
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
            "UPDATE staff_projects SET version=version+1,updated_at=? WHERE id=? AND version=?"
        );
        assert_eq!(binds, 3);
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

    struct PlanProbe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        rows: Option<serde_json::Value>,
        deny: bool,
        affected_rows: Option<serde_json::Value>,
    }

    impl ProjectActualsRead for PlanProbe {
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
        fn plan_execute<'a>(
            &'a self,
            request: &'a ProjectPlanExecuteRequest,
        ) -> ActualsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.kind,
                    request.guard,
                    request.write,
                    serde_json::to_string(request.values).unwrap()
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                if request.write
                    || request.kind == "projects_lock_project_members_share"
                {
                    if let Some(affected) = &self.affected_rows {
                        return Ok(affected.clone());
                    }
                    return Ok(serde_json::json!({"affected": 1}));
                }
                if request.guard {
                    return Ok(serde_json::json!([{"allowed": true}]));
                }
                Ok(self.rows.clone().unwrap_or(serde_json::Value::Null))
            })
        }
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
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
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

    fn make_probe(
        rows: Option<serde_json::Value>,
        deny: bool,
    ) -> (Arc<dyn ProjectActualsRead>, Arc<std::sync::Mutex<Vec<String>>>) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let probe: Arc<dyn ProjectActualsRead> = Arc::new(PlanProbe {
            seen: seen.clone(),
            rows,
            deny,
            affected_rows: None,
        });
        (probe, seen)
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let rows = serde_json::json!([{"id": "task-1", "company_id": "company-1"}]);
        let (probe, seen) = make_probe(Some(rows.clone()), false);
        let state = plan_state(probe);
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-1"]}"#;
        let (status, payload) = planned_with(state, "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], rows);
        assert!(
            payload["data"]["statements"][0]["sql"]
                .as_str()
                .unwrap()
                .starts_with("SELECT ")
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["task-1", "company-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [r#"projects_rd_task_alert_image:false:false:["task-1","company-1"]"#]
        );
    }

    #[tokio::test]
    async fn executed_read_carries_unicode_values_verbatim() {
        let (probe, seen) = make_probe(Some(serde_json::json!([])), false);
        let state = plan_state(probe);
        let body = serde_json::json!({
            "kind": "projects_rd_task_alert_image",
            "values": ["\u{0e01}task-\u{1f600}", "company-1"]
        })
        .to_string();
        let (status, payload) = planned_with(state, "acme", post_plan("acme.jesadakorn.com", &body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], serde_json::json!([]));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!(
                "projects_rd_task_alert_image:false:false:{}",
                serde_json::json!(["\u{0e01}task-\u{1f600}", "company-1"])
            )]
        );
    }

    #[tokio::test]
    async fn guards_locks_and_writes_execute_with_full_payload() {
        let (probe, seen) = make_probe(Some(serde_json::json!([{"id": "x"}])), false);
        let state = plan_state(probe);
        let guard_body =
            r#"{"kind":"projects_guard_attachment_project_version","values":["project-1","company-1",3]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.jesadakorn.com", guard_body),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], serde_json::json!([{"allowed": true}]));
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["project-1", "company-1", 3])
        );
        let lock_body =
            r#"{"kind":"projects_lock_project_share","values":["project-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.jesadakorn.com", lock_body),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], serde_json::json!([{"id": "x"}]));
        assert!(
            payload["data"]["statements"][0]["sql"]
                .as_str()
                .unwrap()
                .ends_with("FOR SHARE")
        );
        let table_lock_body =
            r#"{"kind":"projects_lock_project_members_share","values":[]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.jesadakorn.com", table_lock_body),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["affected"], serde_json::json!(1));
        assert!(payload["data"].get("rows").is_none());
        let write_body = serde_json::json!({
            "kind": "projects_write_attachment_version_step",
            "values": ["\u{0e01}now-\u{1f600}", "project-1", 1]
        })
        .to_string();
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", &write_body))
                .await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["affected"], serde_json::json!(1));
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "UPDATE staff_projects SET version=version+1,updated_at=? WHERE id=? AND version=?"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            vec![
                r#"projects_guard_attachment_project_version:true:false:["project-1","company-1",3]"#.to_owned(),
                r#"projects_lock_project_share:false:false:["project-1","company-1"]"#.to_owned(),
                r#"projects_lock_project_members_share:false:false:[]"#.to_owned(),
                format!(
                    "projects_write_attachment_version_step:false:true:{}",
                    serde_json::json!(["\u{0e01}now-\u{1f600}", "project-1", 1])
                ),
            ]
        );
    }

    #[tokio::test]
    async fn fragments_stay_planned_without_execution() {
        let (probe, seen) = make_probe(Some(serde_json::json!([{"id": "x"}])), false);
        let state = plan_state(probe);
        for body in [
            r#"{"kind":"projects_rd_fragment_task_owner_ht","values":[]}"#,
            r#"{"kind":"projects_rd_fragment_handover_p","values":[]}"#,
            r#"{"kind":"projects_rd_fragment_audience_tail","values":[]}"#,
            r#"{"kind":"projects_rd_fragment_task_purchase_head","values":[]}"#,
        ] {
            let (status, payload) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
            assert_eq!(status, 200, "{body}");
            assert!(payload["data"]["statements"][0]["sql"].is_string(), "{body}");
            assert!(payload["data"].get("rows").is_none(), "{body}");
            assert!(payload["data"].get("affected").is_none(), "{body}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (probe, seen) = make_probe(Some(serde_json::json!([{"id": "x"}])), false);
        let state = plan_state(probe);
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-1"]}"#;
        let (status, _) =
            planned_with(state.clone(), "acme", post_plan("other.jesadakorn.com", body)).await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(
            state.clone(),
            "northstar",
            post_plan("acme.jesadakorn.com", body),
        )
        .await;
        assert_eq!(status, 404);
        let write_body =
            r#"{"kind":"projects_write_attachment_version_step","values":["now","project-1",1]}"#;
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post_plan("other.jesadakorn.com", write_body),
        )
        .await;
        assert_eq!(status, 404);
        let guard_body =
            r#"{"kind":"projects_guard_attachment_project_version","values":["project-1","company-1",3]}"#;
        let (status, _) = planned_with(
            state.clone(),
            "northstar",
            post_plan("acme.jesadakorn.com", guard_body),
        )
        .await;
        assert_eq!(status, 404);
        for bad in [
            r#"{"kind":"projects_rd_unknown","values":[]}"#,
            r#"{"kind":"projects_rd_task_alert_image","values":["task-1"]}"#,
            r#"{"kind":"projects_write_attachment_version_step","values":["now","project-1"]}"#,
            r#"{"kind":"projects_guard_attachment_project_version","values":["project-1","company-1"]}"#,
            r#"{"kind":"projects_lock_project_share","values":["project-1"]}"#,
            r#"{"kind":"SELECT * FROM staff_projects","values":[]}"#,
        ] {
            let (status, _) =
                planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", bad)).await;
            assert_eq!(status, 422, "{bad}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-1"]}"#;
        let (probe, _) = make_probe(None, true);
        let (status, payload) =
            planned_with(plan_state(probe), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("rows").is_none());
        let (probe, _) = make_probe(Some(serde_json::json!([1, 2])), false);
        let (status, payload) =
            planned_with(plan_state(probe), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "PROJECTS_PLAN_EXECUTE_UNAVAILABLE");
        let oversized = serde_json::Value::Array(
            vec![
                serde_json::json!({"id": 1});
                crate::adapters::project_plan_execute::MAX_ROWS + 1
            ],
        );
        let (probe, _) = make_probe(Some(oversized), false);
        let (status, _) =
            planned_with(plan_state(probe), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 503);
        let write_body =
            r#"{"kind":"projects_write_attachment_version_step","values":["now","project-1",1]}"#;
        let (probe, _) = make_probe(None, true);
        let (status, payload) =
            planned_with(plan_state(probe), "acme", post_plan("acme.jesadakorn.com", write_body))
                .await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("affected").is_none());
        for affected_rows in [
            serde_json::json!({"affected": "1"}),
            serde_json::json!({"affected": -1}),
            serde_json::json!([{"id": "x"}]),
        ] {
            let probe: Arc<dyn ProjectActualsRead> = Arc::new(PlanProbe {
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
                rows: None,
                deny: false,
                affected_rows: Some(affected_rows),
            });
            let (status, payload) = planned_with(
                plan_state(probe),
                "acme",
                post_plan("acme.jesadakorn.com", write_body),
            )
            .await;
            assert_eq!(status, 503);
            assert_eq!(payload["error"]["code"], "PROJECTS_PLAN_EXECUTE_UNAVAILABLE");
        }
    }

    #[tokio::test]
    async fn reader_without_executor_fails_closed_and_preserves_not_found() {
        let state = plan_state(Arc::new(Empty));
        let body = r#"{"kind":"projects_rd_task_alert_image","values":["task-1","company-1"]}"#;
        let (status, payload) =
            planned_with(state.clone(), "acme", post_plan("acme.jesadakorn.com", body)).await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "PROJECTS_PLAN_EXECUTE_UNAVAILABLE");
        for write_body in [
            r#"{"kind":"projects_write_attachment_version_step","values":["now","project-1",1]}"#,
            r#"{"kind":"projects_guard_attachment_project_version","values":["project-1","company-1",3]}"#,
            r#"{"kind":"projects_lock_project_share","values":["project-1","company-1"]}"#,
            r#"{"kind":"projects_lock_project_members_share","values":[]}"#,
        ] {
            let (status, _) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.jesadakorn.com", write_body),
            )
            .await;
            assert_eq!(status, 503, "{write_body}");
        }
        let fragment_body = r#"{"kind":"projects_rd_fragment_task_owner_ht","values":[]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.jesadakorn.com", fragment_body),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["statements"][0]["sql"].is_string());
        assert!(payload["data"].get("rows").is_none());
        let (missing_status, _) =
            planned_with(state, "acme", post_plan("other.jesadakorn.com", body)).await;
        assert_eq!(missing_status, 404);
    }
}
