//! Production Pg-backed `PageLayouts*Authority` implementations for the
//! three retained page-layout routes (holdings work context, account
//! session, platform manage context).
//!
//! These mirror the retained TypeScript authority resolution in
//! `application/page-layouts.ts` exactly:
//!
//! - holdings: verified Account session + selected Holding work context
//!   (`HoldingWorkAuthorizer`), `company`/`base` from the workspace
//!   lineage, assignment bound, `canPublish` =
//!   `scope.kind === "holding" && companyAuthority(work)` where the
//!   company-authority probe is the retained `pc_staff_company_authority`
//!   plan with permission `organization.manage`.
//! - me: verified session only; `company = "account"`, `base = "/account"`,
//!   publish never granted, no assignment bound.
//! - platform: `requireManageErpxContext()` gate (the identity owner's
//!   `require_manage_erpx_context` port) then platform selection;
//!   `company = "platform"`, `base = "/platform"`, assignment bound,
//!   `canPublish = role === "platform_admin"`.
//!
//! Widget allow-lists reproduce `allowedWidgets(pageKey, context)`:
//! catalogue widgets for the page whose `permission` (if any) passes the
//! retained contracts `hasPermission` rules, behind the navigation
//! search fence for workspaces other than `/account` and non-platform
//! scopes. See [`search_contains`] for the traced fence rules.
//!
//! Binding for the lead: build one [`PgHoldingsLayoutAuthority`] from one
//! `HoldingWorkAuthorizer` per registered Holding plus the shared Account
//! policy/clock, one [`PgMeLayoutAuthority`] and one
//! [`PgPlatformLayoutAuthority`] from the Control pool, Account policy,
//! holding registry, clock and (platform only) the `h003` Holding pool.
//! Exact wiring lines are listed in the lane report; no composition file
//! is edited here.
use super::account_switcher_launcher::{plan_args, positional_sql};
use super::account_switcher_launcher_ports::load_iam_authority;
use crate::adapters::native_r3_me_page_layouts::{
    MeLayoutAuthority, MeLayoutCommandAuthority, MeLayoutCommandContext, MeLayoutContext,
};
use crate::adapters::native_r3_page_layouts_read::{
    HoldingsGuardBinds, PageLayoutsCommandAuthority, PageLayoutsCommandContext,
    PageLayoutsReadAuthority, PageLayoutsReadContext,
};
use crate::adapters::native_r3_platform_page_layouts::{
    PlatformLayoutAuthority, PlatformLayoutCommandAuthority, PlatformLayoutCommandContext,
    PlatformLayoutContext,
};
use crate::application::work_navigation::navigation_workspace_base;
use crate::domain::page_layouts::is_configurable_page;
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::RequestAudience;
use erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry;
use erpx_identity_access_server::public::account_inbound_http::{
    CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
};
use erpx_identity_access_server::public::account_sessions::verify_session_in_transaction;
use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_identity_access_server::public::control_read_plan::queued_assignment_version;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_identity_access_server::public::erpx_manage_authority::{
    ManageErpxRequest, ManageHeaders, require_manage_erpx_context,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, permission_catalog,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

/// Holdings trait future shape (the trait alias is not re-exported).
type HoldingsFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_LAYOUT_AUTHORITY_UNAVAILABLE",
        "The native Work layout authority is unavailable.",
    )
}

/// Retained service session fence: `401 SIGN_IN_REQUIRED`.
fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to arrange your workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn workspace_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "Workspace not found.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => {
            // The retained service answers every missing session with
            // `SIGN_IN_REQUIRED`; the native inspectors spell the same
            // fence `UNAUTHENTICATED`.
            if error.code == "UNAUTHENTICATED" {
                sign_in_required()
            } else {
                error
            }
        }
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    raw.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == name && !value.is_empty() && value.chars().count() <= 128).then(|| value.to_owned())
    })
}

/// Bounded workspace slug selector, mirroring `work_navigation_execution`.
fn slug_header(
    headers: &HeaderMap,
    names: &[&'static str],
) -> Result<Option<String>, BusinessError> {
    for name in names {
        if let Some(value) = unique_request_header(headers, name)? {
            if value.is_empty()
                || value.chars().count() > 128
                || !value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || byte == b'-'
                        || byte == b'_'
                })
            {
                return Err(BusinessError::invalid(
                    "INVALID_WORKSPACE_SELECTOR",
                    "Use an exact workspace slug.",
                ));
            }
            return Ok(Some(value.to_owned()));
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Pure widget/navigation rules (retained `allowedWidgets`)
// ---------------------------------------------------------------------------

/// Actor facts for the retained contracts `hasPermission` evaluation.
/// `user_present` mirrors `!!actor.userId`; the layout/navigation actors
/// in TypeScript carry no `userId`, so identity-based permissions fail.
#[derive(Clone, Copy)]
pub(crate) struct PermissionActor<'a> {
    pub role: &'a str,
    pub permissions: Option<&'a [String]>,
    pub scope_kind: &'a str,
    pub user_present: bool,
}

/// Exact port of `hasPermission` (`platform/contracts/src/permissions.ts`).
pub(crate) fn has_permission_ts(actor: PermissionActor<'_>, permission: &str) -> bool {
    let Ok(catalogue) = permission_catalog() else {
        return false;
    };
    let Some(definition) = catalogue.definition(permission) else {
        return false;
    };
    if definition.availability != PermissionAvailability::Live {
        return false;
    }
    if !actor.scope_kind.is_empty()
        && let Some(permitted) = &definition.permitted_scopes
        && !permitted.iter().any(|allowed| allowed == actor.scope_kind)
    {
        return false;
    }
    if definition.identity_based {
        return actor.user_present;
    }
    match actor.permissions {
        Some(permissions) => permissions.iter().any(|granted| granted == permission),
        None => definition.roles.iter().any(|role| role == actor.role),
    }
}

#[derive(Clone, Debug, Deserialize)]
struct WidgetDefinition {
    id: String,
    page: String,
    #[serde(default)]
    permission: Option<String>,
}

fn widget_definitions() -> &'static [WidgetDefinition] {
    static DEFINITIONS: OnceLock<Vec<WidgetDefinition>> = OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/feature-widgets.json"
        ))
        .unwrap_or_default()
    })
}

/// Retained `pageNavigationId` aliases (`page-layouts-view.ts`).
pub(crate) fn page_navigation_id(page: &str) -> &str {
    match page {
        "executive" => "executive-canvas",
        "people-organization"
        | "people-settings"
        | "people-directory-detail"
        | "people-clearance-detail" => "people-directory",
        "people-payroll-detail" => "people-payroll",
        "overtime" | "overtime-detail" => "people-roster",
        other => other,
    }
}

/// Facts the navigation search fence consumes (the subset of
/// `NavigationContext` + `workplaceNavigation` gates reachable from the
/// four layout navigation ids).
#[derive(Clone, Copy)]
pub(crate) struct NavigationFacts<'a> {
    pub beta: bool,
    pub scope_kind: &'a str,
    pub role: &'a str,
    pub permissions: Option<&'a [String]>,
    pub executive_visible: bool,
    /// Production rollout app ids; `None` outside production, exactly as
    /// `navigationContext` omits `availableAppIds` there.
    pub available_app_ids: Option<&'a BTreeSet<String>>,
}

/// Whether the retained navigation `search` list contains `navigation_id`
/// for a work workspace. Traced through `workplaceNavigation` item gates,
/// the production `availableAppIds` app splice, and the
/// `presentNavigation` destination filter (skipped in beta):
///
/// - `people-directory`: unconditional People item, but non-beta the
///   canonical href resolves to the unregistered parent path
///   `people-organization/people/directory`, so the destination filter
///   drops it; membership then requires a people read permission via
///   the registered-destination availability for the directory entry is
///   NOT sufficient (its registered id differs). Non-beta: never a
///   member. Beta: member.
/// - `people-roster`: `!beta && roster.read`, destination available iff
///   `roster.read`.
/// - `people-payroll`: item gate also admits payroll roles, but the
///   destination availability requires holding scope plus
///   `payroll.read`/`payroll.payment.read`; membership is the intersection.
/// - `executive-canvas`: `executiveVisible` in both filtered and beta
///   models; production rollout must also admit the `executive` app.
pub(crate) fn search_contains(navigation_id: &str, facts: NavigationFacts<'_>) -> bool {
    let actor = PermissionActor {
        role: facts.role,
        permissions: facts.permissions,
        scope_kind: facts.scope_kind,
        user_present: false,
    };
    let can = |permission: &str| has_permission_ts(actor, permission);
    let rollout = |app: &str| {
        facts
            .available_app_ids
            .is_none_or(|allowed| allowed.contains(app))
    };
    match navigation_id {
        "people-directory" => rollout("people") && facts.beta,
        "people-roster" => !facts.beta && rollout("people") && can("roster.read"),
        "people-payroll" => {
            !facts.beta
                && rollout("people")
                && facts.scope_kind == "holding"
                && (can("payroll.read") || can("payroll.payment.read"))
        }
        "executive-canvas" => rollout("executive") && facts.executive_visible,
        _ => false,
    }
}

/// Exact `allowedWidgets(page, context)` id projection. The search fence
/// applies only outside the account base and platform scope, matching the
/// retained condition. Unknown pages yield no widgets (the transports
/// answer `404 PAGE_LAYOUT_UNKNOWN` before authority is consulted).
pub(crate) fn allowed_widget_ids(
    page_key: &str,
    workspace_base: &str,
    actor: PermissionActor<'_>,
    navigation: NavigationFacts<'_>,
) -> BTreeSet<String> {
    if !is_configurable_page(page_key) {
        return BTreeSet::new();
    }
    let fenced = workspace_base != "/account" && navigation.scope_kind != "platform";
    if fenced && !search_contains(page_navigation_id(page_key), navigation) {
        return BTreeSet::new();
    }
    widget_definitions()
        .iter()
        .filter(|widget| widget.page == page_key)
        .filter(|widget| match &widget.permission {
            None => true,
            Some(permission) => has_permission_ts(actor, permission),
        })
        .map(|widget| widget.id.clone())
        .collect()
}

// ---------------------------------------------------------------------------
// Pg probes on the caller's Holding/Control connection
// ---------------------------------------------------------------------------

async fn plan_row_exists(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<bool, BusinessError> {
    let planned = identity_plan(kind, values)?;
    let row = sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(planned.sql)),
        plan_args(&planned.values)?,
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

async fn sql_row_exists(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<bool, BusinessError> {
    let row = sqlx::query_with(sqlx::AssertSqlSafe(positional_sql(sql)), plan_args(values)?)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

/// Retained `companyAuthority(work)` with the default
/// `organization.manage` permission: the `pc_staff_company_authority`
/// plan row for `(assignmentId, companyId, permission, now, now)`.
async fn company_authority(
    connection: &mut PgConnection,
    assignment_id: &str,
    company_id: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    plan_row_exists(
        connection,
        "pc_staff_company_authority",
        &[
            json!(assignment_id),
            json!(company_id),
            json!("organization.manage"),
            json!(now),
            json!(now),
        ],
    )
    .await
}

/// Retained people-payroll executive engagement plan
/// (`people_payroll_rd_executive_engagement_source`), `?` numbered.
const EXECUTIVE_ENGAGEMENT_SQL: &str = concat!(
    "SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id ",
    "JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id ",
    "WHERE p.company_id=? AND p.user_id=? AND p.status='active' AND p.merged_into_id IS NULL ",
    "AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') ",
    "AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ",
    "AND l.active=1 AND l.level_number IN (1,2) LIMIT 1"
);

/// Retained shared-report probe (`reportShareForUser` suffix on
/// `executive_report_shares`), `?` numbered.
const EXECUTIVE_SHARED_REPORT_SQL: &str = concat!(
    "SELECT 1 FROM executive_report_shares ",
    "WHERE company_id=? AND recipient_id=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?) LIMIT 1"
);

/// Retained `executiveVisible(write, actor)`:
/// `canAuthor(actor) || sharedReport(actor, now)` where `canAuthor`
/// needs `executive.access` + `executive.report.create` + eligibility
/// (holding owner with `company.owner`, or an active Level 1/2 engagement).
pub(crate) async fn executive_visible(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    role: &str,
    permissions: &[String],
    scope_kind: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    let actor = PermissionActor {
        role,
        permissions: Some(permissions),
        scope_kind,
        user_present: true,
    };
    if has_permission_ts(actor, "executive.access")
        && has_permission_ts(actor, "executive.report.create")
    {
        let eligible = (role == "holding_owner" && has_permission_ts(actor, "company.owner"))
            || sql_row_exists(
                connection,
                EXECUTIVE_ENGAGEMENT_SQL,
                &[json!(company_id), json!(user_id)],
            )
            .await?;
        if eligible {
            return Ok(true);
        }
    }
    sql_row_exists(
        connection,
        EXECUTIVE_SHARED_REPORT_SQL,
        &[json!(company_id), json!(user_id), json!(now)],
    )
    .await
}

// ---------------------------------------------------------------------------
// Holdings work-context authority
// ---------------------------------------------------------------------------

/// One registered Holding authorizer, keyed by Holding slug. The lead
/// builds each `HoldingWorkAuthorizer` exactly as the other native lane
/// mounts do: Control pool `pools[0]`, Holding pool `pools[i + 1]`, the
/// Holding id, a clone of the shared Account policy, the system clock
/// and the configured holding registry.
pub struct PgLayoutHolding {
    pub slug: String,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
}

#[derive(Clone, Copy)]
struct LayoutSources;

impl HoldingWorkSourcePreparation for LayoutSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Workspace scope kind from lineage ids: the retained
/// `work.scope.kind` the publish rule and navigation context consume.
fn scope_kind_of(department: bool, branch: bool) -> &'static str {
    if department {
        "department"
    } else if branch {
        "branch"
    } else {
        "holding"
    }
}

struct HoldingsFacts {
    company: String,
    user: String,
    base: String,
    assignment: String,
    allowed_widget_ids: BTreeSet<String>,
    can_publish: bool,
    guards: HoldingsGuardBinds,
}

/// Pg-backed holdings authority serving both the read and command traits
/// from one selected work context per request.
pub struct PgHoldingsLayoutAuthority {
    policy: Arc<AccountPolicy>,
    clock: Arc<dyn Clock + Send + Sync>,
    holdings: BTreeMap<String, Arc<HoldingWorkAuthorizer>>,
    /// Production rollout app ids; `None` outside production.
    available_app_ids: Option<BTreeSet<String>>,
}

impl PgHoldingsLayoutAuthority {
    pub fn new(
        policy: Arc<AccountPolicy>,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Vec<PgLayoutHolding>,
        available_app_ids: Option<BTreeSet<String>>,
    ) -> Result<Self, BusinessError> {
        policy.validate().map_err(|_| {
            BusinessError::invalid(
                "PAGE_LAYOUTS_AUTHORITY_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            )
        })?;
        let mut by_slug: BTreeMap<String, Arc<HoldingWorkAuthorizer>> = BTreeMap::new();
        for holding in holdings {
            if holding.slug.is_empty() || by_slug.insert(holding.slug, holding.authorizer).is_some()
            {
                return Err(BusinessError::invalid(
                    "PAGE_LAYOUTS_AUTHORITY_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        if by_slug.is_empty() {
            return Err(BusinessError::invalid(
                "PAGE_LAYOUTS_AUTHORITY_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
        Ok(Self {
            policy,
            clock,
            holdings: by_slug,
            available_app_ids,
        })
    }

    async fn resolve(
        &self,
        host: &str,
        holding_slug: &str,
        page_key: &str,
        headers: &HeaderMap,
        mutation: bool,
    ) -> Result<HoldingsFacts, BusinessError> {
        let authorizer = self
            .holdings
            .get(holding_slug)
            .cloned()
            .ok_or_else(workspace_not_found)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let branch = slug_header(headers, &["x-erpx-workspace-branch", "x-erpx-branch-slug"])?;
        let department = slug_header(
            headers,
            &["x-erpx-workspace-department", "x-erpx-department-slug"],
        )?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let selection = if mutation {
            captured.resolve()?
        } else {
            captured.resolve_rendered_read()?
        };
        let proof = inbound.into_proof();
        let slug = holding_slug.to_owned();
        let page = page_key.to_owned();
        let clock = self.clock.clone();
        let available = self.available_app_ids.clone();
        let host_owned = host.to_owned();
        let is_mutation = mutation;
        authorizer
            .execute_with_sources_deferred(
                &host_owned,
                proof,
                move || Ok(selection),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "work/page-layouts".to_owned(),
                    api: true,
                },
                LayoutSources,
                move |connection, current| {
                    let slug = slug.clone();
                    let page = page.clone();
                    let clock = clock.clone();
                    let available = available.clone();
                    Box::pin(async move {
                        holdings_facts(
                            connection,
                            current,
                            &slug,
                            &page,
                            &*clock,
                            available.as_ref(),
                            is_mutation,
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(transaction)
    }
}

async fn holdings_facts(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    holding_slug: &str,
    page_key: &str,
    clock: &(dyn Clock + Send + Sync),
    available_app_ids: Option<&BTreeSet<String>>,
    mutation: bool,
) -> Result<HoldingsFacts, PgTransactionError<BusinessError>> {
    let now = clock.now().get();
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let company = workspace.company_id.as_str().to_owned();
    let user = current.user_id().as_str().to_owned();
    let role = assignment.role.clone();
    let assignment_id = assignment.id.as_str().to_owned();
    let scope_kind = scope_kind_of(
        workspace.department_id.is_some(),
        workspace.branch_id.is_some(),
    );
    let base = navigation_workspace_base(
        holding_slug,
        workspace.branch_slug.as_deref(),
        workspace.department_slug.as_deref(),
    );
    let permissions = current.command_iam_metadata().permissions.clone();
    let can_publish = scope_kind == "holding"
        && company_authority(connection, &assignment_id, &company, now).await?;
    let executive = if page_key == "executive" {
        executive_visible(
            connection,
            &company,
            &user,
            &role,
            &permissions,
            scope_kind,
            now,
        )
        .await?
    } else {
        false
    };
    let actor = PermissionActor {
        role: &role,
        permissions: Some(&permissions),
        scope_kind,
        user_present: false,
    };
    let allowed_widget_ids = allowed_widget_ids(
        page_key,
        &base,
        actor,
        NavigationFacts {
            beta: current.beta(),
            scope_kind,
            role: &role,
            permissions: Some(&permissions),
            executive_visible: executive,
            available_app_ids,
        },
    );
    // Guard binds for the command transaction, captured from the sealed
    // work context. The queued assignment version is resolved here (the
    // retained `loadIamAuthority` stamp) only on the mutation path, so
    // read resolution keeps its exact prior behaviour.
    let metadata = current.command_iam_metadata();
    let queued_assignment_version = if mutation {
        Some(queued_assignment_version(connection, &assignment_id, &company, &user, &role).await?)
    } else {
        None
    };
    let guards = HoldingsGuardBinds {
        session_id: current.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
        role: role.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        queued_assignment_version,
        identity_version: Some(metadata.identity_version),
        emergency_until: metadata.emergency_until,
        role_revision: Some(metadata.role_revision),
        hr_appointment_version: metadata.hr_appointment_version,
    };
    Ok(HoldingsFacts {
        company,
        user,
        base,
        assignment: assignment_id,
        allowed_widget_ids,
        can_publish,
        guards,
    })
}

impl PageLayoutsReadAuthority for PgHoldingsLayoutAuthority {
    fn context<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> HoldingsFuture<'a, PageLayoutsReadContext> {
        Box::pin(async move {
            let facts = self
                .resolve(host, holding_slug, page_key, headers, false)
                .await?;
            Ok(PageLayoutsReadContext {
                company: facts.company,
                user: facts.user,
                base: facts.base,
                allowed_widget_ids: facts.allowed_widget_ids,
                can_publish: facts.can_publish,
            })
        })
    }
}

impl PageLayoutsCommandAuthority for PgHoldingsLayoutAuthority {
    fn context<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> HoldingsFuture<'a, PageLayoutsCommandContext> {
        Box::pin(async move {
            let facts = self
                .resolve(host, holding_slug, page_key, headers, true)
                .await?;
            Ok(PageLayoutsCommandContext {
                company: facts.company,
                user: facts.user,
                base: facts.base,
                assignment: Some(facts.assignment),
                allowed_widget_ids: facts.allowed_widget_ids,
                can_publish: facts.can_publish,
                guards: facts.guards,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// Account (me) session authority
// ---------------------------------------------------------------------------

/// Pg-backed account authority: verified session only, exactly the
/// retained `pageLayoutRequest(req, pageKey, undefined, true)` facts.
pub struct PgMeLayoutAuthority {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgMeLayoutAuthority {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        policy.validate().map_err(|_| {
            BusinessError::invalid(
                "PAGE_LAYOUTS_AUTHORITY_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            )
        })?;
        Ok(Self {
            control,
            policy,
            registry,
            clock,
        })
    }

    async fn session_facts(&self, headers: &HeaderMap) -> Result<(String, String), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let audience = inbound.audience().clone();
        let proof = inbound.into_proof();
        let environment = self.policy.environment.clone();
        let registry = self.registry.clone();
        let now = self.clock.now().get();
        let unit = PgUnitOfWork::new(self.control.clone());
        let session = unit
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                let proof = proof.clone();
                let audience = audience.clone();
                let environment = environment.clone();
                let registry = registry.clone();
                Box::pin(async move {
                    let session = verify_session_in_transaction(
                        c,
                        &proof,
                        &audience,
                        &environment,
                        now,
                        &registry,
                    )
                    .await?;
                    session.ok_or_else(|| PgTransactionError::Business(sign_in_required()))
                })
            })
            .await
            .map_err(transaction)?;
        Ok((session.user.id, session.id))
    }

    fn widgets(&self, page_key: &str) -> BTreeSet<String> {
        // Retained account context: role `employee`, no permission list,
        // platform scope kind, `/account` base (fence skipped).
        allowed_widget_ids(
            page_key,
            "/account",
            PermissionActor {
                role: "employee",
                permissions: None,
                scope_kind: "platform",
                user_present: false,
            },
            NavigationFacts {
                beta: false,
                scope_kind: "platform",
                role: "employee",
                permissions: None,
                executive_visible: false,
                available_app_ids: None,
            },
        )
    }
}

impl MeLayoutAuthority for PgMeLayoutAuthority {
    fn context<'a>(
        &'a self,
        _host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::adapters::native_r3_me_page_layouts::ContextFuture<'a, MeLayoutContext> {
        Box::pin(async move {
            Ok(MeLayoutContext {
                company: "account".to_owned(),
                user: self.session_facts(headers).await?.0,
                base: "/account".to_owned(),
                allowed_widget_ids: self.widgets(page_key),
                can_publish: false,
            })
        })
    }
}

impl MeLayoutCommandAuthority for PgMeLayoutAuthority {
    fn context<'a>(
        &'a self,
        _host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::adapters::native_r3_me_page_layouts::ContextFuture<'a, MeLayoutCommandContext> {
        Box::pin(async move {
            let (user, session_id) = self.session_facts(headers).await?;
            Ok(MeLayoutCommandContext {
                company: "account".to_owned(),
                user,
                base: "/account".to_owned(),
                allowed_widget_ids: self.widgets(page_key),
                can_publish: false,
                session_id,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// Platform manage-context authority
// ---------------------------------------------------------------------------

fn work_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

/// `erpx` company hint chain shared with the native session-context
/// bridge: rendered context company, requested company header, then the
/// `erpx_company_h003` cookie. (The retained transport-only preference
/// and single-company fallbacks need the native account-companies
/// transport and remain lead wiring; see the lane report.)
fn erpx_company_hint(headers: &HeaderMap) -> Option<CompanyId> {
    let value = header_str(headers, "x-erpx-context-company")
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            header_str(headers, "x-erpx-requested-company")
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| cookie_value(headers, "erpx_company_h003"))?;
    CompanyId::new(value).ok()
}

fn manage_headers(headers: &HeaderMap) -> ManageHeaders {
    ManageHeaders {
        method: header_str(headers, "x-erpx-method")
            .or_else(|| header_str(headers, "x-erpx-request-method"))
            .map(str::to_owned),
        has_context_revision: headers.contains_key("x-erpx-context-revision"),
        platform_assignment: header_str(headers, "x-erpx-platform-assignment").map(str::to_owned),
    }
}

struct PlatformFacts {
    user: String,
    assignment: String,
    allowed_widget_ids: BTreeSet<String>,
    can_publish: bool,
    session_id: String,
    role: String,
}

/// Pg-backed platform authority: session verify on Control, the
/// manage-Erpx gate across the `h003` Holding and Control units, then
/// the retained platform scope facts. Serves both platform traits.
pub struct PgPlatformLayoutAuthority {
    control: DatabasePool,
    erpx_holding: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgPlatformLayoutAuthority {
    pub fn new(
        control: DatabasePool,
        erpx_holding: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        policy.validate().map_err(|_| {
            BusinessError::invalid(
                "PAGE_LAYOUTS_AUTHORITY_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            )
        })?;
        Ok(Self {
            control,
            erpx_holding,
            policy,
            registry,
            clock,
        })
    }

    async fn resolve(
        &self,
        host: &str,
        page_key: &str,
        headers: &HeaderMap,
    ) -> Result<PlatformFacts, BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let audience = inbound.audience().clone();
        let proof = inbound.into_proof();
        let environment = self.policy.environment.clone();
        let registry = self.registry.clone();
        let now = self.clock.now().get();
        let company_hint = erpx_company_hint(headers);
        let headers_fact = manage_headers(headers);
        let is_admin_host = host == "admin.jesadakorn.com";
        let selected_cookie = cookie_value(headers, "erpx_assignment_platform");
        let holding_unit = PgUnitOfWork::new(self.erpx_holding.clone());
        let control_unit = PgUnitOfWork::new(self.control.clone());
        let (user, role, assignment, permissions, session_id) = control_unit
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |control| {
                let proof = proof.clone();
                let audience = audience.clone();
                let environment = environment.clone();
                let registry = registry.clone();
                let headers_fact = headers_fact.clone();
                let selected_cookie = selected_cookie.clone();
                let holding_unit = holding_unit.clone();
                let company_hint = company_hint.clone();
                Box::pin(async move {
                    let session = verify_session_in_transaction(
                        &mut *control,
                        &proof,
                        &audience,
                        &environment,
                        now,
                        &registry,
                    )
                    .await?
                    .ok_or_else(|| PgTransactionError::Business(sign_in_required()))?;
                    let company_id = company_hint
                        .clone()
                        .ok_or_else(|| PgTransactionError::Business(work_context_changed()))?;
                    let request = ManageErpxRequest {
                        user_id: session.user.id.clone(),
                        session_id: session.id.clone(),
                        session_expires_at: session.expires_at,
                        company_id: company_id.into(),
                        headers: headers_fact,
                        is_admin_host,
                        selected_cookie,
                    };
                    let gate = holding_unit
                        .run_with_context(
                            TransactionOptions::default(),
                            &mut *control,
                            move |holding, control| {
                                let request = request.clone();
                                Box::pin(async move {
                                    require_manage_erpx_context(control, holding, &request, now)
                                        .await
                                        .map_err(PgTransactionError::Business)
                                })
                            },
                        )
                        .await?;
                    let iam = load_iam_authority(
                        &mut *control,
                        "platform",
                        &session.user.id,
                        &gate.platform_role,
                        Some(&session.id),
                        now,
                    )
                    .await
                    .map_err(PgTransactionError::Business)?;
                    let permissions = iam
                        .map(|facts| facts.permissions)
                        .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                    Ok((
                        session.user.id.clone(),
                        gate.platform_role.clone(),
                        gate.platform_assignment_id.clone(),
                        permissions,
                        session.id.clone(),
                    ))
                })
            })
            .await
            .map_err(transaction)?;
        let actor = PermissionActor {
            role: &role,
            permissions: Some(&permissions),
            scope_kind: "platform",
            user_present: false,
        };
        let allowed_widget_ids = allowed_widget_ids(
            page_key,
            "/platform",
            actor,
            NavigationFacts {
                beta: false,
                scope_kind: "platform",
                role: &role,
                permissions: Some(&permissions),
                executive_visible: false,
                available_app_ids: None,
            },
        );
        Ok(PlatformFacts {
            user,
            can_publish: role == "platform_admin",
            assignment,
            allowed_widget_ids,
            session_id,
            role,
        })
    }
}

impl PlatformLayoutAuthority for PgPlatformLayoutAuthority {
    fn context<'a>(
        &'a self,
        host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::adapters::native_r3_platform_page_layouts::ContextFuture<'a, PlatformLayoutContext>
    {
        Box::pin(async move {
            let facts = self.resolve(host, page_key, headers).await?;
            Ok(PlatformLayoutContext {
                company: "platform".to_owned(),
                user: facts.user,
                base: "/platform".to_owned(),
                allowed_widget_ids: facts.allowed_widget_ids,
                can_publish: facts.can_publish,
            })
        })
    }
}

impl PlatformLayoutCommandAuthority for PgPlatformLayoutAuthority {
    fn context<'a>(
        &'a self,
        host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::adapters::native_r3_platform_page_layouts::ContextFuture<
        'a,
        PlatformLayoutCommandContext,
    > {
        Box::pin(async move {
            let facts = self.resolve(host, page_key, headers).await?;
            Ok(PlatformLayoutCommandContext {
                company: "platform".to_owned(),
                user: facts.user,
                base: "/platform".to_owned(),
                assignment: Some(facts.assignment),
                allowed_widget_ids: facts.allowed_widget_ids,
                can_publish: facts.can_publish,
                session_id: facts.session_id,
                role: facts.role,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor<'a>(
        role: &'a str,
        permissions: Option<&'a [String]>,
        scope_kind: &'a str,
    ) -> PermissionActor<'a> {
        PermissionActor {
            role,
            permissions,
            scope_kind,
            user_present: false,
        }
    }

    fn nav<'a>(
        beta: bool,
        scope_kind: &'a str,
        role: &'a str,
        permissions: Option<&'a [String]>,
        executive_visible: bool,
    ) -> NavigationFacts<'a> {
        NavigationFacts {
            beta,
            scope_kind,
            role,
            permissions,
            executive_visible,
            available_app_ids: None,
        }
    }

    fn granted(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn scope_kind_comes_from_lineage_ids() {
        assert_eq!(scope_kind_of(false, false), "holding");
        assert_eq!(scope_kind_of(false, true), "branch");
        assert_eq!(scope_kind_of(true, true), "department");
        assert_eq!(scope_kind_of(true, false), "department");
    }

    #[test]
    fn navigation_id_aliases_match_the_retained_map() {
        assert_eq!(page_navigation_id("executive"), "executive-canvas");
        assert_eq!(
            page_navigation_id("people-organization"),
            "people-directory"
        );
        assert_eq!(page_navigation_id("people-settings"), "people-directory");
        assert_eq!(
            page_navigation_id("people-directory-detail"),
            "people-directory"
        );
        assert_eq!(
            page_navigation_id("people-clearance-detail"),
            "people-directory"
        );
        assert_eq!(
            page_navigation_id("people-payroll-detail"),
            "people-payroll"
        );
        assert_eq!(page_navigation_id("overtime"), "people-roster");
        assert_eq!(page_navigation_id("overtime-detail"), "people-roster");
        assert_eq!(page_navigation_id("people-directory"), "people-directory");
        assert_eq!(page_navigation_id("people-roster"), "people-roster");
        assert_eq!(page_navigation_id("people-payroll"), "people-payroll");
    }

    #[test]
    fn has_permission_follows_contracts_rules() {
        let with_iam = granted(&["iam.read"]);
        assert!(has_permission_ts(
            actor("employee", Some(&with_iam), "holding"),
            "iam.read"
        ));
        assert!(!has_permission_ts(
            actor("employee", Some(&[]), "holding"),
            "iam.read"
        ));
        assert!(!has_permission_ts(
            actor("employee", Some(&with_iam), "holding"),
            "no.such.permission"
        ));
        // Identity-based definitions need a user identity, which the
        // layout actor never carries.
        let catalogue = permission_catalog().unwrap();
        if let Some(definition) = catalogue
            .definitions()
            .iter()
            .find(|definition| definition.identity_based)
        {
            let id = definition.id.clone();
            assert!(!has_permission_ts(actor("employee", None, "holding"), &id));
            let mut with_user = actor("employee", None, "holding");
            with_user.user_present = true;
            assert!(has_permission_ts(with_user, &id));
        }
        // Without a permission list the definition role set decides.
        let definition = catalogue.definition("organization.manage").unwrap();
        let expected = definition.roles.iter().any(|role| role == "hr_admin");
        assert_eq!(
            has_permission_ts(actor("hr_admin", None, "holding"), "organization.manage"),
            expected
        );
    }

    #[test]
    fn search_fence_traces_navigation_and_destination_gates() {
        let read = granted(&["people.read", "roster.read", "payroll.read"]);
        // Directory: dropped by the destination filter outside beta.
        assert!(!search_contains(
            "people-directory",
            nav(false, "holding", "employee", Some(&read), false)
        ));
        assert!(search_contains(
            "people-directory",
            nav(true, "holding", "employee", Some(&[]), false)
        ));
        // Roster: needs roster.read outside beta, absent in beta.
        assert!(search_contains(
            "people-roster",
            nav(false, "holding", "employee", Some(&read), false)
        ));
        assert!(!search_contains(
            "people-roster",
            nav(false, "holding", "employee", Some(&[]), false)
        ));
        assert!(!search_contains(
            "people-roster",
            nav(true, "holding", "employee", Some(&read), false)
        ));
        // Payroll: role alone is not enough outside beta.
        assert!(search_contains(
            "people-payroll",
            nav(false, "holding", "employee", Some(&read), false)
        ));
        assert!(!search_contains(
            "people-payroll",
            nav(false, "holding", "holding_owner", Some(&[]), false)
        ));
        assert!(!search_contains(
            "people-payroll",
            nav(false, "department", "employee", Some(&read), false)
        ));
        // Executive: visibility decides in both models.
        assert!(!search_contains(
            "executive-canvas",
            nav(false, "holding", "employee", Some(&read), false)
        ));
        assert!(search_contains(
            "executive-canvas",
            nav(false, "holding", "employee", Some(&read), true)
        ));
        assert!(search_contains(
            "executive-canvas",
            nav(true, "holding", "employee", Some(&[]), true)
        ));
        // Production rollout splice removes apps outside the allowed set.
        let allowed: BTreeSet<String> = BTreeSet::new();
        let mut facts = nav(false, "holding", "employee", Some(&read), true);
        facts.available_app_ids = Some(&allowed);
        assert!(!search_contains("people-roster", facts));
        assert!(!search_contains("executive-canvas", facts));
    }

    #[test]
    fn widget_allow_list_applies_fence_and_permission_gates() {
        let read = granted(&["people.read", "roster.read", "payroll.read"]);
        let base = "/holdings/acme";
        // Directory page is fenced out outside beta.
        let ids = allowed_widget_ids(
            "people-directory",
            base,
            actor("employee", Some(&read), "holding"),
            nav(false, "holding", "employee", Some(&read), false),
        );
        assert!(ids.is_empty());
        // Beta admits the unpermissioned widgets only.
        let ids = allowed_widget_ids(
            "people-directory",
            base,
            actor("employee", Some(&[]), "holding"),
            nav(true, "holding", "employee", Some(&[]), false),
        );
        assert!(ids.contains("current-profiles"));
        assert!(ids.contains("archived-profiles"));
        assert!(!ids.contains("people-explorer"));
        let with_iam = granted(&["iam.read"]);
        let ids = allowed_widget_ids(
            "people-directory",
            base,
            actor("employee", Some(&with_iam), "holding"),
            nav(true, "holding", "employee", Some(&with_iam), false),
        );
        assert!(ids.contains("people-explorer"));
        // Roster page needs roster.read.
        assert!(
            allowed_widget_ids(
                "people-roster",
                base,
                actor("employee", Some(&[]), "holding"),
                nav(false, "holding", "employee", Some(&[]), false),
            )
            .is_empty()
        );
        assert!(
            allowed_widget_ids(
                "people-roster",
                base,
                actor("employee", Some(&read), "holding"),
                nav(false, "holding", "employee", Some(&read), false),
            )
            .contains("roster-mine")
        );
        // Executive page needs executive visibility.
        assert!(
            allowed_widget_ids(
                "executive",
                base,
                actor("employee", Some(&read), "holding"),
                nav(false, "holding", "employee", Some(&read), false),
            )
            .is_empty()
        );
        assert!(
            allowed_widget_ids(
                "executive",
                base,
                actor("employee", Some(&read), "holding"),
                nav(false, "holding", "employee", Some(&read), true),
            )
            .contains("executive-mine")
        );
        // Unknown page yields nothing.
        assert!(
            allowed_widget_ids(
                "platform-home",
                base,
                actor("employee", Some(&read), "holding"),
                nav(true, "holding", "employee", Some(&read), true),
            )
            .is_empty()
        );
    }

    #[test]
    fn account_and_platform_bases_skip_the_search_fence() {
        let empty: Vec<String> = Vec::new();
        let ids = allowed_widget_ids(
            "people-directory",
            "/account",
            actor("employee", None, "platform"),
            nav(false, "platform", "employee", None, false),
        );
        assert!(ids.contains("current-profiles"));
        assert!(!ids.contains("people-explorer"));
        let ids = allowed_widget_ids(
            "people-directory",
            "/platform",
            actor("platform_admin", Some(&empty), "platform"),
            nav(false, "platform", "platform_admin", Some(&empty), false),
        );
        assert!(ids.contains("current-profiles"));
    }

    #[test]
    fn transaction_translation_keeps_business_codes() {
        let error = transaction(PgTransactionError::Business(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        )));
        assert_eq!(error.code, "SIGN_IN_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        let error = transaction(PgTransactionError::Business(work_context_changed()));
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn erpx_company_hint_precedence_is_context_requested_cookie() {
        let mut headers = HeaderMap::new();
        headers.insert("x-erpx-context-company", "co-context".parse().unwrap());
        headers.insert("x-erpx-requested-company", "co-requested".parse().unwrap());
        headers.insert("cookie", "erpx_company_h003=co-cookie".parse().unwrap());
        assert_eq!(erpx_company_hint(&headers).unwrap().as_str(), "co-context");
        let mut headers = HeaderMap::new();
        headers.insert("x-erpx-requested-company", "co-requested".parse().unwrap());
        headers.insert("cookie", "erpx_company_h003=co-cookie".parse().unwrap());
        assert_eq!(
            erpx_company_hint(&headers).unwrap().as_str(),
            "co-requested"
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            "cookie",
            "other=1; erpx_company_h003=co-cookie".parse().unwrap(),
        );
        assert_eq!(erpx_company_hint(&headers).unwrap().as_str(), "co-cookie");
        assert_eq!(erpx_company_hint(&HeaderMap::new()), None);
    }

    #[test]
    fn manage_headers_mirror_the_retained_extraction() {
        let mut headers = HeaderMap::new();
        headers.insert("x-erpx-method", "POST".parse().unwrap());
        headers.insert("x-erpx-context-revision", "7".parse().unwrap());
        headers.insert("x-erpx-platform-assignment", "pa-1".parse().unwrap());
        let fact = manage_headers(&headers);
        assert_eq!(fact.method.as_deref(), Some("POST"));
        assert!(fact.has_context_revision);
        assert_eq!(fact.platform_assignment.as_deref(), Some("pa-1"));
        let fact = manage_headers(&HeaderMap::new());
        assert_eq!(fact.method, None);
        assert!(!fact.has_context_revision);
        assert_eq!(fact.platform_assignment, None);
    }
}
