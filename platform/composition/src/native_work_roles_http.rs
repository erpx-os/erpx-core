//! Private Holding Account role selection. No selected-role header is trusted
//! for this bootstrap; current grants and CAS revision are resolved in Rust.
use crate::{
    http_scope::BusinessScopeSlugs,
    native_work_roles::{self, WorkRoleAction},
};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_control_scope::verify_holding_account_control,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    account_sessions::{require_platform_destination, verify_session_in_transaction},
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_work_projection_server::public::account_workspace_preferences::{
    lock_account_workspace_preferences, read_account_workspace_preferences,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgUnitOfWork, TransactionOptions};
use erpx_platform_shared_server::public::{AssignmentId, BusinessError, Clock, CompanyId, FailureKind};
use std::{collections::BTreeMap, sync::Arc};
pub struct NativeWorkRoleTarget {
    pub control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    pub host: String,
    pub holding_slug: String,
    pub inspector: Arc<HoldingWorkContextInspector>,
}
struct RoleState<C> {
    registry: Arc<ConfiguredHoldingRegistry>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    clock: Arc<C>,
    targets: BTreeMap<(String, String), NativeWorkRoleTarget>,
}
#[derive(Clone, Copy)]
enum RoleResponse {
    Internal,
    ActiveAssignments,
    SelectedAssignment,
}
pub fn native_work_roles_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    clock: Arc<C>,
    targets: Vec<NativeWorkRoleTarget>,
) -> Result<Router, BusinessError> {
    native_work_roles_router_with_selection(policy, registry, scopes, clock, targets, false, false)
}
pub(crate) fn native_work_roles_router_with_selection<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    clock: Arc<C>,
    targets: Vec<NativeWorkRoleTarget>,
    public_assignment_selection: bool,
    public_company_selection: bool,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut configured = BTreeMap::new();
    for target in targets {
        if !policy
            .audience(&target.host)
            .and_then(|a| registry.expected_for_audience(&a).ok())
            .is_some_and(|h| h.slug == target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "WORK_ROLE_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    let router = Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles",
            get(read::<C>).post(write::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/workspace-preference",
            axum::routing::post(save_workspace::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/workspace-preference",
            get(read_section::<C>).post(save_browser_workspace::<C>),
        )
        .route(
            "/api/v1/workspace-preference",
            axum::routing::post(save_current_host_workspace::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/preferences",
            get(read_preferences::<C>).post(select_company::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/companies",
            get(read_companies::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/access",
            get(read_access::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/context",
            get(read_context::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/current",
            get(current::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/work-roles/initialize",
            get(initialize::<C>),
        );
    let router = if public_assignment_selection {
        router
            .route(
                "/api/v1/holdings/{holding_slug}/assignments/active",
                get(read_active::<C>).post(select_active::<C>),
            )
            .route("/launch", get(launch_get::<C>).post(launch_post::<C>))
    } else {
        router
    };
    let router = if public_company_selection {
        router.route(
                "/api/v1/holdings/{holding_slug}/companies/active",
                axum::routing::post(select_active_company::<C>),
            )
    } else {
        router
    };
    Ok(router.with_state(Arc::new(RoleState {
            registry,
            policy,
            scopes,
            clock,
            targets: configured,
        })))
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn input() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Use a role selection and its current revision.",
    )
}
fn company_required() -> BusinessError {
    BusinessError::invalid("COMPANY_CONTEXT_REQUIRED", "Choose a Company.")
}
fn selection_cookie(name: &str, value: &str, max_age: u32) -> Result<HeaderValue, BusinessError> {
    if !value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
        return Err(input());
    }
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite=Lax; Priority=High"
    )).map_err(|_| input())
}
fn cookie_company(headers: &HeaderMap, holding_id: &str) -> Option<CompanyId> {
    let name = format!("erpx_company_{holding_id}");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| {
            let (cookie_name, value) = part.trim().split_once('=')?;
            (cookie_name == name && !value.is_empty() && value.len() <= 128)
                .then(|| value.to_owned())
        })
        .and_then(|value| CompanyId::new(value).ok())
}
fn workspace_company(
    held: Option<CompanyId>,
    headers: &HeaderMap,
    holding_id: &str,
) -> Result<Option<CompanyId>, BusinessError> {
    if let Some(company) = held {
        return Ok(Some(company));
    }
    if let Some(requested) = unique_request_header(headers, "x-erpx-requested-company")? {
        return CompanyId::new(requested).map(Some);
    }
    Ok(cookie_company(headers, holding_id))
}
type RoleResult<T> = Result<T, PgTransactionError<BusinessError>>;

fn option_href(option: &native_work_roles::NativeWorkRoleOption) -> String {
    match (option.branch_slug.as_deref(), option.department_slug.as_deref()) {
        (Some(branch), Some(department)) => format!("/{branch}/{department}/sales"),
        (Some(branch), None) => format!("/{branch}/sales"),
        (None, Some(department)) => format!("/departments/{department}/sales"),
        (None, None) => "/sales".into(),
    }
}


fn holding_option_href(
    holding_slug: &str,
    option: &native_work_roles::NativeWorkRoleOption,
) -> Result<String, BusinessError> {
    let mut url = url::Url::parse("https://routes.invalid/holdings")
        .map_err(|_| input())?;
    {
        let mut segments = url.path_segments_mut().map_err(|_| input())?;
        segments.push(holding_slug);
        match option.scope_kind {
            "holding" => {}
            "branch" => {
                segments.push("branches").push(option.branch_slug.as_deref().ok_or_else(input)?);
            }
            "department" => {
                if let Some(branch) = option.branch_slug.as_deref() {
                    segments.push("branches").push(branch);
                }
                segments.push("departments").push(option.department_slug.as_deref().ok_or_else(input)?);
            }
            _ => return Err(input()),
        }
        segments.push("home");
    }
    Ok(url.path().to_owned())
}

fn assignment_option_href(
    holding_slug: &str,
    option: &native_work_roles::NativeWorkRoleOption,
) -> Result<String, BusinessError> {
    if holding_slug == "oasis-demo" {
        Ok(option_href(option))
    } else {
        holding_option_href(holding_slug, option)
    }
}

fn active_assignments(
    state: native_work_roles::NativeWorkRoleState,
    holding_slug: &str,
) -> RoleResult<serde_json::Value> {
    let options = state.options.iter().map(|option| {
        let mut data = serde_json::to_value(option).map_err(|_| input())?;
        data["href"] = serde_json::Value::String(assignment_option_href(holding_slug, option)?);
        Ok(data)
    }).collect::<Result<Vec<_>, BusinessError>>()?;
    let revision = state.selection.as_ref().map_or(0, |selection| selection.revision);
    let selected = state.selection.as_ref().filter(|_| state.valid);
    Ok(serde_json::json!({
        "valid": state.valid,
        "options": options,
        "revision": revision,
        "assignmentVersion": selected.and_then(|s| s.assignment_version),
        "assignmentId": selected.and_then(|s| s.assignment_id.as_deref()),
        "companyId": state.company_id,
        "userId": state.user_id,
    }))
}
fn selected_assignment(
    state: native_work_roles::NativeWorkRoleState,
    holding_slug: &str,
) -> RoleResult<(serde_json::Value, String)> {
    let selected = state.selection.as_ref().ok_or_else(input)?;
    let option = state.options.iter()
        .find(|option| Some(option.id.as_str()) == selected.assignment_id.as_deref())
        .ok_or_else(input)?;
    Ok((serde_json::json!({
        "assignmentId": option.id,
        "revision": selected.revision,
        "href": assignment_option_href(holding_slug, option)?,
        "companyId": state.company_id,
        "userId": state.user_id,
        "appliesToWorkspace": state.valid,
    }), state.holding_id))
}
async fn read<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    run(s, slug, headers, Ok(WorkRoleAction::Restore), false, RoleResponse::Internal).await
}
fn preference_service<C: Clock + Send + Sync + 'static>(
    s: &RoleState<C>,
    t: &NativeWorkRoleTarget,
) -> crate::native_account_preferences::NativeAccountPreferenceService<C> {
    crate::native_account_preferences::NativeAccountPreferenceService {
        control: t.control.clone(),
        inspector: t.inspector.clone(),
        policy: s.policy.clone(),
        registry: s.registry.clone(),
        clock: s.clock.clone(),
    }
}
enum Outcome {
    Value(serde_json::Value),
    Conflict(Option<String>, u64),
}
type OutcomeResult = Result<Outcome, PgTransactionError<BusinessError>>;
fn outcome_response(result: OutcomeResult) -> Response {
    match result {
        Ok(Outcome::Value(data)) => respond(Ok(data)),
        Ok(Outcome::Conflict(section, revision)) => conflict_response(section, revision),
        Err(error) => respond::<serde_json::Value>(Err(error)),
    }
}
async fn save_workspace<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    outcome_response(remember_workspace(s, Some(slug), request, false).await)
}

async fn save_browser_workspace<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    outcome_response(remember_workspace(s, Some(slug), request, true).await)
}

async fn save_current_host_workspace<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    request: Request,
) -> Response {
    outcome_response(remember_workspace(s, None, request, true).await)
}

async fn remember_workspace<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    slug: Option<String>,
    request: Request,
    browser: bool,
) -> OutcomeResult {
    let (parts, body) = request.into_parts();
    let headers = parts.headers;
    let inbound = parse_inbound_account_request(&s.policy, &headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing().into());
    }
    let binding = s.registry.expected_for_audience(inbound.audience())?;
    let slug = slug.as_deref().unwrap_or(&binding.slug);
    let host = inbound.host().to_owned();
    let target = s.targets.get(&(host.clone(), slug.into())).ok_or_else(missing)?;
    let origin = unique_request_header(&headers, "origin")?;
    if origin != Some(inbound.expected_origin()) {
        diagnose_origin(origin);
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )
        .into());
    }
    let bytes = to_bytes(body, 16384).await.map_err(|_| input())?;
    let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| input())?;
    if browser && section_shape(&raw) {
        let (section, expected) = section_body(&raw)?;
        let control = target.control.clone();
        let proof = inbound.into_proof();
        let validated = match section.as_deref() {
            None => None,
            Some(section_id) => {
                let (branch_slug, department_slug) = s.scopes.slugs(&headers)?;
                let scope = section_scope(
                    &headers,
                    binding.holding_id.as_str(),
                    branch_slug,
                    department_slug,
                )?;
                let company = section_company(&s, target, &host, proof.clone(), &scope).await?;
                if company.is_none()
                    && scope.front_company_slug.is_none()
                    && scope.branch_slug.is_none()
                    && scope.department_slug.is_none()
                {
                    return Err(company_required().into());
                }
                let validated =
                    validate_section(&s, target, &host, proof.clone(), &scope, company, section_id)
                        .await?;
                Some(validated)
            }
        };
        return save_section(s, control, host, proof, section, expected, validated).await;
    }
    let path = if browser {
        let base = raw
            .get("base")
            .and_then(|v| v.as_str())
            .filter(|base| base.len() <= 512)
            .ok_or_else(|| {
                BusinessError::invalid("INVALID_WORKSPACE", "Choose an available workspace.")
            })?;
        if base == "/platform" {
            let control = target.control.clone();
            let audience = inbound.audience().clone();
            let proof = inbound.into_proof();
            return PgUnitOfWork::new(control)
                .run(TransactionOptions::default(), move |connection| {
                    let (s, audience, proof) = (s.clone(), audience.clone(), proof.clone());
                    Box::pin(async move {
                        let now = s.clock.now().get();
                        let session = verify_session_in_transaction(
                            connection, &proof, &audience, &s.policy.environment, now, &s.registry,
                        ).await?.ok_or_else(|| BusinessError::new(
                            FailureKind::Unauthenticated, "UNAUTHENTICATED", "Sign in to continue.",
                        ))?;
                        require_platform_destination(connection, &session, now).await?;
                        Ok(serde_json::json!({"saved": true}))
                    })
                }).await.map(Outcome::Value);
        }
        format!("{base}/home")
    } else {
        raw.get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(input)?
            .to_owned()
    };
    let selector =
        erpx_work_projection_server::public::workspace_preference::workspace_preference_scope(
            &path, slug,
        )?;
    let requested =
        CapturedHoldingMutation::capture(&headers, selector.branch_slug, selector.department_slug)
            .resolve()?;
    if raw
        .get("companyId")
        .is_some_and(|v| v.as_str() != Some(requested.company_id.as_str()))
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Review your current Company.",
        )
        .into());
    }
    let preferences = preference_service(&s, target)
        .remember_workspace(host, inbound.into_proof(), path, requested)
        .await?;
    if browser {
        Ok(Outcome::Value(serde_json::json!({"saved": true})))
    } else {
        serde_json::to_value(preferences)
            .map(Outcome::Value)
            .map_err(|_| input().into())
    }
}
fn section_shape(raw: &serde_json::Value) -> bool {
    raw.get("sectionId").is_some() || raw.get("expectedRevision").is_some()
}
fn section_body(raw: &serde_json::Value) -> Result<(Option<String>, u64), BusinessError> {
    let section = match raw.get("sectionId") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or_else(|| {
                    BusinessError::invalid("INVALID_SECTION", "Choose an available section.")
                })?
                .to_owned(),
        ),
    };
    let expected = raw
        .get("expectedRevision")
        .and_then(|v| v.as_u64())
        .filter(|n| *n <= 9_007_199_254_740_991)
        .ok_or_else(|| {
            BusinessError::invalid("INVALID_SECTION", "Choose an available section.")
        })?;
    Ok((section, expected))
}
#[derive(Clone, Debug)]
struct SectionScope {
    company: Option<CompanyId>,
    front_company_slug: Option<String>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    expected: Option<erpx_identity_access_server::public::work_context::ExpectedWorkSelection>,
    captured_company: Option<CompanyId>,
}
#[derive(Clone)]
struct ValidatedSection {
    user_id: String,
    session_id: String,
    holding_id: String,
    deadline: i64,
}
fn section_granted(
    state: &native_work_roles::NativeWorkRoleState,
    company_id: &str,
    section: &str,
    now: i64,
) -> bool {
    if !state.valid || state.company_id != company_id || state.expires_at <= now {
        return false;
    }
    let Some(selection) = state.selection.as_ref() else {
        return false;
    };
    if selection.expires_at <= now {
        return false;
    }
    let Some(option) = state.options.iter().find(|option| {
        Some(option.id.as_str()) == selection.assignment_id.as_deref()
            && Some(option.version) == selection.assignment_version
    }) else {
        return false;
    };
    if option.company_id != company_id || option.valid_until <= now {
        return false;
    }
    let lineage = match option.scope_kind {
        "holding" => true,
        "branch" => {
            option.scope_node_id.is_some()
                && option.scope_node_id.as_deref() == state.branch_id.as_deref()
        }
        "department" => {
            option.scope_node_id.is_some()
                && option.scope_node_id.as_deref() == state.department_id.as_deref()
        }
        _ => false,
    };
    if !lineage || !option.modules.iter().any(|module| module == section) {
        return false;
    }
    state.context.as_ref().is_some_and(|context| {
        context.expires_at > now
            && context.sections.iter().any(|entry| entry.id.as_str() == section)
    })
}
fn section_scope(
    headers: &HeaderMap,
    holding_id: &str,
    branch_slug: Option<String>,
    department_slug: Option<String>,
) -> Result<SectionScope, BusinessError> {
    let front_company_slug =
        unique_request_header(headers, "x-erpx-front-company")?.map(str::to_owned);
    let captured = [
        "x-erpx-context-company",
        "x-erpx-context-revision",
        "x-erpx-context-assignment",
        "x-erpx-context-assignment-version",
    ]
    .iter()
    .any(|name| headers.contains_key(*name));
    if captured {
        let request = CapturedHoldingMutation::capture(
            headers,
            branch_slug.clone(),
            department_slug.clone(),
        )
        .resolve()?;
        return Ok(SectionScope {
            company: Some(request.company_id.clone()),
            front_company_slug,
            branch_slug,
            department_slug,
            expected: request.expected.clone(),
            captured_company: Some(request.company_id),
        });
    }
    Ok(SectionScope {
        company: workspace_company(None, headers, holding_id)?,
        front_company_slug,
        branch_slug,
        department_slug,
        expected: None,
        captured_company: None,
    })
}
async fn section_company<C: Clock + Send + Sync + 'static>(
    s: &Arc<RoleState<C>>,
    target: &NativeWorkRoleTarget,
    host: &str,
    proof: DeviceProof,
    scope: &SectionScope,
) -> RoleResult<Option<CompanyId>> {
    if let Some(company) = scope.company.clone() {
        return Ok(Some(company));
    }
    if scope.front_company_slug.is_some() {
        return Ok(None);
    }
    let preferences = preference_service(s, target)
        .read(host.to_owned(), proof.clone())
        .await?;
    if let Some(company) = preferences.company {
        return Ok(Some(CompanyId::new(company.company_id)?));
    }
    let companies =
        native_work_roles::companies(&target.inspector, host, proof, s.clock.clone()).await?;
    let [company] = companies.companies.as_slice() else {
        return Ok(None);
    };
    Ok(Some(CompanyId::new(company.id.clone())?))
}
async fn validate_section<C: Clock + Send + Sync + 'static>(
    s: &Arc<RoleState<C>>,
    target: &NativeWorkRoleTarget,
    host: &str,
    proof: DeviceProof,
    scope: &SectionScope,
    company: Option<CompanyId>,
    section: &str,
) -> RoleResult<ValidatedSection> {
    let state = native_work_roles::execute_workspace(
        &target.inspector,
        host,
        proof,
        native_work_roles::WorkRoleWorkspace {
            company: company.clone(),
            front_company_slug: scope.front_company_slug.clone(),
            branch_slug: scope.branch_slug.clone(),
            department_slug: scope.department_slug.clone(),
            expected: scope.expected.clone(),
            captured_company: scope.captured_company.clone(),
        },
        s.clock.clone(),
        WorkRoleAction::Context {
            destination: "home".to_owned(),
            api: false,
        },
    )
    .await?;
    if let Some(company) = &company {
        if company.as_str() != state.company_id {
            return Err(BusinessError::invalid(
                "INVALID_SECTION",
                "Choose an available section.",
            )
            .into());
        }
    }
    let company_id = state.company_id.clone();
    if !section_granted(&state, &company_id, section, s.clock.now().get()) {
        return Err(BusinessError::invalid(
            "INVALID_SECTION",
            "Choose an available section.",
        )
        .into());
    }
    let Some(context) = state.context.as_ref() else {
        return Err(BusinessError::invalid(
            "INVALID_SECTION",
            "Choose an available section.",
        )
        .into());
    };
    Ok(ValidatedSection {
        user_id: state.user_id.clone(),
        session_id: state.session_id.clone(),
        holding_id: state.holding_id.clone(),
        deadline: context.expires_at,
    })
}
async fn section_visible<C: Clock + Send + Sync + 'static>(
    s: &Arc<RoleState<C>>,
    target: &NativeWorkRoleTarget,
    host: &str,
    proof: DeviceProof,
    scope: &SectionScope,
    company: Option<CompanyId>,
    section: &str,
) -> RoleResult<bool> {
    match validate_section(s, target, host, proof, scope, company, section).await {
        Ok(_) => Ok(true),
        Err(PgTransactionError::Business(error))
            if matches!(error.kind, FailureKind::Conflict) =>
        {
            Err(error.into())
        }
        Err(PgTransactionError::Business(_)) => Ok(false),
        Err(error) => Err(error),
    }
}
async fn save_section<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    host: String,
    proof: DeviceProof,
    section: Option<String>,
    expected: u64,
    validated: Option<ValidatedSection>,
) -> OutcomeResult {
    let policy = s.policy.clone();
    let registry = s.registry.clone();
    let clock = s.clock.clone();
    PgUnitOfWork::new(control)
        .run(TransactionOptions::default(), move |c| {
            let policy = policy.clone();
            let registry = registry.clone();
            let proof = proof.clone();
            let host = host.clone();
            let clock = clock.clone();
            let section = section.clone();
            let validated = validated.clone();
            Box::pin(async move {
                lock_account_workspace_preferences(c, true).await?;
                let account = verify_holding_account_control(
                    c,
                    &host,
                    proof,
                    (*policy).clone(),
                    registry,
                    clock.now().get(),
                )
                .await?;
                let prefs =
                    read_account_workspace_preferences(c, account.user_id(), account.holding_id())
                        .await?;
                prefs.require_current(c).await?;
                account.require_current(c, clock.now().get()).await?;
                if let Some(validated) = &validated {
                    if validated.user_id != account.user_id().as_str()
                        || validated.session_id != account.session().id
                        || validated.holding_id != account.holding_id().as_str()
                        || clock.now().get() >= validated.deadline
                    {
                        return Err(BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your work role changed. Reload and review before submitting.",
                        )
                        .into());
                    }
                }
                let current = prefs.revision()?;
                if current != expected {
                    return Ok(Outcome::Conflict(prefs.section()?, current));
                }
                let saved = prefs
                    .remember_section(c, section.as_deref(), expected, clock.now().get())
                    .await?;
                saved.require_current(c).await?;
                account.require_current(c, clock.now().get()).await?;
                let saved_section = saved.section()?;
                let saved_revision = saved.revision()?;
                Ok(Outcome::Value(serde_json::json!({
                    "sectionId": saved_section,
                    "revision": saved_revision,
                })))
            })
        })
        .await
}
async fn read_section<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result: Result<_, PgTransactionError<BusinessError>> = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = s.targets.get(&(host.into(), slug)).ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&s.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        let origin = unique_request_header(&headers, "origin")?;
        if origin.is_some_and(|v| v != inbound.expected_origin()) {
            diagnose_origin(origin);
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let binding = s.registry.expected_for_audience(inbound.audience())?;
        let (branch_slug, department_slug) = s.scopes.slugs(&headers)?;
        let scope = section_scope(
            &headers,
            binding.holding_id.as_str(),
            branch_slug,
            department_slug,
        )?;
        let proof = inbound.into_proof();
        let validation_proof = proof.clone();
        let host = host.to_owned();
        let validation_host = host.clone();
        let policy = s.policy.clone();
        let registry = s.registry.clone();
        let clock = s.clock.clone();
        let (section, revision) = PgUnitOfWork::new(target.control.clone())
            .run(TransactionOptions::default(), move |c| {
                let policy = policy.clone();
                let registry = registry.clone();
                let proof = proof.clone();
                let host = host.clone();
                let clock = clock.clone();
                Box::pin(async move {
                    lock_account_workspace_preferences(c, false).await?;
                    let account = verify_holding_account_control(
                        c,
                        &host,
                        proof,
                        (*policy).clone(),
                        registry,
                        clock.now().get(),
                    )
                    .await?;
                    let prefs = read_account_workspace_preferences(
                        c,
                        account.user_id(),
                        account.holding_id(),
                    )
                    .await?;
                    prefs.require_current(c).await?;
                    account.require_current(c, clock.now().get()).await?;
                    if prefs.workspace()?.is_none() {
                        return Err(missing().into());
                    }
                    let section = prefs.section()?;
                    let revision = prefs.revision()?;
                    Ok((section, revision))
                })
            })
            .await?;
        let visible = match section.as_deref() {
            None => None,
            Some(section_id) => {
                let company =
                    section_company(&s, target, &validation_host, validation_proof.clone(), &scope)
                        .await?;
                let granted = if company.is_none()
                    && scope.front_company_slug.is_none()
                    && scope.branch_slug.is_none()
                    && scope.department_slug.is_none()
                {
                    false
                } else {
                    section_visible(
                        &s,
                        target,
                        &validation_host,
                        validation_proof.clone(),
                        &scope,
                        company,
                        section_id,
                    )
                    .await?
                };
                granted.then(|| section_id.to_owned())
            }
        };
        Ok(serde_json::json!({
            "sectionId": visible,
            "revision": revision,
        }))
    }
    .await;
    respond(result)
}
async fn read_preferences<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result: Result<_, PgTransactionError<BusinessError>> = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = s.targets.get(&(host.into(), slug)).ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&s.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        let origin = unique_request_header(&headers, "origin")?;
        if origin.is_some_and(|v| v != inbound.expected_origin()) {
            diagnose_origin(origin);
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        preference_service(&s, target)
            .read(host.into(), inbound.into_proof())
            .await
    }
    .await;
    respond(result)
}
async fn select_company<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    respond(select_company_state(s, slug, request).await)
}
async fn select_active_company<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = select_company_state(s, slug, request).await.and_then(|state| {
        let company = state.company.ok_or_else(input)?.company_id;
        let cookie = selection_cookie(&format!("erpx_company_{}", state.holding_id), &company, 31_536_000)?;
        Ok((company, cookie))
    });
    match result {
        Ok((company, cookie)) => {
            let mut response = respond(Ok(serde_json::json!({"companyId": company})));
            response.headers_mut().append(header::SET_COOKIE, cookie);
            response
        }
        Err(error) => respond::<serde_json::Value>(Err(error)),
    }
}
async fn select_company_state<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    slug: String,
    request: Request,
) -> Result<crate::native_account_preferences::NativeAccountPreferences, PgTransactionError<BusinessError>> {
    let (parts, body) = request.into_parts();
    let headers = parts.headers;
    async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = s.targets.get(&(host.into(), slug)).ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&s.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        let origin = unique_request_header(&headers, "origin")?;
        if origin != Some(inbound.expected_origin()) {
            diagnose_origin(origin);
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let workspace = s.scopes.slugs(&headers)?;
        let lineage = if workspace != (None, None) {
            Some((
                workspace.0,
                workspace.1,
                unique_request_header(&headers, "x-erpx-context-company")?.map(str::to_owned),
            ))
        } else {
            None
        };
        if lineage.is_some() {
            return preference_service(&s, target)
                .select_company(host.into(), inbound.into_proof(), String::new(), lineage)
                .await;
        }
        let bytes = to_bytes(body, 16384).await.map_err(|_| input())?;
        let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| input())?;
        if raw.get("path").is_some()
            || raw
                .get("operation")
                .and_then(|v| v.as_str())
                .is_some_and(|v| v != "company")
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_WORKSPACE_PREFERENCE_UNAVAILABLE",
                "This workspace preference command is not enabled yet.",
            )
            .into());
        }
        let company = raw
            .get("companyId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .ok_or_else(input)?;
        preference_service(&s, target)
            .select_company(host.into(), inbound.into_proof(), company.into(), lineage)
            .await
    }
    .await
}
async fn read_companies<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result: Result<_, PgTransactionError<BusinessError>> = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = s.targets.get(&(host.into(), slug)).ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&s.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        let origin = unique_request_header(&headers, "origin")?;
        if origin.is_some_and(|v| v != inbound.expected_origin()) {
            diagnose_origin(origin);
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        native_work_roles::companies(
            &target.inspector,
            host,
            inbound.into_proof(),
            s.clock.clone(),
        )
        .await
    }
    .await;
    respond(result)
}
async fn read_access<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    read_workspace(s, slug, headers, false).await
}
async fn read_context<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    read_workspace(s, slug, headers, true).await
}
async fn read_workspace<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    slug: String,
    headers: HeaderMap,
    context: bool,
) -> Response {
    let result: Result<_, PgTransactionError<BusinessError>> = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = s.targets.get(&(host.into(), slug.clone())).ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&s.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        let origin = unique_request_header(&headers, "origin")?;
        if origin.is_some_and(|v| v != inbound.expected_origin()) {
            diagnose_origin(origin);
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let front_company_slug =
            unique_request_header(&headers, "x-erpx-front-company")?.map(str::to_owned);
        let (branch_slug, department_slug) = s.scopes.slugs(&headers)?;
        let unsafe_method = unique_request_header(&headers, "x-erpx-method")?
            .is_some_and(|m| !matches!(m, "GET" | "HEAD" | "OPTIONS"));
        let captured = if context
            && (unsafe_method
                || [
                    "x-erpx-context-revision",
                    "x-erpx-context-assignment",
                    "x-erpx-context-assignment-version",
                ]
                .iter()
                .any(|k| headers.contains_key(*k)))
        {
            Some(
                CapturedHoldingMutation::capture(
                    &headers,
                    branch_slug.clone(),
                    department_slug.clone(),
                )
                .resolve_rendered_read()?,
            )
        } else {
            None
        };
        let held = captured.as_ref().map(|r| r.company_id.clone());
        let binding = s.registry.expected_for_audience(inbound.audience())?;
        if binding.slug != slug {
            return Err(missing().into());
        }
        let company = workspace_company(held, &headers, binding.holding_id.as_str())?;
        let input = native_work_roles::WorkRoleWorkspace {
            company,
            front_company_slug,
            branch_slug,
            department_slug,
            expected: captured.as_ref().and_then(|r| r.expected.clone()),
            captured_company: captured.map(|r| r.company_id),
        };
        native_work_roles::execute_workspace(
            &target.inspector,
            host,
            inbound.into_proof(),
            input,
            s.clock.clone(),
            if context {
                WorkRoleAction::Context {
                    destination: unique_request_header(&headers, "x-erpx-destination")?
                        .unwrap_or("")
                        .to_owned(),
                    api: unique_request_header(&headers, "x-erpx-api")? != Some("false"),
                }
            } else {
                WorkRoleAction::Inspect
            },
        )
        .await
    }
    .await;
    respond(result)
}
async fn current<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    run(s, slug, headers, Ok(WorkRoleAction::Inspect), false, RoleResponse::Internal).await
}
async fn initialize<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    run(s, slug, headers, Ok(WorkRoleAction::Initialize), false, RoleResponse::Internal).await
}
async fn read_active<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let action = if slug == "oasis-demo" {
        WorkRoleAction::Inspect
    } else {
        WorkRoleAction::Restore
    };
    run(s, slug, headers, Ok(action), false, RoleResponse::ActiveAssignments).await
}
async fn select_active<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_role(s, slug, request, RoleResponse::SelectedAssignment).await
}
async fn write<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_role(s, slug, request, RoleResponse::Internal).await
}
fn select_action(
    raw: &serde_json::Value,
    response_kind: RoleResponse,
) -> Result<WorkRoleAction, BusinessError> {
    if matches!(response_kind, RoleResponse::Internal)
        && raw.get("action").and_then(|v| v.as_str()) == Some("initialize")
    {
        return Ok(WorkRoleAction::Initialize);
    }
    let assignment = raw
        .get("assignmentId")
        .and_then(|v| v.as_str())
        .ok_or_else(input)?;
    if assignment.len() > 128 {
        return Err(input());
    }
    let revision = raw
        .get("revision")
        .and_then(|v| v.as_i64())
        .filter(|n| (0..9_007_199_254_740_991).contains(n))
        .ok_or_else(input)?;
    let remember = match raw.get("remember") {
        None => true,
        Some(v) => v.as_bool().ok_or_else(input)?,
    };
    let expected_version = match raw.get("assignmentVersion") {
        None => None,
        Some(v) => Some(
            v.as_i64()
                .filter(|n| (1..=9_007_199_254_740_991).contains(n))
                .ok_or_else(input)?,
        ),
    };
    Ok(WorkRoleAction::Select {
        assignment: AssignmentId::new(assignment)?,
        expected_version,
        revision,
        remember,
    })
}
async fn write_role<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    slug: String,
    request: Request,
    response_kind: RoleResponse,
) -> Response {
    let (parts, body) = request.into_parts();
    // Bounded input; the role actor is always resolved from the native Account proof.
    let action = async {
        let bytes = to_bytes(body, 16384).await.map_err(|_| input())?;
        let parsed = erpx_workflow_server::public::commands::CommandJson::parse(
            std::str::from_utf8(&bytes).map_err(|_| input())?,
        )?;
        let raw: serde_json::Value = serde_json::from_str(parsed.as_str()).map_err(|_| input())?;
        select_action(&raw, response_kind)
    }
    .await;
    run(s, slug, parts.headers, action, true, response_kind).await
}
async fn run<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    slug: String,
    headers: HeaderMap,
    action: Result<WorkRoleAction, BusinessError>,
    mutation: bool,
    response_kind: RoleResponse,
) -> Response {
    let holding_slug = slug.clone();
    let result: Result<_, PgTransactionError<BusinessError>> = async {
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = s.targets.get(&(host.into(), slug)).ok_or_else(missing)?;
        let inbound = parse_inbound_account_request(&s.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        let origin = unique_request_header(&headers, "origin")?;
        if (mutation && origin != Some(inbound.expected_origin()))
            || origin.is_some_and(|v| v != inbound.expected_origin())
        {
            diagnose_origin(origin);
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let proof = inbound.into_proof();
        let selected_company = unique_request_header(&headers, "x-erpx-context-company")?;
        let company = if let Some(company) = selected_company {
            CompanyId::new(company)?
        } else if matches!(response_kind, RoleResponse::Internal) {
            return Err(company_required().into());
        } else {
            let preferences = preference_service(&s, target)
                .read(host.into(), proof.clone())
                .await?;
            if let Some(company) = preferences.company {
                CompanyId::new(company.company_id)?
            } else {
                let companies = native_work_roles::companies(
                    &target.inspector, host, proof.clone(), s.clock.clone(),
                ).await?;
                let [company] = companies.companies.as_slice() else {
                    return Err(company_required().into());
                };
                CompanyId::new(company.id.clone())?
            }
        };
        let (branch_slug, department_slug) = s.scopes.slugs(&headers)?;
        // Selectors are untrusted. Identity/Organization verify the exact current
        // Company and hierarchy inside the retained authenticated Holding unit.
        let request = HoldingWorkspaceRequest {
            company_id: company,
            branch_slug,
            department_slug,
            expected: None,
            mutation,
        };
        native_work_roles::execute(
            &target.inspector,
            host,
            proof,
            request,
            s.clock.clone(),
            action?,
        )
        .await
    }
    .await;
    match response_kind {
        RoleResponse::Internal => respond(result),
        RoleResponse::ActiveAssignments => respond(result.and_then(|state| active_assignments(state, &holding_slug))),
        RoleResponse::SelectedAssignment => match result.and_then(|state| selected_assignment(state, &holding_slug)) {
            Ok((data, holding)) => {
                let mut response = respond(Ok(data));
                for prefix in ["erpx_assignment_", "erpx_role_preference_"] {
                    match selection_cookie(&format!("{prefix}{holding}"), "", 0) {
                        Ok(cookie) => { response.headers_mut().append(header::SET_COOKIE, cookie); }
                        Err(error) => return respond::<serde_json::Value>(Err(error.into())),
                    }
                }
                response
            }
            Err(error) => respond::<serde_json::Value>(Err(error)),
        },
    }
}
fn pct_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = |b: u8| -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                };
                if i + 2 >= bytes.len() {
                    return None;
                }
                out.push(hex(bytes[i + 1])? * 16 + hex(bytes[i + 2])?);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}
fn launch_target(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > 2000 || !value.starts_with('/') || value.starts_with("//") {
        return None;
    }
    if value.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return None;
    }
    let decoded = pct_decode(value)?;
    if decoded.starts_with("//") || decoded.bytes().any(|b| b == b'\\' || b < 0x20 || b == 0x7f) {
        return None;
    }
    let path_end = value.find(['?', '#']).unwrap_or(value.len());
    let path = &value[..path_end];
    if path.contains('\\') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes[i + 1].to_ascii_lowercase();
            let lo = bytes[i + 2].to_ascii_lowercase();
            if (hi == b'2' && lo == b'f')
                || (hi == b'5' && lo == b'c')
                || ((hi == b'0' || hi == b'1') && bytes[i + 2].is_ascii_hexdigit())
            {
                return None;
            }
        }
        i += 1;
    }
    let url = url::Url::parse(&format!("https://erpx.invalid{value}")).ok()?;
    if url.origin().ascii_serialization() != "https://erpx.invalid" {
        return None;
    }
    let mut segments = url.path().split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return None;
    }
    if segments.next().is_none_or(|slug| slug.is_empty()) {
        return None;
    }
    let mut out = url.path().to_owned();
    if let Some(query) = url.query() {
        out.push('?');
        out.push_str(query);
    }
    if let Some(fragment) = url.fragment() {
        out.push('#');
        out.push_str(fragment);
    }
    Some(out)
}
fn launch_slug(next: &str) -> Option<String> {
    let path_end = next.find(['?', '#']).unwrap_or(next.len());
    let mut segments = next[..path_end].split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return None;
    }
    pct_decode(segments.next()?)
}
fn launch_scope(next: &str) -> Option<(Option<String>, Option<String>)> {
    let path = next.split(['?', '#']).next().unwrap_or(next);
    let mut segments = path.split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return None;
    }
    if segments.next().is_none_or(|slug| slug.is_empty()) {
        return None;
    }
    let rest: Vec<String> = segments.map(pct_decode).collect::<Option<Vec<String>>>()?;
    if rest
        .iter()
        .any(|segment| segment.contains('/') || segment.contains('\\'))
    {
        return None;
    }
    let slug_of = |index: usize| -> Option<String> {
        rest.get(index)
            .filter(|segment| !segment.is_empty() && segment.len() <= 128)
            .cloned()
    };
    match rest.first().map(String::as_str) {
        Some("branches") => {
            let branch = slug_of(1)?;
            match rest.get(2).map(String::as_str) {
                Some("departments") => Some((Some(branch), Some(slug_of(3)?))),
                _ => Some((Some(branch), None)),
            }
        }
        Some("departments") => Some((None, Some(slug_of(1)?))),
        _ => Some((None, None)),
    }
}
fn launch_assignment_granted(
    state: &native_work_roles::NativeWorkRoleState,
    company_id: &str,
    assignment_id: &str,
    version: i64,
    now: i64,
) -> bool {
    if state.company_id != company_id || state.expires_at <= now {
        return false;
    }
    let Some(option) = state
        .options
        .iter()
        .find(|option| option.id == assignment_id && option.version == version)
    else {
        return false;
    };
    if option.company_id != company_id || option.valid_until <= now {
        return false;
    }
    match option.scope_kind {
        "holding" => true,
        "branch" => {
            option.scope_node_id.is_some()
                && option.scope_node_id.as_deref() == state.branch_id.as_deref()
        }
        "department" => {
            option.scope_node_id.is_some()
                && option.scope_node_id.as_deref() == state.department_id.as_deref()
        }
        _ => false,
    }
}
fn launch_input(query: Option<&str>) -> Option<(CompanyId, String)> {
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match key.as_ref() {
            "companyId" if company.is_none() => company = Some(value.into_owned()),
            "next" if next.is_none() => next = Some(value.into_owned()),
            _ => {}
        }
    }
    let company = company?;
    if company.is_empty() || company.len() > 128 {
        return None;
    }
    Some((CompanyId::new(company.as_str()).ok()?, launch_target(&next?)?))
}
fn launch_query(path: &str, company: &str, next: &str, notice: bool) -> String {
    let mut query = String::new();
    {
        let mut ser = url::form_urlencoded::Serializer::new(&mut query);
        ser.append_pair("companyId", company);
        ser.append_pair("next", next);
        if notice {
            ser.append_pair("notice", "access-changed");
        }
    }
    format!("{path}?{query}")
}
fn launch_loop_path(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let Some(decoded) = pct_decode(path) else {
        return true;
    };
    decoded
        .split('/')
        .any(|segment| segment == "launch" || segment == "choose-work-role")
}
fn launch_reentry_target(next: &str) -> Option<String> {
    if let Some(target) = launch_target(next)
        .filter(|target| launch_scope(target).is_some() && !launch_loop_path(target))
    {
        return Some(target);
    }
    let slug = launch_slug(next)?;
    if slug.is_empty()
        || slug.len() > 128
        || slug == "."
        || slug == ".."
        || slug == "launch"
        || slug == "choose-work-role"
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return None;
    }
    Some(format!("/holdings/{slug}/home"))
}
fn launch_error(status: StatusCode, code: &str, message: &str) -> Response {
    secured((status, Json(serde_json::json!({"error": {"code": code, "message": message}}))).into_response())
}
fn launch_status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn launch_redirect(location: &str) -> Response {
    match HeaderValue::from_str(location) {
        Ok(value) => secured((StatusCode::SEE_OTHER, [(header::LOCATION, value)]).into_response()),
        Err(_) => launch_error(StatusCode::BAD_REQUEST, "INVALID_PRODUCT_WORKSPACE", "Select a valid product workspace."),
    }
}
fn origin_reason(origin: Option<&str>) -> &'static str {
    if origin.is_none() {
        "missing_trusted_origin"
    } else {
        "origin_mismatch"
    }
}
fn diagnose_origin(origin: Option<&str>) {
    tracing::warn!(reason = origin_reason(origin), "work role origin check failed");
}
fn masked_reason(error: &PgTransactionError<BusinessError>) -> Option<&'static str> {
    match error {
        PgTransactionError::Persistence(_) => Some("storage"),
        PgTransactionError::Business(_) => None,
    }
}
fn diagnose(error: &PgTransactionError<BusinessError>) {
    if let Some(reason) = masked_reason(error) {
        tracing::warn!(reason, "work role storage failed");
    }
}
fn launch_fail(error: PgTransactionError<BusinessError>, html: bool, company: &str, next: &str, origin: Option<&str>) -> Response {
    diagnose(&error);
    match error {
        PgTransactionError::Business(e) => {
            if e.code == "INVALID_PRODUCT_WORKSPACE" {
                return launch_error(StatusCode::BAD_REQUEST, &e.code, &e.message);
            }
            let status = launch_status(e.kind);
            if html && e.code == "WORK_CONTEXT_CHANGED" {
                if let Some(origin) = origin {
                    if let Some(target) = launch_reentry_target(next) {
                        return launch_redirect(&format!("{origin}{}", launch_query("/choose-work-role", company, &target, true)));
                    }
                }
                return launch_error(status, &e.code, &e.message);
            }
            if html && matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
                if let Some(origin) = origin {
                    if let Some(target) = launch_reentry_target(next) {
                        return launch_redirect(&format!("{origin}{}", launch_query("/choose-work-role", company, &target, true)));
                    }
                }
            }
            launch_error(status, &e.code, &e.message)
        }
        PgTransactionError::Persistence(_) => launch_error(StatusCode::INTERNAL_SERVER_ERROR, "WORK_ROLE_UNAVAILABLE", "The work role selection is unavailable."),
    }
}
async fn launch_execute<C: Clock + Send + Sync + 'static>(
    s: &Arc<RoleState<C>>,
    headers: &HeaderMap,
    company: &CompanyId,
    next: &str,
    action: WorkRoleAction,
    mutation: bool,
    check_origin: bool,
) -> (Option<String>, Result<native_work_roles::NativeWorkRoleState, PgTransactionError<BusinessError>>) {
    let host = match unique_request_header(headers, "host") {
        Ok(Some(host)) => host.to_owned(),
        Ok(None) => return (None, Err(missing().into())),
        Err(error) => return (None, Err(error.into())),
    };
    let inbound = match parse_inbound_account_request(&s.policy, headers) {
        Ok(inbound) => inbound,
        Err(error) => return (None, Err(error.into())),
    };
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return (None, Err(missing().into()));
    }
    let expected = inbound.expected_origin().to_owned();
    if check_origin {
        let origin = match unique_request_header(headers, "origin") {
            Ok(origin) => origin,
            Err(error) => return (Some(expected), Err(error.into())),
        };
        let ok = if mutation {
            origin == Some(expected.as_str())
        } else {
            origin.is_none() || origin == Some(expected.as_str())
        };
        if !ok {
            diagnose_origin(origin);
            return (Some(expected), Err(BusinessError::new(FailureKind::Forbidden, "ORIGIN_FORBIDDEN", "Use the application origin.").into()));
        }
    }
    let binding = match s.registry.expected_for_audience(inbound.audience()) {
        Ok(binding) => binding,
        Err(error) => return (Some(expected), Err(error.into())),
    };
    if launch_slug(next).as_deref() != Some(binding.slug.as_str()) {
        return (Some(expected), Err(BusinessError::new(FailureKind::InvalidInput, "INVALID_PRODUCT_WORKSPACE", "Select a valid product workspace.").into()));
    }
    let target = match s.targets.get(&(host.clone(), binding.slug.clone())) {
        Some(target) => target,
        None => return (Some(expected), Err(missing().into())),
    };
    let (branch_slug, department_slug) = match launch_scope(next) {
        Some(slugs) => slugs,
        None => {
            return (
                Some(expected),
                Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "INVALID_PRODUCT_WORKSPACE",
                    "Select a valid product workspace.",
                )
                .into()),
            )
        }
    };
    let state = native_work_roles::execute(
        &target.inspector,
        &host,
        inbound.into_proof(),
        HoldingWorkspaceRequest {
            company_id: company.clone(),
            branch_slug,
            department_slug,
            expected: None,
            mutation,
        },
        s.clock.clone(),
        action,
    )
    .await;
    (Some(expected), state)
}
async fn launch_get<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    let headers = parts.headers;
    let Some((company, next)) = launch_input(parts.uri.query()) else {
        return launch_error(StatusCode::BAD_REQUEST, "INVALID_PRODUCT_WORKSPACE", "Select a valid product workspace.");
    };
    let html = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/html"));
    let (origin, result) = launch_execute(&s, &headers, &company, &next, WorkRoleAction::Initialize, false, true).await;
    match result {
        Ok(state) => {
            let selected = state.valid
                && state.selection.as_ref().is_some_and(|sel| {
                    state
                        .options
                        .iter()
                        .any(|option| Some(option.id.as_str()) == sel.assignment_id.as_deref() && sel.assignment_version == Some(option.version))
                });
            if selected {
                let Some(origin) = origin else {
                    return launch_error(StatusCode::INTERNAL_SERVER_ERROR, "WORK_ROLE_UNAVAILABLE", "The work role selection is unavailable.");
                };
                let mut response = launch_redirect(&format!("{origin}{next}"));
                match selection_cookie(&format!("erpx_company_{}", state.holding_id), &state.company_id, 31_536_000) {
                    Ok(cookie) => {
                        response.headers_mut().append(header::SET_COOKIE, cookie);
                        response
                    }
                    Err(error) => launch_error(StatusCode::UNPROCESSABLE_ENTITY, &error.code, &error.message),
                }
            } else if state.options.is_empty() {
                launch_fail(
                    BusinessError::new(FailureKind::Forbidden, "PRODUCT_ROLE_REQUIRED", "None of your current roles can open this product page in this workspace.").into(),
                    html,
                    company.as_str(),
                    &next,
                    origin.as_deref(),
                )
            } else if let Some(origin) = origin {
                launch_redirect(&format!("{origin}{}", launch_query("/choose-work-role", company.as_str(), &next, false)))
            } else {
                launch_error(StatusCode::INTERNAL_SERVER_ERROR, "WORK_ROLE_UNAVAILABLE", "The work role selection is unavailable.")
            }
        }
        Err(error) => {
            let error = match error {
                PgTransactionError::Business(e) if e.code == "WORKSPACE_UNAVAILABLE" => BusinessError::new(FailureKind::Forbidden, "PRODUCT_ROLE_REQUIRED", "None of your current roles can open this product page in this workspace.").into(),
                other => other,
            };
            launch_fail(error, html, company.as_str(), &next, origin.as_deref())
        }
    }
}
struct LaunchForm {
    company: String,
    next: String,
    assignment: String,
    version: i64,
    revision: i64,
}
fn launch_form(bytes: &[u8]) -> Result<LaunchForm, BusinessError> {
    let invalid = || BusinessError::invalid("VALIDATION_FAILED", "Invalid input.");
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(bytes) {
        if fields.insert(key.into_owned(), value.into_owned()).is_some() {
            return Err(BusinessError::invalid("INVALID_FORM", "Submit one work role choice."));
        }
    }
    if fields.keys().any(|k| !matches!(k.as_str(), "companyId" | "next" | "assignmentId" | "assignmentVersion" | "revision")) {
        return Err(invalid());
    }
    let company = fields.remove("companyId").filter(|v| !v.is_empty() && v.len() <= 128).ok_or_else(invalid)?;
    let next = fields.remove("next").filter(|v| !v.is_empty()).ok_or_else(invalid)?;
    let assignment = fields.remove("assignmentId").filter(|v| !v.is_empty() && v.len() <= 128).ok_or_else(invalid)?;
    let version = fields
        .remove("assignmentVersion")
        .ok_or_else(invalid)?
        .parse::<i64>()
        .ok()
        .filter(|n| (1..=9_007_199_254_740_991).contains(n))
        .ok_or_else(invalid)?;
    let revision = fields
        .remove("revision")
        .ok_or_else(invalid)?
        .parse::<i64>()
        .ok()
        .filter(|n| (0..9_007_199_254_740_991).contains(n))
        .ok_or_else(invalid)?;
    Ok(LaunchForm { company, next, assignment, version, revision })
}
async fn launch_post<C: Clock + Send + Sync + 'static>(
    State(s): State<Arc<RoleState<C>>>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let headers = parts.headers;
    let inbound = match parse_inbound_account_request(&s.policy, &headers) {
        Ok(inbound) => inbound,
        Err(error) => return launch_error(launch_status(error.kind), &error.code, &error.message),
    };
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return launch_error(StatusCode::NOT_FOUND, "NOT_FOUND", "Not found.");
    }
    let expected = inbound.expected_origin().to_owned();
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let null_nav = origin == "null"
        && headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) == Some("same-origin")
        && headers.get("sec-fetch-mode").and_then(|v| v.to_str().ok()) == Some("navigate")
        && headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()) == Some("document");
    if origin != expected && !null_nav {
        diagnose_origin((!origin.is_empty()).then_some(origin));
        return launch_error(StatusCode::FORBIDDEN, "ORIGIN_FORBIDDEN", "Choose a work role from this product.");
    }
    let form_ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/x-www-form-urlencoded"));
    if !form_ct {
        return launch_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "FORM_REQUIRED", "Submit the work role form.");
    }
    let bytes = match to_bytes(body, 8192).await {
        Ok(bytes) => bytes,
        Err(_) => return launch_error(StatusCode::PAYLOAD_TOO_LARGE, "REQUEST_TOO_LARGE", "The work role request is too large."),
    };
    let form = match launch_form(&bytes) {
        Ok(form) => form,
        Err(error) => return launch_error(launch_status(error.kind), &error.code, &error.message),
    };
    let (company, next) = match (CompanyId::new(form.company.as_str()).ok(), launch_target(&form.next)) {
        (Some(company), Some(next)) => (company, next),
        _ => return launch_error(StatusCode::BAD_REQUEST, "INVALID_PRODUCT_WORKSPACE", "Select a valid product workspace."),
    };
    let assignment = match AssignmentId::new(form.assignment.as_str()) {
        Ok(assignment) => assignment,
        Err(error) => return launch_error(launch_status(error.kind), &error.code, &error.message),
    };
    let action = WorkRoleAction::Select {
        assignment,
        expected_version: Some(form.version),
        revision: form.revision,
        remember: true,
    };
    let (origin, result) = match launch_execute(&s, &headers, &company, &next, WorkRoleAction::Inspect, false, false).await {
        (origin, Ok(state)) if launch_assignment_granted(&state, company.as_str(), form.assignment.as_str(), form.version, s.clock.now().get()) => {
            launch_execute(&s, &headers, &company, &next, action, true, false).await
        }
        (origin, Ok(_)) => (origin, Err(BusinessError::new(FailureKind::Forbidden, "ASSIGNMENT_UNAVAILABLE", "Choose one of your active assignments.").into())),
        (origin, Err(error)) => (origin, Err(error)),
    };
    match result {
        Ok(_) => match origin {
            Some(origin) => launch_redirect(&format!("{origin}{}", launch_query("/launch", company.as_str(), &next, false))),
            None => launch_error(StatusCode::INTERNAL_SERVER_ERROR, "WORK_ROLE_UNAVAILABLE", "The work role selection is unavailable."),
        },
        Err(error) => {
            let status = match &error {
                PgTransactionError::Business(e) => launch_status(e.kind),
                PgTransactionError::Persistence(_) => StatusCode::INTERNAL_SERVER_ERROR,
            };
            if matches!(status, StatusCode::FORBIDDEN | StatusCode::CONFLICT) {
                if let Some(origin) = &origin {
                    let target = launch_reentry_target(&next);
                    if let Some(target) = target {
                        return launch_redirect(&format!("{origin}{}", launch_query("/choose-work-role", company.as_str(), &target, true)));
                    }
                }
            }
            launch_fail(error, false, company.as_str(), &next, origin.as_deref())
        }
    }
}
fn secured(mut response: Response) -> Response {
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
fn conflict_response(section: Option<String>, revision: u64) -> Response {
    secured((
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "data": {"sectionId": section, "revision": revision},
            "error": {"code": "WORKSPACE_PREFERENCE_CHANGED", "message": "Review your current workspace preference."},
        })),
    )
        .into_response())
}
fn respond<T: serde::Serialize>(result: Result<T, PgTransactionError<BusinessError>>) -> Response {
    if let Err(error) = &result {
        diagnose(error);
    }
    secured(match result{
  Ok(data)=>Json(serde_json::json!({"data":data})).into_response(),
  Err(PgTransactionError::Business(e))=>{let status=match e.kind{FailureKind::InvalidInput=>StatusCode::UNPROCESSABLE_ENTITY,FailureKind::Unauthenticated=>StatusCode::UNAUTHORIZED,FailureKind::Forbidden=>StatusCode::FORBIDDEN,FailureKind::NotFound=>StatusCode::NOT_FOUND,FailureKind::Conflict=>StatusCode::CONFLICT,FailureKind::Unavailable=>StatusCode::SERVICE_UNAVAILABLE};(status,Json(serde_json::json!({"error":{"code":e.code,"message":e.message}}))).into_response()},
  Err(PgTransactionError::Persistence(_))=>(StatusCode::INTERNAL_SERVER_ERROR,Json(serde_json::json!({"error":{"code":"WORK_ROLE_UNAVAILABLE","message":"The work role selection is unavailable."}}))).into_response()
 })
}
#[cfg(test)]
mod tests {
    use super::{
        CompanyId, HeaderMap, HeaderValue, section_body, section_granted, section_scope,
        section_shape, workspace_company,
    };
    use super::native_work_roles::{
        NativeIamPresentation, NativeSection, NativeWorkPresentation, NativeWorkRoleOption,
        NativeWorkRoleState,
    };
    use erpx_identity_access_server::public::account_work_roles::AccountWorkSelection;
    use erpx_identity_access_server::public::{
        HoldingOrigin,
        account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry},
    };
    use erpx_platform_shared_server::public::{HoldingId, TimestampMillis};
    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_str(value).expect("valid header value"));
        }
        headers
    }
    fn resolved(
        held: Option<CompanyId>,
        pairs: &[(&'static str, &str)],
        holding_id: &str,
    ) -> Option<String> {
        workspace_company(held, &headers(pairs), holding_id)
            .unwrap()
            .map(|c| c.as_str().to_owned())
    }
    #[test]
    fn section_body_reads_the_client_cas_shape() {
        let raw = serde_json::json!({"sectionId": "finance", "expectedRevision": 3});
        assert_eq!(section_body(&raw).unwrap(), (Some("finance".to_owned()), 3));
        let raw = serde_json::json!({"sectionId": null, "expectedRevision": 4});
        assert_eq!(section_body(&raw).unwrap(), (None, 4));
    }
    #[test]
    fn section_body_rejects_bad_shapes() {
        for raw in [
            serde_json::json!({"sectionId": "finance"}),
            serde_json::json!({"sectionId": 3, "expectedRevision": 3}),
            serde_json::json!({"sectionId": "", "expectedRevision": 3}),
            serde_json::json!({"sectionId": "finance", "expectedRevision": -1}),
            serde_json::json!({"sectionId": "finance", "expectedRevision": 1.5}),
        ] {
            assert!(section_body(&raw).is_err());
        }
    }
    #[test]
    fn legacy_bodies_never_take_the_section_branch() {
        assert!(!section_shape(&serde_json::json!({"base": "/holdings/acme"})));
        assert!(!section_shape(
            &serde_json::json!({"base": "/holdings/acme", "companyId": "company"})
        ));
        assert!(!section_shape(&serde_json::json!({"path": "/holdings/acme/home"})));
        assert!(section_shape(
            &serde_json::json!({"sectionId": "finance", "expectedRevision": 3})
        ));
    }
    #[test]
    fn cookie_only_resolves_the_cookie_company() {
        assert_eq!(
            resolved(
                None,
                &[("cookie", "other=1; erpx_company_h001=co-cookie; theme=dark")],
                "h001",
            ),
            Some("co-cookie".to_owned())
        );
        assert_eq!(resolved(None, &[], "h001"), None);
    }
    #[test]
    fn requested_company_beats_cookie() {
        assert_eq!(
            resolved(
                None,
                &[
                    ("x-erpx-requested-company", "co-requested"),
                    ("cookie", "erpx_company_h001=co-cookie"),
                ],
                "h001",
            ),
            Some("co-requested".to_owned())
        );
    }
    #[test]
    fn invalid_requested_never_falls_back_to_cookie() {
        let long = "x".repeat(201);
        for requested in ["", long.as_str()] {
            assert!(workspace_company(
                None,
                &headers(&[
                    ("x-erpx-requested-company", requested),
                    ("cookie", "erpx_company_h001=co-cookie"),
                ]),
                "h001",
            )
            .is_err());
        }
    }
    #[test]
    fn held_company_beats_requested_and_cookie() {
        assert_eq!(
            resolved(
                Some(CompanyId::new("co-held").unwrap()),
                &[
                    ("x-erpx-requested-company", "co-requested"),
                    ("cookie", "erpx_company_h001=co-cookie"),
                ],
                "h001",
            ),
            Some("co-held".to_owned())
        );
    }
    #[test]
    fn invalid_or_foreign_cookie_resolves_none() {
        let long = format!("erpx_company_h001={}", "x".repeat(129));
        for cookie in [
            "erpx_company_h001=",
            long.as_str(),
            "erpx_company_h002=co-cookie",
            "erpx_company_h0010=co-cookie",
        ] {
            assert_eq!(resolved(None, &[("cookie", cookie)], "h001"), None);
        }
    }
    #[test]
    fn cookie_matches_the_exact_holding_among_many() {
        let pairs = [("cookie", "erpx_company_h001=co-one; erpx_company_h002=co-two")];
        assert_eq!(resolved(None, &pairs, "h001"), Some("co-one".to_owned()));
        assert_eq!(resolved(None, &pairs, "h002"), Some("co-two".to_owned()));
        assert_eq!(resolved(None, &pairs, "h003"), None);
    }
    #[test]
    fn launch_target_accepts_holding_paths() {
        assert_eq!(super::launch_target("/holdings/acme/home"), Some("/holdings/acme/home".to_owned()));
        assert_eq!(
            super::launch_target("/holdings/acme/branches/main/sales?x=1#top"),
            Some("/holdings/acme/branches/main/sales?x=1#top".to_owned())
        );
    }
    #[test]
    fn launch_target_rejects_open_redirects() {
        for value in [
            "https://evil.example/x",
            "//evil.example/x",
            "/%2f%2fevil.example",
            "/%5cevil",
            "/platform/acme/home",
            "/holdings/",
            "/holdings//x",
            "/",
            "/a b",
            "/holdings/acme/%zz",
            "holdings/acme/home",
        ] {
            assert_eq!(super::launch_target(value), None, "{value}");
        }
    }
    #[test]
    fn launch_chooser_encodes_query() {
        assert_eq!(
            super::launch_query("/choose-work-role", "co1", "/holdings/acme/home?x=1&y=2", true),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome%3Fx%3D1%26y%3D2&notice=access-changed"
        );
    }
    #[test]
    fn launch_reentry_preserves_valid_next() {
        assert_eq!(
            super::launch_reentry_target("/holdings/acme/home"),
            Some("/holdings/acme/home".to_owned())
        );
        assert_eq!(
            super::launch_reentry_target("/holdings/acme/branches/main/home"),
            Some("/holdings/acme/branches/main/home".to_owned())
        );
        assert_eq!(
            super::launch_reentry_target("/holdings/acme/branches/main/departments/eng/home?x=1"),
            Some("/holdings/acme/branches/main/departments/eng/home?x=1".to_owned())
        );
    }
    #[test]
    fn launch_reentry_drops_malformed_branch_to_holding_home() {
        for value in [
            "/holdings/acme/branches/main%2Fevil/home",
            "/holdings/acme/branches/main%5Cevil/home",
            "/holdings/acme/branches/%zz/home",
            "/holdings/acme/branches",
            "/holdings/acme/branches/main/departments",
        ] {
            assert_eq!(
                super::launch_reentry_target(value),
                Some("/holdings/acme/home".to_owned()),
                "{value}"
            );
        }
    }
    #[test]
    fn launch_reentry_rejects_forged_and_loop_nexts() {
        for value in [
            "https://evil.example/holdings/acme/home",
            "//evil.example/holdings/acme/home",
            "/%2f%2fevil.example",
            "/holdings/",
            "/holdings/main%2Fevil/home",
            "/holdings/../home",
            "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
        ] {
            assert_eq!(super::launch_reentry_target(value), None, "{value}");
        }
        for value in [
            "/holdings/acme/launch",
            "/holdings/acme/choose-work-role",
            "/holdings/acme/branches/launch/home",
        ] {
            assert_eq!(
                super::launch_reentry_target(value),
                Some("/holdings/acme/home".to_owned()),
                "{value}"
            );
        }
    }
    #[test]
    fn launch_stale_context_html_reenters_chooser_safely_and_api_keeps_409() {
        let stale = || {
            super::PgTransactionError::Business(super::BusinessError::new(
                super::FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            ))
        };
        let location = |response: &super::Response| {
            response
                .headers()
                .get(axum::http::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        let html = super::launch_fail(
            stale(),
            true,
            "co1",
            "/holdings/acme/branches/main/home",
            Some("https://acme.example"),
        );
        assert_eq!(html.status(), axum::http::StatusCode::SEE_OTHER);
        assert_eq!(
            location(&html).as_deref(),
            Some("https://acme.example/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fhome&notice=access-changed")
        );
        let malformed = super::launch_fail(
            stale(),
            true,
            "co1",
            "/holdings/acme/branches/main%2Fevil/home",
            Some("https://acme.example"),
        );
        assert_eq!(malformed.status(), axum::http::StatusCode::SEE_OTHER);
        assert_eq!(
            location(&malformed).as_deref(),
            Some("https://acme.example/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome&notice=access-changed")
        );
        let looped = super::launch_fail(
            stale(),
            true,
            "co1",
            "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
            Some("https://acme.example"),
        );
        assert_eq!(looped.status(), axum::http::StatusCode::CONFLICT);
        assert_eq!(location(&looped), None);
        let api = super::launch_fail(
            stale(),
            false,
            "co1",
            "/holdings/acme/branches/main/home",
            Some("https://acme.example"),
        );
        assert_eq!(api.status(), axum::http::StatusCode::CONFLICT);
        assert_eq!(location(&api), None);
    }
    struct FixedClock;
    impl super::Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_700_000_000_000)
        }
    }
    struct NoScopes;
    impl super::BusinessScopeSlugs for NoScopes {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), super::BusinessError> {
            Ok((None, None))
        }
    }
    fn launch_router() -> axum::Router {
        test_router(true, false)
    }
    fn test_router(assignment_selection: bool, company_selection: bool) -> axum::Router {
        let policy = super::Arc::new(super::AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        });
        let registry = super::Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".into(),
                    write_binding: "HOLDING_H001_DB".into(),
                    read_binding: "HOLDING_H001_READ_DB".into(),
                    files_binding: "HOLDING_H001_FILES".into(),
                }],
            )
            .unwrap(),
        );
        super::native_work_roles_router_with_selection(
            policy,
            registry,
            super::Arc::new(NoScopes),
            super::Arc::new(FixedClock),
            Vec::new(),
            assignment_selection,
            company_selection,
        )
        .unwrap()
    }
    #[tokio::test]
    async fn launch_http_malformed_next_falls_back_on_trusted_origin() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;
        let router = launch_router();
        let get = |uri: &'static str| {
            Request::builder()
                .method("GET")
                .uri(uri)
                .header("host", "acme.example.test")
                .header("accept", "text/html")
                .body(Body::empty())
                .unwrap()
        };
        let response = router
            .clone()
            .oneshot(get("/launch?companyId=co1&next=%2Fholdings%2Facme%2Fbranches"))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::SEE_OTHER);
        let location = response
            .headers()
            .get(axum::http::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        assert_eq!(
            location.as_deref(),
            Some("https://acme.example.test/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome&notice=access-changed")
        );
        let response = router
            .oneshot(get("/launch?companyId=co1&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fhome"))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
        assert!(response.headers().get(axum::http::header::LOCATION).is_none());
    }
    struct LaneProbe;

    impl erpx_identity_access_server::public::native_lane_44::NativeRouteBackend for LaneProbe {
        fn execute<'a>(
            &'a self,
            request: erpx_identity_access_server::public::native_lane_44::RouteRequest<'a>,
        ) -> erpx_identity_access_server::public::native_lane_44::RouteFuture<'a, erpx_identity_access_server::public::native_lane_44::RouteReply> {
            Box::pin(async move {
                Ok(erpx_identity_access_server::public::native_lane_44::RouteReply::data(
                    serde_json::json!({
                        "family": format!("{:?}", request.family),
                        "method": format!("{:?}", request.method),
                    }),
                ))
            })
        }
    }
    fn lane44_router(browser_selection: bool) -> axum::Router {
        erpx_identity_access_server::public::native_lane_44::router_for_holdings_with_browser_selection(
            vec![(
                erpx_identity_access_server::public::native_lane_44::LaneTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                },
                super::Arc::new(LaneProbe)
                    as super::Arc<
                        dyn erpx_identity_access_server::public::native_lane_44::NativeRouteBackend,
                    >,
            )],
            browser_selection,
        )
        .unwrap()
    }
    #[tokio::test]
    async fn selection_and_lane44_routers_merge_without_duplicate_assignment_route() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;
        let send = |method: &'static str, uri: &'static str, body: &'static str| {
            Request::builder()
                .method(method)
                .uri(uri)
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .body(Body::from(body.to_owned()))
                .unwrap()
        };
        let payload = |bytes: axum::body::Bytes| {
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()
        };
        let router = test_router(true, true).merge(lane44_router(false));
        let response = router
            .clone()
            .oneshot(send("GET", "/api/v1/holdings/acme/assignments/active", ""))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
        let body = payload(axum::body::to_bytes(response.into_body(), 65536).await.unwrap());
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let response = router
            .clone()
            .oneshot(send("POST", "/api/v1/holdings/acme/assignments/active", "{}"))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
        let body = payload(axum::body::to_bytes(response.into_body(), 65536).await.unwrap());
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let response = router
            .clone()
            .oneshot(send("GET", "/api/v1/holdings/acme/iam/overview", ""))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = payload(axum::body::to_bytes(response.into_body(), 65536).await.unwrap());
        assert_eq!(body["data"]["family"], "Iam");
        let router = test_router(false, false).merge(lane44_router(true));
        let response = router
            .oneshot(send("GET", "/api/v1/holdings/acme/assignments/active", ""))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = payload(axum::body::to_bytes(response.into_body(), 65536).await.unwrap());
        assert_eq!(body["data"]["family"], "AssignmentsActive");
        assert_eq!(body["data"]["method"], "Get");
    }
    #[test]
    fn launch_form_reads_the_triple() {
        let form = super::launch_form(b"companyId=co1&next=%2Fholdings%2Facme%2Fhome&assignmentId=a1&assignmentVersion=3&revision=2").unwrap();
        assert_eq!((form.company.as_str(), form.assignment.as_str(), form.version, form.revision), ("co1", "a1", 3, 2));
    }
    #[test]
    fn launch_form_rejects_bad_shapes() {
        assert!(super::launch_form(b"companyId=co1&companyId=co2&next=%2Fholdings%2Facme%2Fhome&assignmentId=a1&assignmentVersion=3&revision=2").is_err());
        assert!(super::launch_form(b"companyId=co1&next=%2Fholdings%2Facme%2Fhome&assignmentId=a1&assignmentVersion=3&revision=2&admin=1").is_err());
        assert!(super::launch_form(b"companyId=co1&next=%2Fholdings%2Facme%2Fhome&assignmentId=a1&assignmentVersion=0&revision=2").is_err());
        assert!(super::launch_form(b"companyId=co1&next=%2Fholdings%2Facme%2Fhome&assignmentId=a1&assignmentVersion=3").is_err());
    }
    #[test]
    fn active_selection_forwards_assignment_version() {
        let raw = serde_json::json!({"assignmentId": "a1", "assignmentVersion": 3, "revision": 2});
        let Ok(super::WorkRoleAction::Select { assignment, expected_version, revision, remember }) =
            super::select_action(&raw, super::RoleResponse::SelectedAssignment)
        else {
            panic!("active selection must parse as select");
        };
        assert_eq!(assignment.as_str(), "a1");
        assert_eq!(expected_version, Some(3));
        assert_eq!(revision, 2);
        assert!(remember);
        for raw in [
            serde_json::json!({"assignmentId": "a1", "assignmentVersion": 0, "revision": 2}),
            serde_json::json!({"assignmentId": "a1", "assignmentVersion": -1, "revision": 2}),
            serde_json::json!({"assignmentId": "a1", "assignmentVersion": "3", "revision": 2}),
        ] {
            assert!(super::select_action(&raw, super::RoleResponse::SelectedAssignment).is_err());
        }
        let raw = serde_json::json!({"assignmentId": "a1", "revision": 2, "remember": false});
        let Ok(super::WorkRoleAction::Select { expected_version, remember, .. }) =
            super::select_action(&raw, super::RoleResponse::SelectedAssignment)
        else {
            panic!("versionless active selection must stay compatible");
        };
        assert_eq!(expected_version, None);
        assert!(!remember);
        let raw = serde_json::json!({"action": "initialize"});
        assert!(matches!(
            super::select_action(&raw, super::RoleResponse::Internal),
            Ok(super::WorkRoleAction::Initialize)
        ));
        assert!(super::select_action(&raw, super::RoleResponse::SelectedAssignment).is_err());
    }
    #[test]
    fn launch_scope_reads_trusted_next_lineage() {
        assert_eq!(super::launch_scope("/holdings/acme/home"), Some((None, None)));
        assert_eq!(
            super::launch_scope("/holdings/acme/branches/main/home"),
            Some((Some("main".to_owned()), None))
        );
        assert_eq!(
            super::launch_scope("/holdings/acme/departments/eng/home"),
            Some((None, Some("eng".to_owned())))
        );
        assert_eq!(
            super::launch_scope("/holdings/acme/branches/main/departments/eng/home?x=1"),
            Some((Some("main".to_owned()), Some("eng".to_owned())))
        );
        assert_eq!(
            super::launch_scope("/holdings/acme/administration/technology/organization/branch"),
            Some((None, None))
        );
        assert_eq!(super::launch_scope("/holdings/acme/branches"), None);
        assert_eq!(super::launch_scope("/holdings/acme/branches/main/departments"), None);
        assert_eq!(super::launch_scope("/holdings/acme/branches/main%2Fevil/home"), None);
        assert_eq!(super::launch_scope("/holdings/acme/branches/main%5Cevil/home"), None);
        assert_eq!(super::launch_scope("/holdings/acme/branches/%zz/home"), None);
        assert_eq!(super::launch_scope("/holdings/acme/home/%2"), None);
    }
    #[test]
    fn launch_assignment_granted_requires_trusted_lineage() {
        let branch_state = role_state(
            "co-a",
            Some("b-1"),
            None,
            vec![
                role_option("a-1", 3, "co-a", "branch", Some("b-1"), &["finance"]),
                role_option("a-2", 1, "co-a", "branch", Some("b-2"), &["finance"]),
                role_option("a-3", 1, "co-b", "holding", None, &["finance"]),
            ],
            None,
            false,
            &[],
        );
        assert!(super::launch_assignment_granted(&branch_state, "co-a", "a-1", 3, 100));
        assert!(!super::launch_assignment_granted(&branch_state, "co-a", "a-2", 1, 100));
        assert!(!super::launch_assignment_granted(&branch_state, "co-a", "a-3", 1, 100));
        assert!(!super::launch_assignment_granted(&branch_state, "co-a", "a-1", 2, 100));
        assert!(!super::launch_assignment_granted(&branch_state, "co-a", "a-1", 3, 9_999_999));
        let holding_state = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            None,
            false,
            &[],
        );
        assert!(super::launch_assignment_granted(&holding_state, "co-a", "a-1", 3, 100));
    }
    fn role_option(
        id: &str,
        version: i64,
        company: &str,
        scope_kind: &'static str,
        scope_node_id: Option<&str>,
        modules: &[&str],
    ) -> NativeWorkRoleOption {
        NativeWorkRoleOption {
            id: id.to_owned(),
            version,
            role: "role".to_owned(),
            company_id: company.to_owned(),
            branch_id: None,
            modules: modules.iter().map(|module| (*module).to_owned()).collect(),
            scope_kind,
            scope_node_id: scope_node_id.map(str::to_owned),
            label: id.to_owned(),
            valid_until: 9_999_999,
            branch_slug: None,
            department_slug: None,
        }
    }
    fn role_selection(id: &str, version: i64) -> AccountWorkSelection {
        AccountWorkSelection {
            assignment_id: Some(id.to_owned()),
            assignment_version: Some(version),
            revision: 7,
            expires_at: 9_999_999,
        }
    }
    fn role_state(
        company: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        options: Vec<NativeWorkRoleOption>,
        selection: Option<AccountWorkSelection>,
        valid: bool,
        sections: &[&str],
    ) -> NativeWorkRoleState {
        NativeWorkRoleState {
            holding_name: "Acme".to_owned(),
            holding_id: "h001".to_owned(),
            company_id: company.to_owned(),
            user_id: "u-1".to_owned(),
            session_id: "s-1".to_owned(),
            expires_at: 9_999_999,
            company_name: company.to_owned(),
            company_slug: company.to_owned(),
            branch_name: None,
            department_name: None,
            workspaces: Vec::new(),
            context: Some(NativeWorkPresentation {
                iam: NativeIamPresentation {
                    role_revision: 1,
                    identity_version: 1,
                    permissions: Vec::new(),
                    grantable_permissions: Vec::new(),
                    principal_id: "principal-1".to_owned(),
                    person_id: None,
                    person_user_ids: Vec::new(),
                    hr_appointment_version: None,
                    emergency_until: None,
                    fresh_until: None,
                },
                modules: sections.iter().map(|section| (*section).to_owned()).collect(),
                sections: sections
                    .iter()
                    .map(|section| NativeSection {
                        id: (*section).to_owned(),
                        label: (*section).to_owned(),
                    })
                    .collect(),
                beta: false,
                expires_at: 9_999_999,
            }),
            options,
            selection,
            valid,
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            branch_slug: None,
            department_slug: None,
        }
    }
    #[test]
    fn granted_section_requires_live_selected_role_in_the_company() {
        let state = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance", "records"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance", "records"],
        );
        assert!(section_granted(&state, "co-a", "finance", 100));
        assert!(!section_granted(&state, "co-b", "finance", 100));
        assert!(!section_granted(&state, "co-a", "payroll", 100));
    }
    #[test]
    fn revoked_or_stale_section_is_not_granted() {
        let revoked = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            Some(role_selection("a-1", 3)),
            true,
            &["records"],
        );
        assert!(!section_granted(&revoked, "co-a", "finance", 100));
        let module_revoked = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["records"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance"],
        );
        assert!(!section_granted(&module_revoked, "co-a", "finance", 100));
        let stale = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            Some(role_selection("a-1", 2)),
            true,
            &["finance"],
        );
        assert!(!section_granted(&stale, "co-a", "finance", 100));
        let invalid = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            Some(role_selection("a-1", 3)),
            false,
            &["finance"],
        );
        assert!(!section_granted(&invalid, "co-a", "finance", 100));
        let unselected = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            None,
            true,
            &["finance"],
        );
        assert!(!section_granted(&unselected, "co-a", "finance", 100));
    }
    #[test]
    fn granted_section_requires_the_assignment_lineage() {
        let matching = role_state(
            "co-a",
            Some("b-1"),
            None,
            vec![role_option("a-1", 3, "co-a", "branch", Some("b-1"), &["finance"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance"],
        );
        assert!(section_granted(&matching, "co-a", "finance", 100));
        let other_branch = role_state(
            "co-a",
            Some("b-2"),
            None,
            vec![role_option("a-1", 3, "co-a", "branch", Some("b-1"), &["finance"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance"],
        );
        assert!(!section_granted(&other_branch, "co-a", "finance", 100));
        let other_department = role_state(
            "co-a",
            None,
            Some("d-1"),
            vec![role_option("a-1", 3, "co-a", "department", Some("d-2"), &["finance"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance"],
        );
        assert!(!section_granted(&other_department, "co-a", "finance", 100));
        let foreign = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-b", "holding", None, &["finance"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance"],
        );
        assert!(!section_granted(&foreign, "co-a", "finance", 100));
    }
    #[test]
    fn section_scope_prefers_complete_captured_context() {
        let scope = section_scope(
            &headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment", "as-a"),
                ("x-erpx-context-assignment-version", "3"),
                ("cookie", "erpx_company_h001=co-cookie"),
            ]),
            "h001",
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            scope.company.as_ref().map(|company| company.as_str()),
            Some("co-a")
        );
        assert_eq!(
            scope.captured_company.as_ref().map(|company| company.as_str()),
            Some("co-a")
        );
        let expected = scope.expected.expect("complete captured context");
        assert_eq!((expected.revision, expected.assignment_version), (7, 3));
        assert_eq!(expected.assignment_id.as_str(), "as-a");
    }
    #[test]
    fn section_scope_rejects_partial_or_stale_captured_context() {
        let cases = [
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("cookie", "erpx_company_h001=co-cookie"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "seven"),
                ("x-erpx-context-assignment", "as-a"),
                ("x-erpx-context-assignment-version", "3"),
            ]),
            headers(&[
                ("x-erpx-context-company", "co-a"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment", "as-a"),
            ]),
        ];
        for case in &cases {
            let Err(error) = section_scope(case, "h001", None, None) else {
                panic!("partial captured context must not fall back");
            };
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        }
    }
    #[test]
    fn section_scope_without_captured_context_uses_requested_then_cookie() {
        let requested = section_scope(
            &headers(&[
                ("x-erpx-requested-company", "co-requested"),
                ("cookie", "erpx_company_h001=co-cookie"),
            ]),
            "h001",
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            requested.company.as_ref().map(|company| company.as_str()),
            Some("co-requested")
        );
        assert!(requested.expected.is_none());
        let cookie = section_scope(
            &headers(&[("cookie", "erpx_company_h001=co-cookie")]),
            "h001",
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            cookie.company.as_ref().map(|company| company.as_str()),
            Some("co-cookie")
        );
        let bare = section_scope(
            &headers(&[]),
            "h001",
            Some("b-1".to_owned()),
            Some("d-1".to_owned()),
        )
        .unwrap();
        assert!(bare.company.is_none());
        assert_eq!(bare.branch_slug.as_deref(), Some("b-1"));
        assert_eq!(bare.department_slug.as_deref(), Some("d-1"));
    }
    #[test]
    fn section_scope_invalid_requested_company_never_falls_back() {
        let Err(_error) = section_scope(
            &headers(&[
                ("x-erpx-requested-company", ""),
                ("cookie", "erpx_company_h001=co-cookie"),
            ]),
            "h001",
            None,
            None,
        ) else {
            panic!("invalid requested company must fail closed");
        };
    }
    #[test]
    fn expired_role_is_not_granted_at_expiry_boundary() {
        let fresh = || {
            role_state(
                "co-a",
                None,
                None,
                vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
                Some(role_selection("a-1", 3)),
                true,
                &["finance"],
            )
        };
        assert!(section_granted(&fresh(), "co-a", "finance", 100));
        assert!(!section_granted(&fresh(), "co-a", "finance", 9_999_999));
        let mut by_selection = fresh();
        by_selection
            .selection
            .as_mut()
            .expect("selection")
            .expires_at = 100;
        assert!(!section_granted(&by_selection, "co-a", "finance", 100));
        let mut by_option = fresh();
        by_option.options[0].valid_until = 100;
        assert!(!section_granted(&by_option, "co-a", "finance", 100));
        let mut by_context = fresh();
        by_context
            .context
            .as_mut()
            .expect("context")
            .expires_at = 100;
        assert!(!section_granted(&by_context, "co-a", "finance", 100));
        let mut by_session = fresh();
        by_session.expires_at = 100;
        assert!(!section_granted(&by_session, "co-a", "finance", 100));
    }
    #[test]
    fn active_assignments_keep_valid_save_and_hide_expired_selection() {
        let valid_state = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            Some(role_selection("a-1", 3)),
            true,
            &["finance"],
        );
        let Ok(value) = super::active_assignments(valid_state, "acme") else {
            panic!("valid personal save must render");
        };
        assert_eq!(value["valid"].as_bool(), Some(true));
        assert_eq!(value["assignmentId"].as_str(), Some("a-1"));
        assert_eq!(value["assignmentVersion"].as_i64(), Some(3));
        let mut expired = role_selection("a-1", 3);
        expired.expires_at = 100;
        let expired_state = role_state(
            "co-a",
            None,
            None,
            vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
            Some(expired),
            false,
            &["finance"],
        );
        let Ok(value) = super::active_assignments(expired_state, "acme") else {
            panic!("expired selection must render as invalid");
        };
        assert_eq!(value["valid"].as_bool(), Some(false));
        assert!(value["assignmentId"].is_null());
        assert!(value["assignmentVersion"].is_null());
        let foreign_state = role_state(
            "co-foreign",
            None,
            None,
            Vec::new(),
            Some(role_selection("a-1", 3)),
            false,
            &[],
        );
        let Ok(value) = super::active_assignments(foreign_state, "acme") else {
            panic!("invalid explicit company must render as invalid");
        };
        assert_eq!(value["valid"].as_bool(), Some(false));
        assert_eq!(value["companyId"].as_str(), Some("co-foreign"));
        assert!(value["assignmentId"].is_null());
        assert!(!section_granted(
            &role_state(
                "co-a",
                None,
                None,
                vec![role_option("a-1", 3, "co-a", "holding", None, &["finance"])],
                Some(role_selection("a-1", 3)),
                true,
                &["finance"],
            ),
            "co-foreign",
            "finance",
            100,
        ));
    }
    #[test]
    fn origin_reason_distinguishes_missing_trusted_origin() {
        assert_eq!(super::origin_reason(None), "missing_trusted_origin");
        assert_eq!(
            super::origin_reason(Some("https://evil.example")),
            "origin_mismatch"
        );
        super::diagnose_origin(None);
        super::diagnose_origin(Some("https://evil.example"));
    }
    #[test]
    fn masked_reason_distinguishes_storage() {
        let storage: super::PgTransactionError<super::BusinessError> =
            super::PgTransactionError::Persistence(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "TEST_STORAGE",
                ),
            );
        assert_eq!(super::masked_reason(&storage), Some("storage"));
        super::diagnose(&storage);
        let business = super::PgTransactionError::Business(super::missing());
        assert_eq!(super::masked_reason(&business), None);
        super::diagnose(&business);
    }
}
