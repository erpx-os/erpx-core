// Paste-ready slice r67h06 against HEAD dde6b1de59 (from r61b06 actor draft,
// re-verified; restore-clock concrete wrapper fixed vs sketch). Trait and
// fact types live in front_ingress.rs (01). Actor real, backend stub.

use std::{collections::BTreeMap, sync::Arc};

use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    native_r3_account_quick_access::{PgQuickAccessAccess, PgQuickAccessSession},
    native_r3_quick_access_ports::WorkspaceScope,
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_organization_server::public::workspace_choices::PgWorkspaceChoices;
use erpx_platform_runtime_server::public::{
    http_support::{HeaderMap, HeaderValue},
    postgres::PgTransactionError,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use erpx_work_projection_server::public::{
    account_switcher::{
        FrontRoleScope, FrontSelection as SwitcherFrontSelection, PgAccountSwitcherPorts,
        SwitcherFrontRolePort, front_role_selection,
    },
    front_app::{FrontAppKind, FrontWorkspaceScope},
};

use crate::front_ingress::{
    FrontActorPort, FrontBrand, FrontFuture, FrontRoleOptionFact, FrontRoleState,
    FrontSelection, FrontWorkContext,
};

/// domain/front_app.rs:548 leg; NOT in public/front_app.rs re-exports at
/// HEAD, spelled out instead of widening the owner surface in this slice.
fn front_read_permission(app: FrontAppKind) -> &'static str {
    match app {
        FrontAppKind::Pos => "pos.read",
        FrontAppKind::Pms => "pms.read",
    }
}

/// Concrete clock for native_work_roles::execute<C> (execute takes Arc<C>,
/// C: Clock + 'static; PDA's own SharedClock at private_development_api.rs:20063
/// is file-private, so the actor owns this wrapper — r61b06 fix).
#[derive(Clone)]
struct FrontRestoreClock(Arc<dyn Clock + Send + Sync>);
impl Clock for FrontRestoreClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

fn front_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "FRONT_NOT_FOUND", "This Front app is unavailable.")
}
fn workspace_not_found() -> BusinessError {
    // application/front-app.ts:140,145,150 (slug miss), :153 (bad shape)
    BusinessError::new(FailureKind::NotFound, "WORKSPACE_NOT_FOUND", "This storefront location is unavailable.")
}
fn work_context_changed() -> BusinessError {
    // application/front-app.ts:64 (front-specific message, not identity's)
    BusinessError::new(FailureKind::Conflict, "WORK_CONTEXT_CHANGED", "Your work access changed. Reload this page.")
}
fn front_access_denied() -> BusinessError {
    // application/front-app.ts:47
    BusinessError::new(FailureKind::Forbidden, "FRONT_ACCESS_DENIED", "No active assignment can open this Front workspace.")
}
fn invalid_workspace() -> BusinessError {
    // D10 decided (r68i04): INVALID_WORKSPACE (422), matching the switcher
    // legs (account_switcher_postgres front_facts/select_front_role) already
    // propagating through role_state_inner. domain/account_switcher.rs:17-19.
    BusinessError::invalid("INVALID_WORKSPACE", "Select an authorized workspace.")
}
fn front_actor_unavailable() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "FRONT_ACTOR_UNAVAILABLE", "Front actor resolution is temporarily unavailable.")
}
fn front_actor_configuration_invalid() -> BusinessError {
    BusinessError::invalid("FRONT_ACTOR_CONFIGURATION_INVALID", "Use exact distinct registered Holding actor supplies.")
}

// ---------------------------------------------------------------------------
// Scope resolution — TS frontScopeFromLocation (application/front-app.ts:
// 133-154). Empty parts DROPPED (filter(Boolean)) — deliberately NOT
// front_location_scope, which rejects empty segments. Slug resolution via
// §11 methods (04-workspace_choices.rs.txt) over landed owner statements
// organization_owner_write.rs:326-327,502 (SQL :1512-1517,1686-1688).
// ---------------------------------------------------------------------------

async fn resolve_front_scope(
    choices: &PgWorkspaceChoices,
    holding_slug: &str,
    company_id: &str,
    location: &str,
) -> Result<WorkspaceScope, BusinessError> {
    if location == "holding" {
        return Ok(WorkspaceScope::Holding { holding_slug: holding_slug.to_owned() });
    }
    let parts: Vec<&str> = location.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() == 2 && parts[0] == "branches" {
        let slug = choices.front_branch_slug(holding_slug, company_id, parts[1]).await?
            .ok_or_else(workspace_not_found)?;
        return Ok(WorkspaceScope::Branch {
            holding_slug: holding_slug.to_owned(), branch_slug: slug });
    }
    if parts.len() == 2 && parts[0] == "departments" {
        let slug = choices.front_department_slug(holding_slug, company_id, parts[1]).await?
            .ok_or_else(workspace_not_found)?;
        return Ok(WorkspaceScope::Department {
            holding_slug: holding_slug.to_owned(), department_slug: slug, branch_slug: None });
    }
    if parts.len() == 4 && parts[0] == "branches" && parts[2] == "departments" {
        // TS branchDepartment(companyId, parts[3], parts[1]) — dept first.
        let (department_slug, branch_slug) = choices
            .front_branch_department_slug(holding_slug, company_id, parts[3], parts[1])
            .await?.ok_or_else(workspace_not_found)?;
        return Ok(WorkspaceScope::Department {
            holding_slug: holding_slug.to_owned(), department_slug, branch_slug: Some(branch_slug) });
    }
    Err(workspace_not_found())
}

/// Brand-company hint for PgQuickAccessAccess::access. TS forces company
/// (front-app.ts:29); Rust derives from x-erpx-requested-company hint else
/// requires exactly one discovered company (quick_access_postgres:432-447).
/// Actor clones sanitized headers, sets hint for its legs only.
fn headers_with_company_hint(headers: &HeaderMap, company_id: &str) -> HeaderMap {
    let mut out = headers.clone();
    if let Ok(value) = HeaderValue::from_str(company_id) {
        out.insert("x-erpx-requested-company", value);
    }
    out
}

fn front_selection_from_switcher(
    selection: Option<&SwitcherFrontSelection>,
) -> Option<FrontSelection> {
    selection.map(|row| FrontSelection {
        assignment_id: (!row.assignment_id.is_empty()).then(|| row.assignment_id.clone()),
        assignment_version: (row.assignment_version != 0).then_some(row.assignment_version),
        revision: row.revision,
        expires_at: row.expires_at,
    })
}

/// Selected rule, front-app.ts:37-39 (expires_at > now, id+version match).
fn selected_assignment_id(
    options: &[FrontRoleOptionFact],
    selection: Option<&FrontSelection>,
    now: i64,
) -> Option<String> {
    let row = selection?;
    if row.expires_at <= now { return None; }
    let id = row.assignment_id.as_ref()?;
    let version = row.assignment_version?;
    options.iter().find(|o| o.id == *id && o.version == version).map(|o| o.id.clone())
}

// ---------------------------------------------------------------------------
// PgFrontActor — built once in the PDA front block from instances already
// there (05-private_development_api.rs.txt). Whole maps fail closed.
// ---------------------------------------------------------------------------

pub struct PgFrontActor {
    choices: PgWorkspaceChoices,
    access: Arc<PgQuickAccessAccess>,
    session: Arc<PgQuickAccessSession>,
    switcher_front: Arc<PgAccountSwitcherPorts>,
    authorizers: BTreeMap<String, Arc<HoldingWorkAuthorizer>>,
    inspectors: BTreeMap<String, Arc<HoldingWorkContextInspector>>,
    policy: Arc<AccountPolicy>,
    restore_clock: Arc<FrontRestoreClock>,
}

impl PgFrontActor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        choices: PgWorkspaceChoices,
        access: Arc<PgQuickAccessAccess>,
        session: Arc<PgQuickAccessSession>,
        switcher_front: Arc<PgAccountSwitcherPorts>,
        authorizers: BTreeMap<String, Arc<HoldingWorkAuthorizer>>,
        inspectors: Vec<(String, Arc<HoldingWorkContextInspector>)>,
        policy: Arc<AccountPolicy>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        let inspectors: BTreeMap<String, Arc<HoldingWorkContextInspector>> =
            inspectors.into_iter().collect();
        if authorizers.is_empty() || inspectors.is_empty()
            || authorizers.keys().any(|slug| !inspectors.contains_key(slug))
        {
            return Err(front_actor_configuration_invalid());
        }
        Ok(Self {
            choices, access, session, switcher_front, authorizers, inspectors, policy,
            restore_clock: Arc::new(FrontRestoreClock(clock)),
        })
    }

    fn authorizer(&self, holding_slug: &str) -> Result<Arc<HoldingWorkAuthorizer>, BusinessError> {
        self.authorizers.get(holding_slug).cloned().ok_or_else(workspace_not_found)
    }
    fn inspector(&self, holding_slug: &str) -> Result<Arc<HoldingWorkContextInspector>, BusinessError> {
        self.inspectors.get(holding_slug).cloned().ok_or_else(workspace_not_found)
    }
    fn now(&self) -> i64 {
        self.session.now()
    }
}

// ---------------------------------------------------------------------------
// role_state_inner — TS frontRoleState (front-app.ts:27-41).
// Leg A: PgQuickAccessAccess::access (options+applies; selection drops
//        revision — work_role_selection_from quick_access_postgres:179-187).
// Leg B: PgWorkspaceChoices::front_role_permissions (workspace_choices:497-519).
// Leg C: SwitcherFrontRolePort::front_facts (revision+session/expiry;
//        account_switcher_postgres:740-788). Merge disagreement -> 409.
// Department scope: legs A+C still run, options forced [] (:33).
// ---------------------------------------------------------------------------

impl PgFrontActor {
    async fn role_state_inner(
        &self,
        holding_slug: &str,
        company_id: &str,
        app: FrontAppKind,
        location: &str,
        headers: &HeaderMap,
        scope: &WorkspaceScope,
    ) -> Result<FrontRoleState, BusinessError> {
        let hinted = headers_with_company_hint(headers, company_id);
        let facts = self.access.access(&hinted, scope).await?;
        if facts.company_id != company_id {
            return Err(front_not_found());
        }
        let front_facts = self.switcher_front.front_facts(headers, &FrontRoleScope {
            holding: holding_slug.to_owned(),
            app: app.as_str().to_owned(),
            location: location.to_owned(),
            company_id: company_id.to_owned(),
        }).await?;
        if front_facts.access_company_id != company_id
            || front_facts.access_user_id != facts.access_user_id
        {
            return Err(work_context_changed());
        }
        let selection = front_selection_from_switcher(front_facts.selection.as_ref());
        if let (Some(a), Some(c)) = (&facts.selection, &selection) {
            let agrees = c.assignment_id.as_deref() == Some(a.assignment_id.as_str())
                && c.assignment_version == Some(a.assignment_version)
                && c.expires_at == a.expires_at;
            if !agrees { return Err(work_context_changed()); }
        }
        let is_department = matches!(scope, WorkspaceScope::Department { .. });
        let options: Vec<FrontRoleOptionFact> = if is_department {
            Vec::new()
        } else {
            let roles: Vec<String> = facts.options.iter()
                .filter(|o| o.applies).map(|o| o.role.clone()).collect();
            if roles.is_empty() {
                Vec::new()
            } else {
                let permissions = self.choices
                    .front_role_permissions(holding_slug, company_id, &roles).await?;
                let permission = front_read_permission(app);
                facts.options.iter()
                    .filter(|o| o.applies && permissions.get(&o.role)
                        .is_some_and(|held| held.iter().any(|h| h == permission)))
                    .map(|o| FrontRoleOptionFact {
                        id: o.id.clone(), role: o.role.clone(), version: o.version })
                    .collect()
            }
        };
        let now = front_facts.now;
        let selected = selected_assignment_id(&options, selection.as_ref(), now);
        Ok(FrontRoleState {
            access_user_id: facts.access_user_id.clone(),
            access_session_id: front_facts.access_session_id.clone(),
            access_expires_at: front_facts.access_expires_at,
            access_company_id: facts.company_id.clone(),
            options, selection, selected_assignment_id: selected, now,
        })
    }

    // Restore leg: composition native_work_roles::execute(Restore)
    // (native_work_roles.rs:38-51,291-321,366-398). Result ignored by
    // caller (front-app.ts:45); only errors propagate.
    async fn restore_role(
        &self,
        holding_slug: &str,
        company_id: &str,
        headers: &HeaderMap,
        scope: &WorkspaceScope,
    ) -> Result<(), BusinessError> {
        let inspector = self.inspector(holding_slug)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(invalid_workspace());
        }
        let host = inbound.host().to_owned();
        let proof = inbound.into_proof();
        let (branch_slug, department_slug) = match scope {
            WorkspaceScope::Holding { .. } => (None, None),
            WorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
            WorkspaceScope::Department { branch_slug, department_slug, .. } =>
                (branch_slug.clone(), Some(department_slug.clone())),
            WorkspaceScope::Platform => return Err(workspace_not_found()),
        };
        let request = HoldingWorkspaceRequest {
            company_id: CompanyId::new(company_id.to_owned())?,
            branch_slug, department_slug, expected: None, mutation: false,
        };
        crate::native_work_roles::execute(
            &inspector, &host, proof, request,
            self.restore_clock.clone(),
            crate::native_work_roles::WorkRoleAction::Restore,
        ).await.map(|_| ()).map_err(|error| match error {
            PgTransactionError::Business(e) => e,
            PgTransactionError::Persistence(_) => front_actor_unavailable(),
        })
    }

    // D5 decided (r68i04): strict remember:false via native_work_roles
    // Select (TS ensureFrontRole + POST roles both pass
    // rememberPreference:false). Switcher select always remembers on change.
    async fn select_role_native(
        &self,
        holding_slug: &str,
        company_id: &str,
        scope: &WorkspaceScope,
        headers: &HeaderMap,
        assignment_id: &str,
        assignment_version: i64,
        revision: i64,
    ) -> Result<(), BusinessError> {
        let inspector = self.inspector(holding_slug)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(invalid_workspace());
        }
        let host = inbound.host().to_owned();
        let proof = inbound.into_proof();
        let (branch_slug, department_slug) = match scope {
            WorkspaceScope::Holding { .. } => (None, None),
            WorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
            WorkspaceScope::Department { branch_slug, department_slug, .. } =>
                (branch_slug.clone(), Some(department_slug.clone())),
            WorkspaceScope::Platform => return Err(workspace_not_found()),
        };
        let request = HoldingWorkspaceRequest {
            company_id: CompanyId::new(company_id.to_owned())?,
            branch_slug, department_slug, expected: None, mutation: true,
        };
        crate::native_work_roles::execute(
            &inspector, &host, proof, request,
            self.restore_clock.clone(),
            crate::native_work_roles::WorkRoleAction::Select {
                assignment: AssignmentId::new(assignment_id.to_owned())?,
                revision,
                expected_version: Some(assignment_version),
                remember: false,
            },
        ).await.map(|_| ()).map_err(|error| match error {
            PgTransactionError::Business(e) => e,
            PgTransactionError::Persistence(_) => front_actor_unavailable(),
        })
    }
}

// ---------------------------------------------------------------------------
// require_context_inner — TS requireWorkContext(scope) (route.ts:69) over
// HoldingWorkAuthorizer::execute (adapters/authorized_work.rs:547-567).
// SelectedAssignment only (no Exact read gate — ensure already gated).
// Extraction in-closure over public getters only (calendar_actor.rs:375-391
// pattern). Bind-check: closure must be Clone (captures one String); if the
// pinned toolchain rejects it, wrap the slug in Arc<String> and clone inside.
// ---------------------------------------------------------------------------

impl PgFrontActor {
    async fn require_context_inner(
        &self,
        holding_slug: &str,
        company_id: &str,
        scope: &FrontWorkspaceScope,
        destination: &str,
        headers: &HeaderMap,
    ) -> Result<FrontWorkContext, BusinessError> {
        let authorizer = self.authorizer(holding_slug)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(invalid_workspace());
        }
        let host = inbound.host().to_owned();
        let proof = inbound.into_proof();
        let (branch_slug, department_slug) = match scope {
            FrontWorkspaceScope::Holding { .. } => (None, None),
            FrontWorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
            FrontWorkspaceScope::Department { branch_slug, department_slug, .. } =>
                (branch_slug.clone(), Some(department_slug.clone())),
        };
        let workspace = HoldingWorkspaceRequest {
            company_id: CompanyId::new(company_id.to_owned())?,
            branch_slug, department_slug, expected: None, mutation: false,
        };
        let access = WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: None,
            destination: destination.to_owned(),
            api: true,
        };
        let holding_slug_owned = holding_slug.to_owned();
        authorizer.execute(&host, proof, workspace, access,
            move |_connection: &mut sqlx::PgConnection, actor: &AuthorizedWorkContext| {
                let selection = actor.selection();
                let lineage = selection.workspace();
                let assignment = selection.assignment();
                let work = FrontWorkContext {
                    holding_id: actor.holding_id().as_str().to_owned(),
                    holding_slug: holding_slug_owned.clone(),
                    company_id: lineage.company_id.as_str().to_owned(),
                    user_id: actor.user_id().as_str().to_owned(),
                    session_id: actor.session_id().as_str().to_owned(),
                    assignment_id: assignment.id.as_str().to_owned(),
                    assignment_role: assignment.role.clone(),
                    assignment_version: assignment.version,
                    branch_id: lineage.branch_id.as_ref().map(|v| v.as_str().to_owned()),
                    department_id: lineage.department_id.as_ref().map(|v| v.as_str().to_owned()),
                    expires_at: actor.expires_at(),
                    modules: actor.modules().to_vec(),
                    beta: actor.beta(),
                    permissions: actor.command_iam_metadata().permissions.clone(),
                    person_user_ids: actor
                        .command_iam_metadata()
                        .person_user_ids
                        .iter()
                        .map(|id| id.as_str().to_owned())
                        .collect(),
                };
                Box::pin(async move { Ok(work) })
            },
        ).await.map_err(|error| match error {
            PgTransactionError::Business(e) => e,
            PgTransactionError::Persistence(_) => front_actor_unavailable(),
        })
    }
}

// ---------------------------------------------------------------------------
// FrontActorPort impl. ensure = front-app.ts:42-66 (restore-retry once,
// auto-select options[0] revision ?? 0, swallow one WORK_CONTEXT_CHANGED,
// re-read; no options -> 403; still unselected -> 409).
// D5 OPEN: switcher select always remembers preference on change
// (account_switcher_postgres.rs:317-318); TS passes rememberPreference:false
// (front-app.ts:57, route.ts:207). Strict variant at bind:
// native_work_roles::execute(Select{remember:false}) — lead picks; either
// is safe unpinned, only composition-select is pin-parity. See REPORT.
// ---------------------------------------------------------------------------

impl FrontActorPort for PgFrontActor {
    fn brand<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
    ) -> FrontFuture<'a, Option<FrontBrand>> {
        Box::pin(async move {
            let brand = self.choices.front_company_brand(holding_slug, company_slug).await?;
            Ok(brand.map(|row| FrontBrand {
                holding_slug: holding_slug.to_owned(),
                company_id: row.id,
                company_slug: row.slug,
            }))
        })
    }

    fn role_state<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        app: FrontAppKind,
        location: &'a str,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontRoleState> {
        Box::pin(async move {
            let scope = resolve_front_scope(&self.choices, holding_slug, company_id, location).await?;
            self.role_state_inner(holding_slug, company_id, app, location, headers, &scope).await
        })
    }

    fn ensure_role<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        app: FrontAppKind,
        location: &'a str,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontRoleState> {
        Box::pin(async move {
            let scope = resolve_front_scope(&self.choices, holding_slug, company_id, location).await?;
            let mut state = self.role_state_inner(
                holding_slug, company_id, app, location, headers, &scope).await?;
            if state.selected_assignment_id.is_some() { return Ok(state); }
            self.restore_role(holding_slug, company_id, headers, &scope).await?;
            state = self.role_state_inner(
                holding_slug, company_id, app, location, headers, &scope).await?;
            if state.selected_assignment_id.is_some() { return Ok(state); }
            let assignment = state.options.first().cloned()
                .ok_or_else(front_access_denied)?;
            match self.select_role_native(
                holding_slug, company_id, &scope, headers,
                &assignment.id, assignment.version,
                state.selection.as_ref().map_or(0, |row| row.revision),
            ).await {
                Ok(()) => {}
                Err(e) if e.code == "WORK_CONTEXT_CHANGED" => {}
                Err(e) => return Err(e),
            }
            state = self.role_state_inner(
                holding_slug, company_id, app, location, headers, &scope).await?;
            if state.selected_assignment_id.is_none() {
                return Err(work_context_changed());
            }
            Ok(state)
        })
    }

    fn require_context<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        scope: &'a FrontWorkspaceScope,
        destination: &'a str,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontWorkContext> {
        Box::pin(async move {
            self.require_context_inner(holding_slug, company_id, scope, destination, headers).await
        })
    }

    fn select_role<'a>(
        &'a self,
        holding_slug: &'a str,
        company_id: &'a str,
        app: FrontAppKind,
        location: &'a str,
        state: &'a FrontRoleState,
        assignment_id: &'a str,
        assignment_version: i64,
        revision: i64,
        headers: &'a HeaderMap,
    ) -> FrontFuture<'a, FrontSelection> {
        Box::pin(async move {
            let scope = resolve_front_scope(&self.choices, holding_slug, company_id, location).await?;
            self.select_role_native(
                holding_slug, company_id, &scope, headers,
                assignment_id, assignment_version, revision,
            ).await?;
            let facts = self.switcher_front.front_facts(headers, &FrontRoleScope {
                holding: holding_slug.to_owned(),
                app: app.as_str().to_owned(),
                location: location.to_owned(),
                company_id: company_id.to_owned(),
            }).await?;
            front_selection_from_switcher(facts.selection.as_ref())
                .filter(|row| row.assignment_id.as_deref() == Some(assignment_id))
                .ok_or_else(work_context_changed)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(id: &str, version: i64) -> FrontRoleOptionFact {
        FrontRoleOptionFact { id: id.into(), role: "r".into(), version }
    }
    fn selection(id: Option<&str>, version: Option<i64>, expires_at: i64) -> FrontSelection {
        FrontSelection {
            assignment_id: id.map(str::to_owned),
            assignment_version: version, revision: 3, expires_at,
        }
    }

    #[test]
    fn selected_rule_expiry_and_version() {
        let options = vec![option("a1", 2)];
        // expires_at == now -> unselected (strict >).
        assert_eq!(selected_assignment_id(&options, Some(&selection(Some("a1"), Some(2), 100)), 100), None);
        assert_eq!(selected_assignment_id(&options, Some(&selection(Some("a1"), Some(2), 101)), 100), Some("a1".into()));
        assert_eq!(selected_assignment_id(&options, Some(&selection(Some("a1"), Some(1), 101)), 100), None);
        assert_eq!(selected_assignment_id(&options, Some(&selection(None, None, 101)), 100), None);
        assert_eq!(selected_assignment_id(&options, None, 100), None);
    }

    #[test]
    fn hint_sets_requested_company_without_mutating_caller() {
        let mut headers = HeaderMap::new();
        headers.insert("x-custom", HeaderValue::from_static("keep"));
        let hinted = headers_with_company_hint(&headers, "co-1");
        assert_eq!(hinted.get("x-erpx-requested-company").unwrap(), "co-1");
        assert!(headers.get("x-erpx-requested-company").is_none());
        assert_eq!(hinted.get("x-custom").unwrap(), "keep");
    }

    #[test]
    fn switcher_selection_null_mapping() {
        let row = SwitcherFrontSelection {
            assignment_id: String::new(), assignment_version: 0, revision: 7, expires_at: 9,
        };
        let mapped = front_selection_from_switcher(Some(&row)).expect("row");
        assert_eq!(mapped.assignment_id, None);
        assert_eq!(mapped.assignment_version, None);
        assert_eq!(mapped.revision, 7);
    }
}
