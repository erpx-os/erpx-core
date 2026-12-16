//! Owner-local axum ingress for the lifecycle extras family:
//! `POST .../people/templates/{publish,preview,adopt}`,
//! `POST .../people/lifecycle/packages/{preview,draft,publish}`,
//! `POST .../people/lifecycle/position/{preview,bind}`,
//! `POST .../people/lifecycle/cases/{id}/request-access` and
//! `POST .../people/lifecycle/tasks/{id}/final-pay` (retained
//! status 200, `{data}` envelope, no cache header on these
//! branches). Origin fence, `Idempotency-Key` presence gate
//! (`IDEMPOTENCY_KEY_REQUIRED`) and strict body schemas mirror the
//! retained catch-all POST preamble; handler-side zod parses run
//! before the delegate gates exactly as retained (publish parses
//! after its scope gate, inside the delegate). No TypeScript
//! fallback; the slice fails closed at configuration time without
//! its composition ports.

use super::application::{
    BindOutcome, ExtrasPorts, ExtrasReads, ExtrasUnit, FreshMfaPort, IamReviewPort,
    LifecycleReadinessPort, TemplateAttributesPort, ThaiPackPort, adopt_template,
    bind_position_package, prepare_final_pay, preview_package, preview_template, publish_template,
    request_access, save_package,
};
use super::domain::{
    MAX_BODY, configuration_invalid, invalid, parse_adopt, parse_bind, parse_expected_version,
    parse_final_pay, parse_package_input, parse_publish, require_holding,
};
use super::postgres::PgLifecycleExtras;
use crate::adapters::native_r3_people_lifecycle_writes::valid_id;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtrasTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct ExtrasState {
    targets: BTreeMap<(String, String), (ExtrasTarget, Arc<ExtrasPorts>)>,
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
        "PEOPLE_PAYROLL_LIFECYCLE_EXTRAS_REQUEST_INVALID",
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

fn actor(headers: &HeaderMap) -> Result<super::domain::ExtrasActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(super::domain::ExtrasActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        holding_id: optional_id(headers, CONTEXT_HOLDING)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (ExtrasTarget, Arc<ExtrasPorts>)>,
) -> Result<BTreeMap<(String, String), (ExtrasTarget, Arc<ExtrasPorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !super::domain::valid_slug(&target.holding_slug)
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

fn finish(configured: BTreeMap<(String, String), (ExtrasTarget, Arc<ExtrasPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates/publish",
            post(publish_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates/preview",
            post(template_preview_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates/adopt",
            post(template_adopt_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/packages/preview",
            post(package_preview_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/packages/draft",
            post(package_draft_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/packages/publish",
            post(package_publish_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/position/preview",
            post(position_preview_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/position/bind",
            post(position_bind_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/cases/{id}/request-access",
            post(request_access_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/tasks/{id}/final-pay",
            post(final_pay_h),
        )
        .with_state(Arc::new(ExtrasState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool plus the composition ports (identity template attributes,
/// IAM grant/review, fresh MFA, lifecycle readiness, Thai pack).
/// There is no pool-only constructor — without the ports the slice
/// fails closed at configuration time rather than falling back.
#[allow(clippy::too_many_arguments)]
pub fn router_with_extras_ports(
    targets: Vec<(ExtrasTarget, DatabasePool)>,
    attrs: Arc<dyn TemplateAttributesPort>,
    iam: Arc<dyn IamReviewPort>,
    mfa: Arc<dyn FreshMfaPort>,
    readiness: Arc<dyn LifecycleReadinessPort>,
    thai: Arc<dyn ThaiPackPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgLifecycleExtras::new(pool));
                (
                    target,
                    Arc::new(ExtrasPorts {
                        reads: store.clone() as Arc<dyn ExtrasReads>,
                        unit: store as Arc<dyn ExtrasUnit>,
                        attrs: attrs.clone(),
                        iam: iam.clone(),
                        mfa: mfa.clone(),
                        readiness: readiness.clone(),
                        thai: thai.clone(),
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(ExtrasTarget, Arc<ExtrasPorts>)>,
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
    ports: Arc<ExtrasPorts>,
    actor: super::domain::ExtrasActor,
    key: String,
}

async fn gate(
    state: &Arc<ExtrasState>,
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

fn respond<T: serde::Serialize>(result: Result<T, BusinessError>) -> Response {
    match result {
        Ok(data) => Json(serde_json::json!({"data": data})).into_response(),
        Err(error) => error_response(error),
    }
}

async fn publish_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        // Retained delegate runs its scope gate before parsing.
        require_holding(&gate.actor)?;
        let body = body_of(request).await?;
        let input = parse_publish(&body)?;
        publish_template(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn template_preview_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_adopt(&body)?;
        preview_template(&gate.ports, &gate.actor, &input).await
    }
    .await;
    respond(result)
}

async fn template_adopt_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_adopt(&body)?;
        adopt_template(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn package_preview_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_package_input(&body)?;
        preview_package(&gate.ports, &gate.actor, &input).await
    }
    .await;
    respond(result)
}

async fn package_save_inner(
    state: Arc<ExtrasState>,
    slug: String,
    request: Request,
    publish: bool,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let token = body
            .as_object()
            .and_then(|object| object.get("previewToken"))
            .cloned();
        let input = parse_package_input(&body)?;
        save_package(
            &gate.ports,
            &gate.actor,
            &input,
            &gate.key,
            publish,
            token.as_ref(),
            now_ms(),
        )
        .await
    }
    .await;
    respond(result)
}

async fn package_draft_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    package_save_inner(state, slug, request, false).await
}

async fn package_publish_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    package_save_inner(state, slug, request, true).await
}

async fn position_inner(
    state: Arc<ExtrasState>,
    slug: String,
    request: Request,
    preview_only: bool,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_bind(&body)?;
        bind_position_package(
            &gate.ports,
            &gate.actor,
            &input,
            &gate.key,
            preview_only,
            now_ms(),
        )
        .await
    }
    .await;
    match result {
        Ok(BindOutcome::Preview(result)) => respond(Ok(result)),
        Ok(BindOutcome::Bound(result)) => respond(Ok(result)),
        Err(error) => respond::<serde_json::Value>(Err(error)),
    }
}

async fn position_preview_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    position_inner(state, slug, request, true).await
}

async fn position_bind_h(
    State(state): State<Arc<ExtrasState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    position_inner(state, slug, request, false).await
}

async fn request_access_h(
    State(state): State<Arc<ExtrasState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_expected_version(&body)?;
        if !valid_id(&id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "CASE_NOT_FOUND",
                "Lifecycle case not found.",
            ));
        }
        request_access(
            &gate.ports,
            &gate.actor,
            &id,
            expected_version,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result)
}

async fn final_pay_h(
    State(state): State<Arc<ExtrasState>>,
    Path((slug, _id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        // Retained handler ignores the path task id; the body rules.
        let input = parse_final_pay(&body)?;
        prepare_final_pay(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        BindOutcome, ExtrasFuture, ExtrasPorts, ExtrasReads, ExtrasUnit, FreshMfaPort,
        IamReviewPort, LifecycleReadinessPort, Readiness, RequestAccessPlan,
        TemplateAttributesPort, ThaiPackPort,
    };
    use super::super::domain::{
        AdoptResult, AttrRow, BindInput, BindPreviewResult, BindResult, CaseRow, EngagementRow,
        ExtrasActor, FinalPayInput, FinalPayResult, FinalPayTaskRow, ImpactPerson, ImpactPosition,
        PackageCurrent, PackageDefinition, PackageInput, PolicyGrant, PublishInput, PublishResult,
        RequestAccessResult, SavePackageResult, SettingsRow, TemplateRow, ThaiPackRow,
    };
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;
    use std::sync::Mutex;

    const TEMPLATE_DEF: &str = "{\"onboardingTasks\":[\"Welcome aboard\"],\"offboardingTasks\":[\"Hand over\"],\"attributes\":[{\"label\":\"Badge\",\"help\":\"\",\"target\":\"person\",\"type\":\"text\",\"required\":false,\"options\":[],\"archived\":false,\"key\":\"badge_id\"}]}";
    const CASE_DEF: &str =
        "{\"personId\":\"p-1\",\"engagementId\":\"e-1\",\"reason\":\"Start the role\"}";

    struct ProbeReads;

    impl ExtrasReads for ProbeReads {
        fn adoption_template<'a>(
            &'a self,
            _id: &'a str,
            _h: &'a str,
        ) -> ExtrasFuture<'a, Option<TemplateRow>> {
            Box::pin(async move {
                Ok(Some(TemplateRow {
                    id: "tpl-1".into(),
                    holding_id: "hold-1".into(),
                    version: 1,
                    name: "Standard".into(),
                    definition_text: TEMPLATE_DEF.into(),
                    created_by: "user-1".into(),
                    updated_at: 7,
                }))
            })
        }
        fn settings_row<'a>(&'a self, _c: &'a str) -> ExtrasFuture<'a, Option<SettingsRow>> {
            Box::pin(async move {
                Ok(Some(SettingsRow {
                    company_id: "acme-co".into(),
                    version: 3,
                    definition_text: "{\"itAssigneeId\":null}".into(),
                }))
            })
        }
        fn impact_positions<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> ExtrasFuture<'a, Vec<ImpactPosition>> {
            Box::pin(async move {
                Ok(vec![ImpactPosition {
                    id: "pos-1".into(),
                    title: "Engineer".into(),
                    version: 2,
                }])
            })
        }
        fn impact_people<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> ExtrasFuture<'a, Vec<ImpactPerson>> {
            Box::pin(async move {
                Ok(vec![ImpactPerson {
                    id: "e-1".into(),
                    version: 4,
                    legal_name: "Ada Lovelace".into(),
                }])
            })
        }
        fn impact_snapshot_definitions<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> ExtrasFuture<'a, Vec<PackageDefinition>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn preview_package_current<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> ExtrasFuture<'a, Option<PackageCurrent>> {
            Box::pin(async move { Ok(None) })
        }
        fn case_row<'a>(&'a self, _c: &'a str, _id: &'a str) -> ExtrasFuture<'a, Option<CaseRow>> {
            Box::pin(async move {
                Ok(Some(CaseRow {
                    id: "case-1".into(),
                    version: 2,
                    status: "pending_review".into(),
                    person_id: "p-1".into(),
                    engagement_id: "e-1".into(),
                    effective_at: 1000,
                    package_id: Some("pkg-1".into()),
                    package_revision: Some(1),
                    definition_text: CASE_DEF.into(),
                }))
            })
        }
        fn reviews_requested<'a>(&'a self, _c: &'a str, _id: &'a str) -> ExtrasFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn engagement_row<'a>(
            &'a self,
            _e: &'a str,
            _p: &'a str,
            _c: &'a str,
        ) -> ExtrasFuture<'a, Option<EngagementRow>> {
            Box::pin(async move {
                Ok(Some(EngagementRow {
                    id: "e-1".into(),
                    person_id: "p-1".into(),
                    version: 4,
                    branch_id: None,
                    department_id: None,
                    position_id: Some("pos-1".into()),
                    level_id: Some("lv-1".into()),
                    manager_person_id: None,
                    job_title: "Engineer".into(),
                    status: "active".into(),
                    legal_name: "Ada Lovelace".into(),
                    user_id: Some("user-9".into()),
                    person_status: "active".into(),
                    start_date: "2026-01-01".into(),
                    end_date: None,
                }))
            })
        }
        fn revision_definition<'a>(
            &'a self,
            _c: &'a str,
            _p: Option<&'a str>,
            _r: Option<i64>,
        ) -> ExtrasFuture<'a, Option<PackageDefinition>> {
            Box::pin(async move {
                Ok(Some(PackageDefinition {
                    name: "Engineer".into(),
                    account: "local".into(),
                    connection_id: None,
                    grants: vec![PolicyGrant {
                        role_id: "role-1".into(),
                        expected_role_revision: 2,
                        scope_kind: "holding".into(),
                        scope_node_id: None,
                        valid_until: 9_999_999_999_999,
                    }],
                    group_ids: vec![],
                    directory_group_ids: vec![],
                    windows_policies: vec![],
                    tasks: vec![],
                }))
            })
        }
        fn linked_accounts<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
            _d: &'a PackageDefinition,
        ) -> ExtrasFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(vec!["user-9".into()]) })
        }
        fn final_pay_task<'a>(
            &'a self,
            _t: &'a str,
            _c: &'a str,
        ) -> ExtrasFuture<'a, Option<FinalPayTaskRow>> {
            Box::pin(async move {
                Ok(Some(FinalPayTaskRow {
                    id: "task-1".into(),
                    version: 3,
                    status: "pending".into(),
                    assignee_id: Some("user-1".into()),
                    clearance_type: Some("payroll".into()),
                    case_id: "case-1".into(),
                    person_id: "p-1".into(),
                    definition_text: "{\"lastWorkingDate\":\"2026-12-31\"}".into(),
                    engagement_id: "e-1".into(),
                    pay_group_id: Some("pg-1".into()),
                    currency: "THB".into(),
                    end_date: None,
                }))
            })
        }
    }

    struct ProbeAttrs {
        upserts: Arc<Mutex<usize>>,
    }

    impl TemplateAttributesPort for ProbeAttrs {
        fn attributes<'a>(&'a self, _c: &'a str) -> ExtrasFuture<'a, Vec<AttrRow>> {
            Box::pin(async move {
                Ok(vec![AttrRow {
                    id: "template:tpl-1:badge_id".into(),
                    version: 1,
                    definition_text: "{\"type\":\"text\",\"target\":\"person\",\"options\":[]}"
                        .into(),
                }])
            })
        }
        fn active_role<'a>(&'a self, _c: &'a str, _r: &'a str) -> ExtrasFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn group_references<'a>(&'a self, _c: &'a str, _v: &'a str) -> ExtrasFuture<'a, i64> {
            Box::pin(async move { Ok(0) })
        }
        fn upsert_attribute<'a>(
            &'a self,
            _c: &'a str,
            _id: &'a str,
            _v: &'a str,
        ) -> ExtrasFuture<'a, ()> {
            let upserts = self.upserts.clone();
            Box::pin(async move {
                *upserts.lock().unwrap() += 1;
                Ok(())
            })
        }
        fn attribute_history<'a>(
            &'a self,
            _c: &'a str,
            _id: &'a str,
            _v: i64,
            _cfg: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ProbeIam;

    impl IamReviewPort for ProbeIam {
        fn validate_grant<'a>(&'a self, _g: &'a str) -> ExtrasFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn propose_review<'a>(
            &'a self,
            _kind: &'a str,
            _payload: &'a str,
            _title: &'a str,
        ) -> ExtrasFuture<'a, String> {
            Box::pin(async move { Ok("review-1".into()) })
        }
    }

    struct ProbeMfa;

    impl FreshMfaPort for ProbeMfa {
        fn require_fresh<'a>(&'a self, _a: &'a ExtrasActor) -> ExtrasFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ProbeReadiness;

    impl LifecycleReadinessPort for ProbeReadiness {
        fn preview<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            _d: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, Readiness> {
            Box::pin(async move {
                Ok(Readiness {
                    ready: true,
                    blockers: vec![],
                })
            })
        }
    }

    struct ProbeThai;

    impl ThaiPackPort for ProbeThai {
        fn select<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            pack: &'a str,
            _d: &'a str,
            _cur: &'a str,
        ) -> ExtrasFuture<'a, ThaiPackRow> {
            let pack = pack.to_owned();
            Box::pin(async move {
                Ok(ThaiPackRow {
                    id: pack,
                    record_version: 1,
                    source_digest: "digest-1".into(),
                })
            })
        }
    }

    struct ProbeUnit;

    impl ExtrasUnit for ProbeUnit {
        fn replay_publish<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> ExtrasFuture<'a, Option<PublishResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_publish<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            input: &'a PublishInput,
            template_id: &'a str,
            _k: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, PublishResult> {
            let id = template_id.to_owned();
            let version = input.expected_version + 1;
            Box::pin(async move { Ok(PublishResult { id, version }) })
        }
        fn replay_adopt<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> ExtrasFuture<'a, Option<AdoptResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_adopt<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            _c: &'a str,
            _t: &'a TemplateRow,
            _d: &'a str,
            _s: &'a str,
            result: &'a AdoptResult,
            _h: &str,
            _k: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, AdoptResult> {
            let result = result.clone();
            Box::pin(async move { Ok(result) })
        }
        fn replay_package<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> ExtrasFuture<'a, Option<SavePackageResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_package<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            input: &'a PackageInput,
            package_id: &'a str,
            publish: bool,
            _t: Option<&'a str>,
            _h: &str,
            _k: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, SavePackageResult> {
            let id = package_id.to_owned();
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(SavePackageResult {
                    id,
                    version,
                    revision: if publish { 1 } else { 0 },
                })
            })
        }
        fn replay_bind<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
            _p: bool,
        ) -> ExtrasFuture<'a, Option<BindOutcome>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_bind<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            input: &'a BindInput,
            preview_only: bool,
            _k: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, BindOutcome> {
            let position = input.position_id.clone();
            Box::pin(async move {
                if preview_only {
                    Ok(BindOutcome::Preview(BindPreviewResult {
                        token: "tok-1".into(),
                        people: vec!["Ada Lovelace".into()],
                        definition: json!({"name": "Engineer"}),
                    }))
                } else {
                    Ok(BindOutcome::Bound(BindResult {
                        id: position,
                        version: 3,
                    }))
                }
            })
        }
        fn replay_request<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> ExtrasFuture<'a, Option<RequestAccessResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_request<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            plan: &'a RequestAccessPlan,
            _k: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, RequestAccessResult> {
            let result = plan.result.clone();
            Box::pin(async move { Ok(result) })
        }
        fn replay_final_pay<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> ExtrasFuture<'a, Option<FinalPayResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_final_pay<'a>(
            &'a self,
            _a: &'a ExtrasActor,
            input: &'a FinalPayInput,
            _t: &'a FinalPayTaskRow,
            _p: Option<&'a ThaiPackRow>,
            key: &'a str,
            _n: i64,
        ) -> ExtrasFuture<'a, FinalPayResult> {
            let task_id = input.task_id.clone();
            let key = key.to_owned();
            Box::pin(async move {
                Ok(FinalPayResult {
                    id: format!("final-pay-{key}"),
                    task_id,
                    run_id: format!("payrun-final-{key}"),
                    status: "prepared".into(),
                    version: 1,
                })
            })
        }
    }

    fn target() -> ExtrasTarget {
        ExtrasTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    fn ports(upserts: Arc<Mutex<usize>>) -> Arc<ExtrasPorts> {
        Arc::new(ExtrasPorts {
            reads: Arc::new(ProbeReads),
            unit: Arc::new(ProbeUnit),
            attrs: Arc::new(ProbeAttrs { upserts }),
            iam: Arc::new(ProbeIam),
            mfa: Arc::new(ProbeMfa),
            readiness: Arc::new(ProbeReadiness),
            thai: Arc::new(ProbeThai),
        })
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let upserts = Arc::new(Mutex::new(0));
        assert!(router_with_ports(vec![(target(), ports(upserts.clone()))]).is_ok());
        assert!(
            router_with_ports(vec![
                (target(), ports(upserts.clone())),
                (target(), ports(upserts))
            ])
            .is_err()
        );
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
            "POST /api/v1/holdings/acme/people/{path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-holding: hold-1\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-permissions: {perms}\r\n",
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

    const PUBLISH_BODY: &str = r#"{"expectedVersion":0,"name":"Standard","reason":"Seed the template","definition":{"onboardingTasks":["Welcome aboard"],"offboardingTasks":[],"attributes":[]}}"#;
    const ADOPT_BODY: &str =
        r#"{"templateId":"tpl-1","revision":1,"reason":"Adopt standard template"}"#;
    const PACKAGE_BODY: &str = r#"{"expectedVersion":0,"reason":"Access recipe","definition":{"name":"Engineer","account":"local","grants":[],"groupIds":[],"tasks":[{"kind":"equipment","label":"Laptop"}]}}"#;
    const BIND_BODY: &str =
        r#"{"positionId":"pos-1","packageId":"pkg-1","revision":1,"expectedVersion":2}"#;
    const FINAL_PAY_BODY: &str = r#"{"taskId":"task-1","expectedTaskVersion":3,"payGroupId":"pg-1","periodStart":"2026-12-01","periodEnd":"2026-12-31","payDate":"2027-01-05","currency":"THB","reason":"Final settlement"}"#;

    #[tokio::test]
    async fn router_serves_lifecycle_extras_and_gates_like_retained_routes() {
        let upserts = Arc::new(Mutex::new(0usize));
        let router = router_with_ports(vec![(target(), ports(upserts.clone()))]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        // D8 templates/publish
        let published = http(
            addr,
            post(
                "templates/publish",
                PUBLISH_BODY,
                Some("key-0001"),
                None,
                "iam.roles.manage",
            ),
        )
        .await;
        assert_eq!(published.0, 200);
        assert_eq!(published.1["data"]["version"], json!(1));

        let publish_denied = http(
            addr,
            post(
                "templates/publish",
                PUBLISH_BODY,
                Some("key-0001"),
                None,
                "organization.manage",
            ),
        )
        .await;
        assert_eq!(publish_denied.0, 403);
        assert_eq!(
            publish_denied.1["error"]["code"],
            json!("PERMISSION_REQUIRED")
        );

        // D9 templates/preview (attributes present -> iam.roles.manage
        // also required inside the retained run)
        let previewed = http(
            addr,
            post(
                "templates/preview",
                ADOPT_BODY,
                Some("key-0001"),
                None,
                "organization.manage,iam.roles.manage",
            ),
        )
        .await;
        assert_eq!(previewed.0, 200, "{previewed:?}");
        let token = previewed.1["data"]["previewToken"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(previewed.1["data"]["attributes"][0], json!("Badge"));

        // D10 templates/adopt with the preview token
        let adopt_body = format!(
            "{{\"templateId\":\"tpl-1\",\"revision\":1,\"reason\":\"Adopt standard template\",\"previewToken\":\"{token}\"}}"
        );
        let adopted = http(
            addr,
            post(
                "templates/adopt",
                &adopt_body,
                Some("key-0002"),
                None,
                "organization.manage,iam.roles.manage",
            ),
        )
        .await;
        assert_eq!(adopted.0, 200, "{adopted:?}");
        assert_eq!(*upserts.lock().unwrap(), 1);

        let adopt_stale = http(
            addr,
            post(
                "templates/adopt",
                ADOPT_BODY,
                Some("key-0003"),
                None,
                "organization.manage,iam.roles.manage",
            ),
        )
        .await;
        assert_eq!(adopt_stale.0, 409);
        assert_eq!(
            adopt_stale.1["error"]["code"],
            json!("TEMPLATE_PREVIEW_CHANGED")
        );

        // D11 packages/preview
        let pkg_preview = http(
            addr,
            post(
                "lifecycle/packages/preview",
                PACKAGE_BODY,
                Some("key-0001"),
                None,
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(pkg_preview.0, 200, "{pkg_preview:?}");
        assert_eq!(
            pkg_preview.1["data"]["affectedPositions"][0],
            json!("Engineer")
        );
        assert_eq!(
            pkg_preview.1["data"]["affectedPeople"][0],
            json!("Ada Lovelace")
        );

        // D12 packages/draft
        let draft = http(
            addr,
            post(
                "lifecycle/packages/draft",
                PACKAGE_BODY,
                Some("key-0010"),
                None,
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(draft.0, 200, "{draft:?}");
        assert_eq!(draft.1["data"]["id"], json!("package-key-0010"));
        assert_eq!(draft.1["data"]["revision"], json!(0));

        // D13 packages/publish
        let published_pkg = http(
            addr,
            post(
                "lifecycle/packages/publish",
                PACKAGE_BODY,
                Some("key-0011"),
                None,
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(published_pkg.0, 200, "{published_pkg:?}");
        assert_eq!(published_pkg.1["data"]["revision"], json!(1));

        // D14 position/preview + D15 position/bind
        let bind_preview = http(
            addr,
            post(
                "lifecycle/position/preview",
                BIND_BODY,
                Some("key-0020"),
                None,
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(bind_preview.0, 200, "{bind_preview:?}");
        assert_eq!(bind_preview.1["data"]["token"], json!("tok-1"));

        let bound = http(
            addr,
            post(
                "lifecycle/position/bind",
                BIND_BODY,
                Some("key-0021"),
                None,
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(bound.0, 200, "{bound:?}");
        assert_eq!(bound.1["data"]["id"], json!("pos-1"));
        assert_eq!(bound.1["data"]["version"], json!(3));

        // D16 cases/{id}/request-access
        let access = http(
            addr,
            post(
                "lifecycle/cases/case-1/request-access",
                r#"{"expectedVersion":2}"#,
                Some("key-0030"),
                None,
                "iam.manage",
            ),
        )
        .await;
        assert_eq!(access.0, 200, "{access:?}");
        assert_eq!(access.1["data"]["reviews"][0], json!("review-1"));

        // D17 tasks/{id}/final-pay
        let final_pay = http(
            addr,
            post(
                "lifecycle/tasks/task-1/final-pay",
                FINAL_PAY_BODY,
                Some("key-0040"),
                None,
                "payroll.prepare",
            ),
        )
        .await;
        assert_eq!(final_pay.0, 200, "{final_pay:?}");
        assert_eq!(final_pay.1["data"]["id"], json!("final-pay-key-0040"));
        assert_eq!(final_pay.1["data"]["runId"], json!("payrun-final-key-0040"));
        assert_eq!(final_pay.1["data"]["status"], json!("prepared"));

        // Gates: missing key, bad origin, wrong permission.
        let no_key = http(
            addr,
            post(
                "lifecycle/packages/preview",
                PACKAGE_BODY,
                None,
                None,
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(no_key.0, 422);
        assert_eq!(no_key.1["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let bad_origin = http(
            addr,
            post(
                "lifecycle/packages/preview",
                PACKAGE_BODY,
                Some("key-0001"),
                Some("https://evil.test"),
                "iam.directory.manage",
            ),
        )
        .await;
        assert_eq!(bad_origin.0, 403);
        assert_eq!(bad_origin.1["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let wrong_perm = http(
            addr,
            post(
                "lifecycle/tasks/task-1/final-pay",
                FINAL_PAY_BODY,
                Some("key-0041"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(wrong_perm.0, 403);
        assert_eq!(wrong_perm.1["error"]["code"], json!("PERMISSION_REQUIRED"));

        server.abort();
    }
}
