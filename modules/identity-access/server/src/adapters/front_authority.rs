//! Owner Pg executors for the Front catch-all authority legs
//! (`frontRoleState` / `ensureFrontRole` reads, `selectWorkRole`,
//! `requireWorkContext`, `currentSession`, native session preference),
//! mirroring the retained TypeScript front-app service over the same
//! owner readers the native work-role transport uses:
//! `HoldingWorkContextInspector::with_account_work` +
//! `read_account_work_roles` capture, `CurrentAccountWorkRoles::select`,
//! `read_account_work_presentation`, and the composition-bound
//! `SessionPreferenceCommandPort` for the preference transaction.
//!
//! Front option filtering stays with the caller (work-projection
//! `front_role_options`); this module returns raw verified facts only.
//! Role selection writes the Workflow audit row exactly like the native
//! transport; the work-role preference *lock* and saved-choice read
//! stay with Work Projection (the restore executor takes the saved
//! choice as an input fact), and preference *remember* is never
//! applied here because both retained Front select paths pass
//! `rememberPreference: false` (the restore path is `restoring`, which
//! the native transport also excludes from remember).
use super::account_holding_bindings::ConfiguredHoldingRegistry;
use super::deployment_edition::PgDeploymentEditionReader;
use crate::adapters::account_inbound_http::parse_inbound_account_request;
use crate::adapters::account_work_roles::{
    lock_account_work_roles, read_account_work_roles, CurrentAccountWorkRoles,
    RetainedAccountWorkSelection,
};
use crate::adapters::authorized_work::HoldingWorkSourcePreparation;
use crate::adapters::holding_work_context::HoldingAccountWorkScope;
use crate::adapters::native_r3_account_quick_access_postgres::{
    preference_audience, PgQuickAccessAccess, PgQuickAccessSession, QuickAccessHoldingEntry,
    QuickAccessVerifiedSession, QuickAccessWorkSources, QUICK_ACCESS_COMPANY_IDS_SQL,
};
use crate::adapters::private_session_preferences_http::{
    SessionPreferenceActor, SessionPreferenceChange, SessionPreferenceCommand,
    SessionPreferenceCommandPort, SessionPreferenceScope,
};
use crate::domain::account_auth::AccountPolicy;
use crate::domain::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition,
};
use crate::domain::work_context::{HoldingWorkspaceRequest, WorkScopeKind};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_workflow_server::public::work_role_audit::{
    lock_work_role_audit_sources, write_work_role_selection_audit, PgWorkRoleSelectionAuditSource,
    WorkRoleSelectionAudit,
};
use serde_json::{json, Value};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_ACCESS_UNAVAILABLE",
            "Unable to read current account access.",
        ),
    }
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_QUICK_ACCESS_CONFIGURATION_INVALID",
        "Use exact distinct Holding entries.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn workspace_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "Workspace not found.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your access or work role changed. Review and choose again.",
    )
}

/// One verified assignment row (`WorkAssignment` subset the Front
/// option filter reads). `scope_kind` is the retained wire spelling;
/// captured assignments only ever carry holding/branch/department.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontAssignmentFact {
    pub id: String,
    pub role: String,
    pub company_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub version: i64,
}

/// Stored selection subset (`ActiveWorkSelection`).
#[derive(Clone, Debug, PartialEq)]
pub struct FrontSelectionFact {
    pub assignment_id: Option<String>,
    pub assignment_version: Option<i64>,
    pub revision: i64,
    pub expires_at: i64,
}

/// Resolved workspace lineage subset (node ids, not slugs).
#[derive(Clone, Debug, PartialEq)]
pub struct FrontWorkspaceFact {
    /// `holding` / `branch` / `department` by lineage presence.
    pub kind: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Verified account-access read (`requireAccountAccess` + selection).
#[derive(Clone, Debug, PartialEq)]
pub struct FrontAccessFacts {
    pub access_user_id: String,
    pub access_session_id: String,
    pub access_expires_at: i64,
    pub assignments: Vec<FrontAssignmentFact>,
    pub selection: Option<FrontSelectionFact>,
    pub workspace: FrontWorkspaceFact,
}

/// Verified selected-work actor facts (`requireWorkContext` subset the
/// Front catch-all reads). `authority` is `{sessionId, revision,
/// assignmentVersion}` and `iam` is the native presentation shape,
/// both exactly as the retained native read model exposed them.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontActorFacts {
    pub user_id: String,
    pub session_id: String,
    pub holding_id: String,
    pub holding_slug: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    pub authority: Value,
    pub iam: Value,
    pub deployment_edition: PermissionEdition,
}

/// One validated quick-access change.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontPreferenceChange {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub request_key: String,
}

/// Native session-preference scope + optional change, as the retained
/// relay posted it. `host` drives audience resolution; a caller boxed
/// `audience` is accepted for trait parity but the executor derives
/// the audience from the verified host policy, never from the caller.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontPreferenceFacts {
    pub user_id: String,
    pub session_id: String,
    pub host: Option<String>,
    pub audience: Option<String>,
    pub surface: String,
    pub context_key: String,
    pub available_ids: Vec<String>,
    pub change: Option<FrontPreferenceChange>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrontPreferenceReply {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

/// Reply of a successful selection write.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontSelectReply {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
}

/// Write sources for selection transactions: the account-work lock in
/// write mode plus the Workflow audit lock, in the native transport's
/// order. (The transport also locks `work_role_preferences`; that table
/// is Work Projection-owned and no Front write path remembers a
/// preference, so the lock is waived here — see module docs.)
#[derive(Clone)]
struct FrontWriteSources;

impl HoldingWorkSourcePreparation for FrontWriteSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(connection, true).await?;
            lock_work_role_audit_sources(connection).await
        })
    }
}

/// Read sources for the selected-work presentation read, in the native
/// transport's order (work lock, then presentation locks, then audit).
#[derive(Clone)]
struct FrontContextSources;

impl HoldingWorkSourcePreparation for FrontContextSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(connection, true).await?;
            super::account_work_presentation::lock_account_work_presentation_sources(connection)
                .await?;
            lock_work_role_audit_sources(connection).await
        })
    }
}

struct AuditSource<'a> {
    selection: &'a RetainedAccountWorkSelection,
    scope: &'a HoldingAccountWorkScope,
    clock: &'a (dyn Clock + Sync),
    facts: WorkRoleSelectionAudit,
}

impl PgWorkRoleSelectionAuditSource for AuditSource<'_> {
    fn facts(&self) -> &WorkRoleSelectionAudit {
        &self.facts
    }
    async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.selection
            .require_current(c, self.scope, self.clock.now().get())
            .await
    }
}

async fn write_audit(
    c: &mut PgConnection,
    scope: &HoldingAccountWorkScope,
    clock: &(dyn Clock + Sync),
    selected: &RetainedAccountWorkSelection,
    restoring: bool,
    now: i64,
) -> Result<(), Error> {
    if !selected.changed() {
        return Ok(());
    }
    let facts = WorkRoleSelectionAudit {
        id: uuid::Uuid::new_v4().to_string(),
        command_id: uuid::Uuid::new_v4().to_string(),
        user_id: scope.request().user_id.as_str().into(),
        assignment_id: selected.chosen().assignment().id.as_str().into(),
        company_id: scope.request().company_id.as_str().into(),
        revision: selected
            .current()
            .selection()
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Conflict,
                    "WORK_CONTEXT_CHANGED",
                    "Your access or work role changed. Review and choose again.",
                )
            })?
            .revision,
        restoring,
        created_at: now,
        authority: selected.audit_authority(),
    };
    let retained = write_work_role_selection_audit(
        c,
        &AuditSource {
            selection: selected,
            scope,
            clock,
            facts,
        },
    )
    .await?;
    sqlx::raw_sql("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *c)
        .await?;
    selected
        .require_current(c, scope, clock.now().get())
        .await?;
    retained.require_current(c).await
}

fn facts_of(scope: &HoldingAccountWorkScope, roles: &CurrentAccountWorkRoles) -> FrontAccessFacts {
    let request = scope.request();
    let workspace = roles.workspace();
    let assignments = roles
        .choices()
        .map(|choice| {
            let a = choice.assignment();
            FrontAssignmentFact {
                id: a.id.as_str().into(),
                role: a.role.clone(),
                company_id: a.company_id.as_str().into(),
                scope_kind: match a.scope_kind {
                    WorkScopeKind::Holding => "holding".into(),
                    WorkScopeKind::Branch => "branch".into(),
                    WorkScopeKind::Department => "department".into(),
                },
                scope_node_id: a.scope_node_id.as_ref().map(|n| n.as_str().into()),
                version: a.version,
            }
        })
        .collect();
    let kind = if workspace.department_id.is_some() {
        "department"
    } else if workspace.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    };
    FrontAccessFacts {
        access_user_id: request.user_id.as_str().into(),
        access_session_id: request.session_id.as_str().into(),
        access_expires_at: request.session_expires_at,
        assignments,
        selection: roles.selection().map(|s| FrontSelectionFact {
            assignment_id: s.assignment_id.as_ref().map(|id| id.as_str().into()),
            assignment_version: s.assignment_version,
            revision: s.revision,
            expires_at: s.expires_at,
        }),
        workspace: FrontWorkspaceFact {
            kind: kind.into(),
            company_id: workspace.company_id.as_str().into(),
            branch_id: workspace.branch_id.as_ref().map(|n| n.as_str().into()),
            department_id: workspace.department_id.as_ref().map(|n| n.as_str().into()),
        },
    }
}

/// Restore plan, mirroring `initial_work_role(RestoreSaved, …)`: a
/// current selection row (even with null assignment fields) is always
/// preserved; otherwise the saved preference selects only when it
/// exactly matches a current choice id+version.
fn restore_plan<'a>(
    has_current_row: bool,
    saved: Option<&'a (String, i64)>,
    choices: &'a [(String, i64)],
) -> Option<&'a (String, i64)> {
    if has_current_row {
        return None;
    }
    saved.filter(|saved| choices.contains(saved))
}

/// Front authority executor over the registered Holding entries:
/// verified session + account access reads, selection writes with
/// Workflow audit, selected-work presentation, and the native
/// session-preference transaction.
pub struct PgFrontAuthority {
    policy: Arc<AccountPolicy>,
    clock: Arc<dyn Clock + Send + Sync>,
    session: Arc<PgQuickAccessSession>,
    by_slug: BTreeMap<String, QuickAccessHoldingEntry>,
    preferences: Arc<dyn SessionPreferenceCommandPort>,
}

impl PgFrontAuthority {
    /// One-call binding from the registered pools: `(slug, host,
    /// holding_id, holding pool)` per holding beside the Control pool.
    pub fn bind(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        entries: Vec<(String, String, String, DatabasePool)>,
        preferences: Arc<dyn SessionPreferenceCommandPort>,
    ) -> Result<Self, BusinessError> {
        let session = Arc::new(PgQuickAccessSession::with_clock(
            control.clone(),
            policy.clone(),
            holdings.clone(),
            clock.clone(),
        ));
        let mut holding_entries = Vec::with_capacity(entries.len());
        for (slug, host, holding_id, pool) in entries {
            let id = HoldingId::new(holding_id.clone()).map_err(|_| configuration_invalid())?;
            let inspector = PgQuickAccessAccess::inspector(
                control.clone(),
                pool.clone(),
                id,
                &policy,
                clock.clone(),
                holdings.clone(),
            )?;
            holding_entries.push(QuickAccessHoldingEntry {
                slug,
                host,
                holding_id,
                pool,
                inspector,
            });
        }
        Self::with_parts(policy, clock, session, holding_entries, preferences)
    }

    pub fn with_parts(
        policy: Arc<AccountPolicy>,
        clock: Arc<dyn Clock + Send + Sync>,
        session: Arc<PgQuickAccessSession>,
        entries: Vec<QuickAccessHoldingEntry>,
        preferences: Arc<dyn SessionPreferenceCommandPort>,
    ) -> Result<Self, BusinessError> {
        let mut by_slug = BTreeMap::new();
        for entry in entries {
            if entry.slug.is_empty() || entry.host.is_empty() || entry.holding_id.is_empty() {
                return Err(configuration_invalid());
            }
            if by_slug.insert(entry.slug.clone(), entry).is_some() {
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            policy,
            clock,
            session,
            by_slug,
            preferences,
        })
    }

    fn entry(&self, holding_slug: &str) -> Result<&QuickAccessHoldingEntry, BusinessError> {
        self.by_slug
            .get(holding_slug)
            .ok_or_else(workspace_not_found)
    }

    /// `currentSession`: cookie proof verified on Control for the
    /// presented host audience (`parse_inbound_account_request` +
    /// `verify_session_in_transaction`), parse/authority errors verbatim.
    pub async fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<QuickAccessVerifiedSession, BusinessError> {
        self.session.session(headers).await
    }

    pub fn now(&self) -> i64 {
        self.session.now()
    }

    fn verified_proof(
        &self,
        headers: &HeaderMap,
    ) -> Result<crate::application::account_ports::DeviceProof, BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let proof = inbound.into_proof();
        if proof.active.is_none() {
            return Err(unauthenticated());
        }
        Ok(proof)
    }

    fn workspace_request(
        company_id: &str,
        branch_slug: Option<String>,
        department_slug: Option<String>,
        mutation: bool,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        Ok(HoldingWorkspaceRequest {
            company_id: CompanyId::new(company_id.to_owned()).map_err(|_| changed())?,
            branch_slug,
            department_slug,
            expected: None,
            mutation,
        })
    }

    /// `requireAccountAccess(scope, {companyId})` + selection read
    /// (`frontRoleState` raw facts). Zero active choices keeps the
    /// capture's `WORKSPACE_UNAVAILABLE`, exactly like the native
    /// `access` mode the retained service consumed.
    pub async fn role_state(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        company_id: &str,
        branch_slug: Option<String>,
        department_slug: Option<String>,
    ) -> Result<FrontAccessFacts, BusinessError> {
        let entry = self.entry(holding_slug)?;
        let proof = self.verified_proof(headers)?;
        self.session.session(headers).await?;
        let request = Self::workspace_request(company_id, branch_slug, department_slug, false)?;
        let now = self.now();
        entry
            .inspector
            .with_account_work(
                &entry.host,
                proof,
                request,
                QuickAccessWorkSources,
                move |connection, scope| {
                    Box::pin(async move {
                        let roles = read_account_work_roles(connection, scope, now, false).await?;
                        Ok(facts_of(scope, &roles))
                    })
                },
            )
            .await
            .map_err(business)
    }

    /// `selectWorkRole` write (never remembers a preference): the
    /// assignment must still be a current choice
    /// (`ASSIGNMENT_UNAVAILABLE`, as the native select answered), the
    /// revision CAS is the capture select's, and a changed selection
    /// writes the Workflow audit row in the same unit.
    #[allow(clippy::too_many_arguments)]
    pub async fn select_role(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        company_id: &str,
        branch_slug: Option<String>,
        department_slug: Option<String>,
        assignment_id: &str,
        assignment_version: i64,
        revision: i64,
    ) -> Result<FrontSelectReply, BusinessError> {
        let entry = self.entry(holding_slug)?;
        let proof = self.verified_proof(headers)?;
        self.session.session(headers).await?;
        let request = Self::workspace_request(company_id, branch_slug, department_slug, true)?;
        let clock = self.session_clock();
        let assignment_id = assignment_id.to_owned();
        let now = self.now();
        entry
            .inspector
            .with_account_work(
                &entry.host,
                proof,
                request,
                FrontWriteSources,
                move |connection, scope| {
                    let clock = clock.clone();
                    let assignment_id = assignment_id.clone();
                    Box::pin(async move {
                        let before = read_account_work_roles(connection, scope, now, false).await?;
                        let choice = before
                            .choices()
                            .find(|c| c.assignment().id.as_str() == assignment_id)
                            .ok_or_else(|| {
                                BusinessError::new(
                                    FailureKind::Forbidden,
                                    "ASSIGNMENT_UNAVAILABLE",
                                    "Choose one of your active assignments.",
                                )
                            })?;
                        if choice.assignment().version != assignment_version {
                            return Err(changed().into());
                        }
                        let version = choice.assignment().version;
                        let id = choice.assignment().id.clone();
                        let selected = before
                            .select(connection, scope, &id, version, revision, now)
                            .await?;
                        write_audit(connection, scope, clock.as_ref(), &selected, false, now)
                            .await?;
                        let revision = selected
                            .current()
                            .selection()
                            .map(|s| s.revision)
                            .ok_or_else(changed)?;
                        Ok(FrontSelectReply {
                            assignment_id: assignment_id.clone(),
                            assignment_version: version,
                            revision,
                        })
                    })
                },
            )
            .await
            .map_err(business)
    }

    fn session_clock(&self) -> Arc<dyn Clock + Send + Sync> {
        self.clock.clone()
    }

    /// `restoreWorkSelection` write: when no selection row exists and
    /// the saved preference (read by the Work Projection owner) still
    /// matches a current choice, select it as a restore (audited,
    /// never remembered); otherwise leave the selection untouched.
    /// Returns the post-restore access facts.
    #[allow(clippy::too_many_arguments)]
    pub async fn restore(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        company_id: &str,
        branch_slug: Option<String>,
        department_slug: Option<String>,
        saved: Option<(String, i64)>,
    ) -> Result<FrontAccessFacts, BusinessError> {
        let entry = self.entry(holding_slug)?;
        let proof = self.verified_proof(headers)?;
        self.session.session(headers).await?;
        let request = Self::workspace_request(company_id, branch_slug, department_slug, true)?;
        let clock = self.session_clock();
        let now = self.now();
        entry
            .inspector
            .with_account_work(
                &entry.host,
                proof,
                request,
                FrontWriteSources,
                move |connection, scope| {
                    let clock = clock.clone();
                    let saved = saved.clone();
                    Box::pin(async move {
                        let before = read_account_work_roles(connection, scope, now, false).await?;
                        let choices: Vec<(String, i64)> = before
                            .choices()
                            .map(|c| {
                                (
                                    c.assignment().id.as_str().to_owned(),
                                    c.assignment().version,
                                )
                            })
                            .collect();
                        let Some((id, version)) =
                            restore_plan(before.selection().is_some(), saved.as_ref(), &choices)
                        else {
                            before.require_current(connection, scope, now).await?;
                            return Ok(facts_of(scope, &before));
                        };
                        let id = AssignmentId::new(id.clone()).map_err(|_| changed())?;
                        let version = *version;
                        let selected = before
                            .select_restoring(connection, scope, &id, version, 0, now)
                            .await?;
                        write_audit(connection, scope, clock.as_ref(), &selected, true, now)
                            .await?;
                        Ok(facts_of(scope, selected.current()))
                    })
                },
            )
            .await
            .map_err(business)
    }

    async fn discover_company(
        &self,
        entry: &QuickAccessHoldingEntry,
        user_id: &str,
    ) -> Result<String, BusinessError> {
        let user_id = user_id.to_owned();
        let now = self.now();
        let companies = PgUnitOfWork::new(entry.pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    Ok(
                        sqlx::query_scalar::<_, String>(QUICK_ACCESS_COMPANY_IDS_SQL)
                            .bind(user_id)
                            .bind(now)
                            .fetch_all(&mut *connection)
                            .await?,
                    )
                })
            })
            .await
            .map_err(business)?;
        match companies.as_slice() {
            [only] => Ok(only.clone()),
            _ => Err(changed()),
        }
    }

    /// `requireWorkContext(scope)`: verified access read plus the
    /// selected-work presentation in one unit. Company resolution
    /// mirrors the quick-access access read: an explicit company wins,
    /// otherwise exactly one active company must be discoverable.
    #[allow(clippy::too_many_arguments)]
    pub async fn work_context(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        company_id: Option<&str>,
        branch_slug: Option<String>,
        department_slug: Option<String>,
        destination: &str,
        api: bool,
    ) -> Result<FrontActorFacts, BusinessError> {
        let entry = self.entry(holding_slug)?;
        let proof = self.verified_proof(headers)?;
        let verified = self.session.session(headers).await?;
        let company_id = match company_id {
            Some(company) => company.to_owned(),
            None => self.discover_company(entry, &verified.user_id).await?,
        };
        let request = Self::workspace_request(&company_id, branch_slug, department_slug, false)?;
        let destination = destination.to_owned();
        let holding_slug_owned = holding_slug.to_owned();
        let now = self.now();
        entry
            .inspector
            .with_account_work(
                &entry.host,
                proof,
                request,
                FrontContextSources,
                move |connection, scope| {
                    let destination = destination.clone();
                    let holding_slug = holding_slug_owned.clone();
                    Box::pin(async move {
                        work_context_in(connection, scope, &holding_slug, &destination, api, now)
                            .await
                    })
                },
            )
            .await
            .map_err(business)
    }

    /// Native session-preference read/save (`nativeSessionPreference`):
    /// the audience is derived from the presented host through the
    /// Account policy (the Rust `ssoAudienceForHost`), the relay's
    /// 8 KB payload bound is enforced before the command, and the
    /// composition-bound port re-verifies session authority inside its
    /// transaction.
    pub async fn preference(
        &self,
        facts: FrontPreferenceFacts,
    ) -> Result<FrontPreferenceReply, BusinessError> {
        let audience = facts
            .host
            .as_deref()
            .and_then(|host| self.policy.audience(host))
            .map(|derived| preference_audience(&derived))
            .or_else(|| facts.audience.clone());
        let actor = SessionPreferenceActor {
            user_id: facts.user_id.clone(),
            session_id: facts.session_id.clone(),
            audience,
            environment: None,
            verified_recipient: false,
            email: None,
        };
        let scope = SessionPreferenceScope {
            surface: facts.surface.clone(),
            context_key: facts.context_key.clone(),
            available_ids: facts.available_ids.clone(),
        };
        let command = match &facts.change {
            Some(change) => {
                let payload = json!({
                    "surface": facts.surface,
                    "contextKey": facts.context_key,
                    "availableIds": facts.available_ids,
                    "pinnedIds": change.pinned_ids,
                    "expectedVersion": change.expected_version,
                    "requestKey": change.request_key,
                });
                if serde_json::to_vec(&payload)
                    .map(|bytes| bytes.len())
                    .unwrap_or(usize::MAX)
                    > 8192
                {
                    return Err(BusinessError::new(
                        FailureKind::InvalidInput,
                        "REQUEST_TOO_LARGE",
                        "This request is too large.",
                    ));
                }
                SessionPreferenceCommand::Save(
                    scope,
                    SessionPreferenceChange {
                        pinned_ids: change.pinned_ids.clone(),
                        expected_version: change.expected_version,
                        request_key: change.request_key.clone(),
                    },
                )
            }
            None => SessionPreferenceCommand::Read(scope),
        };
        let result = self.preferences.execute(actor, command).await?;
        Ok(FrontPreferenceReply {
            pinned_ids: result.pinned_ids,
            version: result.version,
        })
    }
}

async fn work_context_in(
    connection: &mut PgConnection,
    scope: &HoldingAccountWorkScope,
    holding_slug: &str,
    destination: &str,
    api: bool,
    now: i64,
) -> Result<FrontActorFacts, Error> {
    let roles = read_account_work_roles(connection, scope, now, false).await?;
    let request = scope.request();
    let selection = roles.selection();
    let Some(selection) = selection.filter(|s| s.assignment_id.is_some()) else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_REQUIRED",
            "Choose a work role to continue.",
        )
        .into());
    };
    let assignment_id = selection.assignment_id.clone().ok_or_else(changed)?;
    let role_choice = roles
        .choices()
        .find(|c| {
            c.assignment().id.as_str() == assignment_id.as_str()
                && Some(c.assignment().version) == selection.assignment_version
        })
        .cloned();
    let valid = selection.expires_at > now
        && roles.eligible().any(|c| {
            c.assignment().id.as_str() == assignment_id.as_str()
                && Some(c.assignment().version) == selection.assignment_version
        });
    let Some(role_choice) = role_choice.filter(|_| valid) else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_UNAVAILABLE",
            "Your selected role no longer covers this workspace. Choose an available role.",
        )
        .into());
    };
    let presentation = super::account_work_presentation::read_account_work_presentation(
        connection,
        scope,
        destination,
        api,
        now,
    )
    .await?;
    let iam = presentation.iam;
    for value in [
        Some(iam.role_revision),
        Some(iam.identity_version),
        iam.hr_appointment_version,
        iam.emergency_until,
        iam.fresh_until,
        Some(presentation.context.expires_at()),
    ]
    .into_iter()
    .flatten()
    {
        if !(0..=9_007_199_254_740_991).contains(&value) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "ACCOUNT_ACCESS_UNAVAILABLE",
                "The Work rendering exceeds this bounded read.",
            )
            .into());
        }
    }
    let workspace = roles.workspace();
    let deployment_edition = PgDeploymentEditionReader::new(&mut *connection)
        .company_deployment_edition(workspace.company_id.as_str())
        .await?
        .edition;
    let mut iam_value = json!({
        "roleRevision": iam.role_revision,
        "identityVersion": iam.identity_version,
        "permissions": iam.permissions,
        "grantablePermissions": iam.grantable_permissions,
        "principalId": iam.principal_id,
        "personId": iam.person_id.as_ref().map(|id| id.as_str().to_owned()),
        "personUserIds": iam
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect::<Vec<_>>(),
        "emergencyUntil": iam.emergency_until,
        "freshUntil": iam.fresh_until,
    });
    if let Some(version) = iam.hr_appointment_version {
        iam_value["hrAppointmentVersion"] = json!(version);
    }
    Ok(FrontActorFacts {
        user_id: request.user_id.as_str().into(),
        session_id: request.session_id.as_str().into(),
        holding_id: request.holding_id.as_str().into(),
        holding_slug: holding_slug.to_owned(),
        company_id: workspace.company_id.as_str().into(),
        branch_id: workspace.branch_id.as_ref().map(|n| n.as_str().into()),
        department_id: workspace.department_id.as_ref().map(|n| n.as_str().into()),
        assignment_id: assignment_id.as_str().into(),
        role: role_choice.assignment().role.clone(),
        authority: json!({
            "sessionId": request.session_id.as_str(),
            "revision": selection.revision,
            "assignmentVersion": selection.assignment_version,
        }),
        iam: iam_value,
        deployment_edition,
    })
}

/// Exact Front catalogue predicate (`hasPermission` in
/// `platform-contracts/permissions`): live availability, permitted
/// workspace scope, identity-based presence, then the current IAM
/// permission list — falling back to the definition's role list only
/// when the actor carries no permission list at all.
pub fn front_has_permission(
    catalog: &PermissionCatalog,
    user_id: &str,
    role: &str,
    workspace_kind: &str,
    iam_permissions: Option<&[String]>,
    permission: &str,
) -> bool {
    front_has_permission_in_edition(
        catalog,
        user_id,
        role,
        workspace_kind,
        iam_permissions,
        permission,
        PermissionEdition::Community,
    )
}
pub fn front_has_permission_in_edition(
    catalog: &PermissionCatalog,
    user_id: &str,
    role: &str,
    workspace_kind: &str,
    iam_permissions: Option<&[String]>,
    permission: &str,
    deployment: PermissionEdition,
) -> bool {
    let Some(definition) = catalog.definition(permission) else {
        return false;
    };
    if definition.availability != PermissionAvailability::Live {
        return false;
    }
    if !definition.edition.admits(deployment) {
        return false;
    }
    if let Some(scopes) = &definition.permitted_scopes
        && !scopes.iter().any(|scope| scope == workspace_kind) {
            return false;
        }
    if definition.identity_based {
        return !user_id.is_empty();
    }
    match iam_permissions {
        Some(permissions) => permissions.iter().any(|held| held == permission),
        None => definition.roles.iter().any(|held| held == role),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::permission_catalog::{PermissionEdition, PermissionMetadata, PermissionNamespace};

    fn meta(
        id: &str,
        availability: PermissionAvailability,
        roles: &[&str],
        permitted_scopes: Option<&[&str]>,
        identity_based: bool,
    ) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "test".to_owned(),
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: permitted_scopes
                .map(|scopes| scopes.iter().map(|s| (*s).to_owned()).collect()),
            identity_based,
            edition: PermissionEdition::Community,
        }
    }

    #[test]
    fn restore_plan_preserves_current_row_and_requires_exact_saved_match() {
        let choices = vec![("a-1".to_owned(), 2), ("a-2".to_owned(), 1)];
        let saved = ("a-1".to_owned(), 2);
        // A current row (even unselected fields) is always preserved.
        assert_eq!(restore_plan(true, Some(&saved), &choices), None);
        assert_eq!(restore_plan(false, Some(&saved), &choices), Some(&saved));
        // Version mismatch or unknown id restores nothing.
        assert_eq!(
            restore_plan(false, Some(&("a-1".to_owned(), 1)), &choices),
            None
        );
        assert_eq!(
            restore_plan(false, Some(&("a-9".to_owned(), 1)), &choices),
            None
        );
        assert_eq!(restore_plan(false, None, &choices), None);
    }

    #[test]
    fn restore_plan_restores_current_saved_choice_and_rejects_revoked_saved_choice() {
        let current = vec![("a-br1".to_owned(), 1), ("a-br2".to_owned(), 1)];
        let saved = ("a-br2".to_owned(), 1);
        assert_eq!(
            restore_plan(false, Some(&saved), &current),
            Some(&saved)
        );
        let after_revocation = vec![("a-br1".to_owned(), 1)];
        assert_eq!(restore_plan(false, Some(&saved), &after_revocation), None);
        let after_version_bump = vec![("a-br1".to_owned(), 1), ("a-br2".to_owned(), 2)];
        assert_eq!(
            restore_plan(false, Some(&saved), &after_version_bump),
            None
        );
    }

    #[test]
    fn has_permission_mirrors_ts_catalogue_rules() {
        let catalog = PermissionCatalog::new(vec![
            meta(
                "pos.read",
                PermissionAvailability::Live,
                &["cashier"],
                None,
                false,
            ),
            meta(
                "pos.sell",
                PermissionAvailability::Live,
                &["cashier"],
                Some(&["branch", "holding"]),
                false,
            ),
            meta(
                "pms.audit",
                PermissionAvailability::Preview,
                &["manager"],
                None,
                false,
            ),
            meta(
                "profile.read",
                PermissionAvailability::Live,
                &[],
                None,
                true,
            ),
        ])
        .unwrap();

        // Permission list present: membership decides, role list ignored.
        assert!(front_has_permission(
            &catalog,
            "u-1",
            "nobody",
            "holding",
            Some(&["pos.read".to_owned()]),
            "pos.read"
        ));
        assert!(!front_has_permission(
            &catalog,
            "u-1",
            "cashier",
            "holding",
            Some(&[]),
            "pos.read"
        ));
        // No permission list: the definition role fallback decides.
        assert!(front_has_permission(
            &catalog, "u-1", "cashier", "holding", None, "pos.read"
        ));
        assert!(!front_has_permission(
            &catalog, "u-1", "manager", "holding", None, "pos.read"
        ));
        // Permitted scopes gate before membership.
        assert!(!front_has_permission(
            &catalog,
            "u-1",
            "cashier",
            "department",
            Some(&["pos.sell".to_owned()]),
            "pos.sell"
        ));
        assert!(front_has_permission(
            &catalog,
            "u-1",
            "cashier",
            "branch",
            Some(&["pos.sell".to_owned()]),
            "pos.sell"
        ));
        // Preview availability never grants.
        assert!(!front_has_permission(
            &catalog,
            "u-1",
            "manager",
            "holding",
            Some(&["pms.audit".to_owned()]),
            "pms.audit"
        ));
        // Identity-based needs only a presented user id.
        assert!(front_has_permission(
            &catalog,
            "u-1",
            "anyone",
            "holding",
            Some(&[]),
            "profile.read"
        ));
        assert!(!front_has_permission(
            &catalog,
            "",
            "anyone",
            "holding",
            Some(&[]),
            "profile.read"
        ));
        // Unknown permission never grants.
        assert!(!front_has_permission(
            &catalog,
            "u-1",
            "cashier",
            "holding",
            Some(&["pos.read".to_owned()]),
            "unknown.permission"
        ));
    }

    #[test]
    fn front_has_permission_in_edition_denies_enterprise_in_community() {
        let mut enterprise = meta(
            "enterprise.read",
            PermissionAvailability::Live,
            &["holding_owner"],
            None,
            false,
        );
        enterprise.edition = PermissionEdition::Enterprise;
        let mut enterprise_identity = meta(
            "enterprise.profile.read",
            PermissionAvailability::Live,
            &[],
            None,
            true,
        );
        enterprise_identity.edition = PermissionEdition::Enterprise;
        let catalog = PermissionCatalog::new(vec![
            meta(
                "community.read",
                PermissionAvailability::Live,
                &["cashier"],
                None,
                false,
            ),
            enterprise,
            enterprise_identity,
        ])
        .unwrap();
        let held = Some(&["enterprise.read".to_owned(), "community.read".to_owned()][..]);
        assert!(!front_has_permission_in_edition(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            held,
            "enterprise.read",
            PermissionEdition::Community,
        ));
        assert!(!front_has_permission(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            held,
            "enterprise.read"
        ));
        assert!(front_has_permission_in_edition(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            held,
            "enterprise.read",
            PermissionEdition::Enterprise,
        ));
        assert!(front_has_permission_in_edition(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            held,
            "community.read",
            PermissionEdition::Community,
        ));
        assert!(front_has_permission_in_edition(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            held,
            "community.read",
            PermissionEdition::Enterprise,
        ));
        assert!(!front_has_permission_in_edition(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            None,
            "enterprise.read",
            PermissionEdition::Community,
        ));
        assert!(front_has_permission_in_edition(
            &catalog,
            "u-1",
            "holding_owner",
            "holding",
            None,
            "enterprise.read",
            PermissionEdition::Enterprise,
        ));
        assert!(!front_has_permission_in_edition(
            &catalog,
            "u-1",
            "anyone",
            "holding",
            Some(&[]),
            "enterprise.profile.read",
            PermissionEdition::Community,
        ));
        assert!(front_has_permission_in_edition(
            &catalog,
            "u-1",
            "anyone",
            "holding",
            Some(&[]),
            "enterprise.profile.read",
            PermissionEdition::Enterprise,
        ));
    }
}
