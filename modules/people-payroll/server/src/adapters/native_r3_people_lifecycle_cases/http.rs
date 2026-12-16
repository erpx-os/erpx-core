//! Owner-local axum ingress for the lifecycle case family
//! `POST .../people/lifecycle/{placements,cases}/{preview,draft,submit}`,
//! `POST .../people/lifecycle/placements/batch/{preview,submit}`
//! and `POST .../people/lifecycle/tasks/{id}/complete` (retained
//! status 200, `{data}` envelope; placements branches carry
//! `Cache-Control: private, no-store` as retained). Origin fence,
//! `Idempotency-Key` presence gate (`IDEMPOTENCY_KEY_REQUIRED`)
//! and strict body schemas mirror the retained catch-all POST
//! preamble, including the placements-submit supersede fence.
//! No TypeScript fallback; the slice fails closed at
//! configuration time without its composition ports.

use super::application::{
    CalendarTaskPort, CasePorts, CaseReads, CaseUnit, NotificationPort, OrgGraphGuardPort,
    StaffOrganizationPort, complete_task, preview_batch, preview_case, save_case, submit_batch,
};
use super::domain::{
    MAX_BODY, TaskResult, parse_batch_input, parse_lifecycle_input, parse_supersede,
    parse_task_body,
};
use super::postgres::PgCaseWrites;
use crate::adapters::native_r3_people_lifecycle_writes::{
    LifecycleActor, configuration_invalid, invalid, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct CaseState {
    targets: BTreeMap<(String, String), (CaseTarget, Arc<CasePorts>)>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

fn request_invalid() -> BusinessError {
    invalid(
        "PEOPLE_PAYROLL_LIFECYCLE_CASES_REQUEST_INVALID",
        "Use one bounded context header value.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(request_invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(ToOwned::to_owned)
        .ok_or_else(request_invalid)
}

fn actor(headers: &HeaderMap) -> Result<LifecycleActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(LifecycleActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (CaseTarget, Arc<CasePorts>)>,
) -> Result<BTreeMap<(String, String), (CaseTarget, Arc<CasePorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || target.origin.is_empty()
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(configured: BTreeMap<(String, String), (CaseTarget, Arc<CasePorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/placements/preview",
            post(placement_preview_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/placements/draft",
            post(placement_draft_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/placements/submit",
            post(placement_submit_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/cases/preview",
            post(case_preview_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/cases/draft",
            post(case_draft_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/cases/submit",
            post(case_submit_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/placements/batch/preview",
            post(batch_preview_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/placements/batch/submit",
            post(batch_submit_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/tasks/{id}/complete",
            post(task_complete_h),
        )
        .with_state(Arc::new(CaseState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool plus the composition ports (Organization graph snapshot
/// and staffing validation, Collaboration notification planner,
/// Calendar task command). There is no pool-only constructor —
/// without the ports the slice fails closed at configuration
/// time rather than falling back.
#[allow(clippy::too_many_arguments)]
pub fn router_with_case_ports(
    targets: Vec<(CaseTarget, DatabasePool)>,
    org: Arc<dyn OrgGraphGuardPort>,
    staff: Arc<dyn StaffOrganizationPort>,
    notify: Arc<dyn NotificationPort>,
    calendar: Arc<dyn CalendarTaskPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgCaseWrites::new(pool));
                (
                    target,
                    Arc::new(CasePorts {
                        reads: store.clone() as Arc<dyn CaseReads>,
                        org: org.clone(),
                        staff: staff.clone(),
                        notify: notify.clone(),
                        calendar: calendar.clone(),
                        unit: store as Arc<dyn CaseUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(CaseTarget, Arc<CasePorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

struct Gate {
    ports: Arc<CasePorts>,
    actor: LifecycleActor,
    key: String,
}

async fn gate(
    state: &Arc<CaseState>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Gate, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    let (target, ports) = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)?;
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin for this action.",
        ));
    }
    let key = unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
        .to_owned();
    let actor = actor(headers)?;
    Ok(Gate { ports, actor, key })
}

async fn body_of(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a bounded JSON body."))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a JSON object body."))
}

fn respond<T: serde::Serialize>(result: Result<T, BusinessError>, cache: bool) -> Response {
    match result {
        Ok(data) => {
            let mut response = Json(serde_json::json!({"data": data})).into_response();
            if cache {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("private, no-store"),
                );
            }
            response
        }
        Err(error) => error_response(error),
    }
}

async fn preview_inner(
    state: Arc<CaseState>,
    slug: String,
    request: Request,
    placement_only: bool,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        // Retained route fence runs before the input parse here too.
        let _ = parse_supersede(&body, false)?;
        let input = parse_lifecycle_input(&body)?;
        preview_case(&gate.ports, &gate.actor, &input, placement_only, now_ms()).await
    }
    .await;
    respond(result, placement_only)
}

async fn save_inner(
    state: Arc<CaseState>,
    slug: String,
    request: Request,
    placement_only: bool,
    submit: bool,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let supersede = parse_supersede(&body, placement_only && submit)?;
        let input = parse_lifecycle_input(&body)?;
        let token = body
            .as_object()
            .and_then(|o| o.get("previewToken"))
            .cloned();
        save_case(
            &gate.ports,
            &gate.actor,
            &input,
            &gate.key,
            submit,
            token.as_ref(),
            placement_only,
            supersede.as_ref(),
            now_ms(),
        )
        .await
    }
    .await;
    respond(result, placement_only)
}

async fn placement_preview_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    preview_inner(state, slug, request, true).await
}

async fn placement_draft_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    save_inner(state, slug, request, true, false).await
}

async fn placement_submit_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    save_inner(state, slug, request, true, true).await
}

async fn case_preview_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    preview_inner(state, slug, request, false).await
}

async fn case_draft_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    save_inner(state, slug, request, false, false).await
}

async fn case_submit_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    save_inner(state, slug, request, false, true).await
}

async fn batch_preview_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_batch_input(&body)?;
        preview_batch(&gate.ports, &gate.actor, &input, now_ms()).await
    }
    .await;
    respond(result, true)
}

async fn batch_submit_h(
    State(state): State<Arc<CaseState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let batch_value = {
            let object = body
                .as_object()
                .ok_or_else(|| invalid("VALIDATION_FAILED", "Use a JSON object body."))?;
            let mut stripped = object.clone();
            stripped.remove("previewToken");
            serde_json::Value::Object(stripped)
        };
        let input = parse_batch_input(&batch_value)?;
        let token = body
            .as_object()
            .and_then(|o| o.get("previewToken"))
            .and_then(serde_json::Value::as_str)
            .filter(|t| t.chars().count() == 64)
            .ok_or_else(|| {
                invalid(
                    "VALIDATION_FAILED",
                    "Use the exact placement batch fields with valid values.",
                )
            })?
            .to_owned();
        submit_batch(
            &gate.ports,
            &gate.actor,
            &input,
            &token,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result, true)
}

async fn task_complete_h(
    State(state): State<Arc<CaseState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_task_body(&body)?;
        let task_id = id;
        complete_task(
            &gate.ports,
            &gate.actor,
            &task_id,
            expected_version,
            &gate.key,
        )
        .await
    }
    .await;
    let typed: Result<TaskResult, BusinessError> = result;
    respond(typed, false)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        BatchChildPlan, CaseFuture, CasePorts, CaseReads, CaseUnit, NotificationPort,
        OrgGraphGuardPort, StaffOrgError, StaffOrgFacts, StaffOrganizationPort,
    };
    use super::super::domain::{
        BatchResult, Binding, CurrentCase, CurrentEmployee, EngagementRow, LegacyCaseRow, OldGrant,
        PlannedStatement, PreviewPositionRow, RecommendedLeave, RecommendedPay, SavePlan,
        SavePosition, SaveResult, SettingsDef, TaskResult,
    };
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    struct ProbeReads;

    fn engagement() -> EngagementRow {
        EngagementRow {
            id: "e-1".into(),
            person_id: "p-1".into(),
            company_id: "acme-co".into(),
            branch_id: Some("br-1".into()),
            department_id: None,
            worker_type: "employee".into(),
            employment_type: "salaried".into(),
            status: "onboarding".into(),
            start_date: "2026-01-01".into(),
            end_date: None,
            manager_person_id: None,
            job_title: "Engineer".into(),
            currency: "THB".into(),
            version: 2,
            created_by: "user-9".into(),
            created_at: 100,
            updated_at: 200,
            pay_group_id: None,
            level_id: Some("lv-1".into()),
            position_id: Some("pos-1".into()),
            legal_name: "Person One".into(),
            user_id: Some("user-2".into()),
            person_status: "active".into(),
        }
    }

    const DEF: &str = r#"{"account":"local","connectionId":null,"grants":[],"groupIds":[],"tasks":[],"windowsPolicies":[],"directoryGroupIds":[]}"#;

    impl CaseReads for ProbeReads {
        fn engagement_row<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
            _e: &'a str,
        ) -> CaseFuture<'a, Option<EngagementRow>> {
            Box::pin(async move { Ok(Some(engagement())) })
        }
        fn preview_position<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> CaseFuture<'a, Option<PreviewPositionRow>> {
            Box::pin(async move {
                Ok(Some(PreviewPositionRow {
                    id: "pos-1".into(),
                    branch_id: Some("br-1".into()),
                    department_id: None,
                    level_id: "lv-1".into(),
                    package_id: Some("pkg-1".into()),
                    revision: Some(1),
                }))
            })
        }
        fn recommended_pay<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
            _b: Option<&'a str>,
            _d: Option<&'a str>,
        ) -> CaseFuture<'a, Option<RecommendedPay>> {
            Box::pin(async move {
                Ok(Some(RecommendedPay {
                    currency: "THB".into(),
                    monthly_amount_minor: 100,
                }))
            })
        }
        fn recommended_leave<'a>(
            &'a self,
            _c: &'a str,
            _l: &'a str,
        ) -> CaseFuture<'a, Option<RecommendedLeave>> {
            Box::pin(async move {
                Ok(Some(RecommendedLeave {
                    level_name: "Staff".into(),
                    annual_days: Some("10.00".into()),
                    sick_days: None,
                }))
            })
        }
        fn revision_definition<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
            _r: Option<i64>,
        ) -> CaseFuture<'a, Option<String>> {
            Box::pin(async move { Ok(Some(DEF.to_owned())) })
        }
        fn position_task_done<'a>(&'a self, _c: &'a str, _p: &'a str) -> CaseFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn linked_accounts<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
            _a: bool,
            _acc: Option<&'a str>,
            _conn: Option<&'a str>,
        ) -> CaseFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(vec!["user-2".into()]) })
        }
        fn old_assignments<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> CaseFuture<'a, Vec<OldGrant>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn legacy_case<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> CaseFuture<'a, Option<LegacyCaseRow>> {
            Box::pin(async move { Ok(None) })
        }
        fn current_case<'a>(
            &'a self,
            _c: &'a str,
            _id: &'a str,
        ) -> CaseFuture<'a, Option<CurrentCase>> {
            Box::pin(async move { Ok(None) })
        }
        fn active_case<'a>(
            &'a self,
            _c: &'a str,
            _e: &'a str,
            _x: &'a str,
        ) -> CaseFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn protected_owner<'a>(&'a self, _c: &'a str, _p: &'a str) -> CaseFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn binding<'a>(&'a self, _c: &'a str, _p: &'a str) -> CaseFuture<'a, Option<Binding>> {
            Box::pin(async move {
                Ok(Some(Binding {
                    package_id: "pkg-1".into(),
                    revision: 1,
                }))
            })
        }
        fn save_position<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> CaseFuture<'a, Option<SavePosition>> {
            Box::pin(async move {
                Ok(Some(SavePosition {
                    level_id: "lv-1".into(),
                    branch_id: Some("br-1".into()),
                    department_id: None,
                }))
            })
        }
        fn settings_def<'a>(&'a self, _c: &'a str) -> CaseFuture<'a, Option<SettingsDef>> {
            Box::pin(async move { Ok(None) })
        }
        fn manager_user<'a>(&'a self, _e: &'a str, _c: &'a str) -> CaseFuture<'a, Option<String>> {
            Box::pin(async move { Ok(Some("user-3".into())) })
        }
        fn clearance_eligible<'a>(
            &'a self,
            _c: &'a str,
            _u: &'a str,
            _k: &'a str,
            _p: Option<&'a str>,
            _n: i64,
        ) -> CaseFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn batch_people<'a>(&'a self, _c: &'a str) -> CaseFuture<'a, Vec<CurrentEmployee>> {
            Box::pin(async move {
                Ok(vec![CurrentEmployee {
                    engagement_id: "e-1".into(),
                    person_id: "p-1".into(),
                    status: "onboarding".into(),
                    position_id: Some("pos-0".into()),
                }])
            })
        }
        fn batch_positions<'a>(&'a self, _c: &'a str) -> CaseFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(vec!["pos-1".into()]) })
        }
    }

    struct ProbeOrg;
    impl OrgGraphGuardPort for ProbeOrg {
        fn snapshot<'a>(&'a self, _c: &'a str) -> CaseFuture<'a, String> {
            Box::pin(async move { Ok("{}".to_owned()) })
        }
    }

    struct ProbeStaff;
    impl StaffOrganizationPort for ProbeStaff {
        fn validate<'a>(
            &'a self,
            _c: &'a str,
            _f: &'a StaffOrgFacts,
        ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), StaffOrgError>> + Send + 'a>>
        {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ProbeNotify;
    impl NotificationPort for ProbeNotify {
        fn plan_retirement<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            _k: &'a str,
            _c: &'a str,
            _o: &'a str,
            _t: &'a str,
            _m: &'a str,
            _n: i64,
        ) -> CaseFuture<'a, PlannedStatement> {
            Box::pin(async move {
                Ok(PlannedStatement {
                    sql: "INSERT INTO t VALUES($1)".into(),
                    values: vec![json!("x")],
                })
            })
        }
    }

    struct ProbeCalendar;
    impl CalendarTaskPort for ProbeCalendar {
        fn complete<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            id: &'a str,
            _v: i64,
            _k: &'a str,
        ) -> CaseFuture<'a, TaskResult> {
            let id = id.to_owned();
            Box::pin(async move {
                Ok(TaskResult {
                    id,
                    version: 3,
                    status: "completed".into(),
                    warnings: vec![],
                })
            })
        }
    }

    struct ProbeUnit;
    impl CaseUnit for ProbeUnit {
        fn replay_case<'a>(&'a self, _k: &'a str, _h: &str) -> CaseFuture<'a, Option<SaveResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_case<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            plan: &'a SavePlan,
            _s: &'a str,
            _k: &'a str,
            _h: &str,
            _n: i64,
        ) -> CaseFuture<'a, SaveResult> {
            let result = plan.result.clone();
            Box::pin(async move { Ok(result) })
        }
        fn replay_batch<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> CaseFuture<'a, Option<BatchResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_batch<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            children: Vec<BatchChildPlan>,
            _k: &'a str,
            _r: &'a str,
            _h: &str,
            _n: i64,
        ) -> CaseFuture<'a, BatchResult> {
            Box::pin(async move {
                let ids: Vec<String> = children.iter().map(|c| c.plan.record_id.clone()).collect();
                Ok(BatchResult {
                    count: ids.len() as i64,
                    ids,
                })
            })
        }
    }

    fn target() -> CaseTarget {
        CaseTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    fn ports() -> Arc<CasePorts> {
        Arc::new(CasePorts {
            reads: Arc::new(ProbeReads),
            org: Arc::new(ProbeOrg),
            staff: Arc::new(ProbeStaff),
            notify: Arc::new(ProbeNotify),
            calendar: Arc::new(ProbeCalendar),
            unit: Arc::new(ProbeUnit),
        })
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
        assert!(router_with_ports(vec![]).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn post(
        path: &str,
        body: &str,
        key: Option<&str>,
        origin: Option<&str>,
        perms: &str,
    ) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/people/{path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-permissions: {perms}\r\n",
            body.len()
        );
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str(&format!("\r\n{body}"));
        raw
    }

    const CASE_BODY: &str = r#"{"expectedVersion":0,"kind":"onboarding","personId":"p-1","engagementId":"e-1","positionId":"pos-1","effectiveAt":9999999999999,"reason":"Joining the team"}"#;
    const BATCH_BODY: &str = r#"{"effectiveAt":9999999999999,"timezone":"Asia/Bangkok","reason":"Rotate placements","items":[{"engagementId":"e-1","positionId":"pos-1","managerPersonId":null,"acceptRecommendedLeave":false}]}"#;

    #[tokio::test]
    async fn router_serves_case_family_and_gates_like_retained_routes() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        let preview = http(
            addr,
            post(
                "lifecycle/placements/preview",
                CASE_BODY,
                Some("key-0001"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(preview.0, 200);
        assert_eq!(preview.1["data"]["ready"], json!(true));
        assert_eq!(preview.1["data"]["affectedPeople"], json!(["Person One"]));
        let token = preview.1["data"]["token"].as_str().unwrap().to_owned();

        let denied = http(
            addr,
            post(
                "lifecycle/placements/preview",
                CASE_BODY,
                Some("key-0001"),
                None,
                "finance.read",
            ),
        )
        .await;
        assert_eq!(denied.0, 403);
        assert_eq!(denied.1["error"]["code"], json!("PERMISSION_REQUIRED"));

        let submit_body = format!(
            r#"{{"expectedVersion":0,"kind":"onboarding","personId":"p-1","engagementId":"e-1","positionId":"pos-1","effectiveAt":9999999999999,"reason":"Joining the team","previewToken":"{token}"}}"#
        );
        let submitted = http(
            addr,
            post(
                "lifecycle/placements/submit",
                &submit_body,
                Some("key-0002"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(submitted.0, 200, "{submitted:?}");
        assert_eq!(submitted.1["data"]["status"], json!("scheduled"));
        assert_eq!(submitted.1["data"]["id"], json!("lifecycle-key-0002"));

        let bad_token = http(
            addr,
            post(
                "lifecycle/cases/submit",
                CASE_BODY,
                Some("key-0003"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(bad_token.0, 409);
        assert_eq!(bad_token.1["error"]["code"], json!("PREVIEW_CHANGED"));

        let fence = http(
            addr,
            post("lifecycle/cases/submit", r#"{"expectedVersion":0,"kind":"onboarding","personId":"p-1","engagementId":"e-1","positionId":"pos-1","effectiveAt":9999999999999,"reason":"Joining the team","supersedeLegacyCase":{"id":"c-1","expectedVersion":1}}"#, Some("key-0004"), None, "people.manage"),
        )
        .await;
        assert_eq!(fence.0, 422);
        assert_eq!(fence.1["error"]["code"], json!("LEGACY_SUPERSEDE_INVALID"));

        let batch = http(
            addr,
            post(
                "lifecycle/placements/batch/preview",
                BATCH_BODY,
                Some("key-0005"),
                None,
                "people.manage,organization.manage",
            ),
        )
        .await;
        assert_eq!(batch.0, 200, "{batch:?}");
        assert_eq!(batch.1["data"]["ready"], json!(true));

        let task = http(
            addr,
            post(
                "lifecycle/tasks/task-1/complete",
                r#"{"expectedVersion":2}"#,
                Some("key-0006"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(task.0, 200);
        assert_eq!(task.1["data"]["status"], json!("completed"));

        let no_key = http(
            addr,
            post(
                "lifecycle/cases/preview",
                CASE_BODY,
                None,
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(no_key.0, 422);
        assert_eq!(no_key.1["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let bad_origin = http(
            addr,
            post(
                "lifecycle/cases/preview",
                CASE_BODY,
                Some("key-0007"),
                Some("https://evil.test"),
                "people.manage",
            ),
        )
        .await;
        assert_eq!(bad_origin.0, 403);
        assert_eq!(bad_origin.1["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        server.abort();
    }
}
