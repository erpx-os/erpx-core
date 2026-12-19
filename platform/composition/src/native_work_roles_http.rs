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
        router.route(
            "/api/v1/holdings/{holding_slug}/assignments/active",
            get(read_active::<C>).post(select_active::<C>),
        )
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
    let selected = state.selection.as_ref().filter(|_| holding_slug != "oasis-demo" || state.valid);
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
    if unique_request_header(&headers, "origin")? != Some(inbound.expected_origin()) {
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
        return save_section(s, control, host, inbound.into_proof(), section, expected).await;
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
async fn save_section<C: Clock + Send + Sync + 'static>(
    s: Arc<RoleState<C>>,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    host: String,
    proof: DeviceProof,
    section: Option<String>,
    expected: u64,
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
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let proof = inbound.into_proof();
        let host = host.to_owned();
        let policy = s.policy.clone();
        let registry = s.registry.clone();
        let clock = s.clock.clone();
        PgUnitOfWork::new(target.control.clone())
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
                    Ok(serde_json::json!({
                        "sectionId": section,
                        "revision": revision,
                    }))
                })
            })
            .await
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
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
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
        if unique_request_header(&headers, "origin")? != Some(inbound.expected_origin()) {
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
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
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
        if unique_request_header(&headers, "origin")?
            .is_some_and(|v| v != inbound.expected_origin())
        {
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
        if matches!(response_kind, RoleResponse::SelectedAssignment) && slug != "oasis-demo" {
            return Ok(WorkRoleAction::Select {
                assignment: AssignmentId::new(assignment)?,
                expected_version: None,
                revision,
                remember: true,
            });
        }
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
    secured(match result{
  Ok(data)=>Json(serde_json::json!({"data":data})).into_response(),
  Err(PgTransactionError::Business(e))=>{let status=match e.kind{FailureKind::InvalidInput=>StatusCode::UNPROCESSABLE_ENTITY,FailureKind::Unauthenticated=>StatusCode::UNAUTHORIZED,FailureKind::Forbidden=>StatusCode::FORBIDDEN,FailureKind::NotFound=>StatusCode::NOT_FOUND,FailureKind::Conflict=>StatusCode::CONFLICT,FailureKind::Unavailable=>StatusCode::SERVICE_UNAVAILABLE};(status,Json(serde_json::json!({"error":{"code":e.code,"message":e.message}}))).into_response()},
  Err(PgTransactionError::Persistence(_))=>(StatusCode::INTERNAL_SERVER_ERROR,Json(serde_json::json!({"error":{"code":"WORK_ROLE_UNAVAILABLE","message":"The work role selection is unavailable."}}))).into_response()
 })
}
#[cfg(test)]
mod tests {
    use super::{CompanyId, HeaderMap, HeaderValue, section_body, section_shape, workspace_company};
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
}
