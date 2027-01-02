//! Self-contained L02 Leave composition slice.
//!
//! It mounts the owner `leave/summary` read with one real People Payroll Pg
//! reader per registered Holding pool and the six owner `leave-requests`
//! templates. `mount` registers one authorizer-backed backend per Holding
//! with a Company binding: `detail`/`command` parse the Account proof from
//! the request headers, resolve the sealed work context through
//! `HoldingWorkAuthorizer` (selected assignment; canonical headers required
//! for mutations), and run the owner command core on that authorizer
//! connection with a `WorkforceCommandActor` minted from the resolved
//! context (role, catalogue-filtered permissions, SHA-256 work-context hash
//! over the selection facts, selection expiry). The header-derived
//! `LeaveActor` is cross-checked against the proven session user and
//! assignment. Owner permission checks (`leave.self`/`people.manage`/
//! `leave.evidence.read`, approval visibility) stay in the owner domain.
//! `ScopedBackend` consults the registry for `actor`, `detail` and `command`
//! (resolving the Holding slug from the actor Company); `actor`/`history`
//! keep the header/summary paths so the paged list and summary history are
//! unchanged. With no registration the backend fails closed; no session or
//! permission is minted from headers and no TypeScript SQL or fallback is
//! added. Workflow approval writes are injected here
//! (`WorkflowLeaveApprovalPort` forwarding 1:1 to the landed Workflow
//! owner ports) alongside Files evidence binding (the Files leave
//! binder via `LeaveEvidenceFilesBind`), so a decision with draft
//! evidence sets freezes them in the same unit before the workflow step.
//! The `leave/admin` router mounts alongside: its six administration
//! reads and the `administerLeave` command (`PgLeaveAdminCommand`) run
//! on real People Payroll Pg (`LeaveAdminPorts::with_pg`). The HTTP
//! `leave.policy.manage` header gate stands in for the sealed
//! purchase/authority boundary (see owner `postgres` docs); a cross-era
//! replay of a TypeScript-era receipt answers `IDEMPOTENCY_CONFLICT`.
//!
//! Lead integration line:
//!
//! `router = crate::leave_requests::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience, SystemAccountClock,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_files_server::public::leave_evidence::{
    LeaveEvidenceBindingInput, bind_leave_evidence,
};
use erpx_people_payroll_server::public::native_r3_leave_requests::{
    LeaveActor, LeaveCommand, LeaveCommandKind, LeaveCommandOn, LeaveEvidenceBinding,
    LeaveEvidenceBindPort, LeaveFuture,
    LeaveRequestsBackend, LeaveRequestsTarget, LeaveWorkflowApprovalPort, LeaveWorkflowCloseRequest,
    LeaveWorkflowDecisionOutcome, LeaveWorkflowOpenRequest, LeaveWorkflowPrepareRequest,
    PgLeaveRequestsBackendWorkflowEvidenceBind,
    pg_leave_requests_backend_authorized_with_workflow_and_evidence_bind,
    router as leave_requests_router,
};
use erpx_workflow_server::public::approval_decision_guards::{
    ApprovalDecisionGuardFacts, stage_and_execute_decision_guards,
};
use erpx_workflow_server::public::approval_open_guards::{
    ApprovalOpenGuardFacts, stage_and_execute_open_guards,
};
use erpx_workflow_server::public::approval_planning::{
    CloseOwnerApprovals, DecisionOverride, OpenOwnerApproval, PrepareOwnerDecision,
    StaffApprovalStep, ViewOwnerApproval, close_owner_approvals, current_approval,
    open_owner_approval, owner_approval_view, prepare_owner_decision_override,
    prepare_owner_decision_with_evidence,
};
use erpx_people_payroll_server::public::native_r3_leave_summary::{
    LeaveSummaryQuery, LeaveSummaryTarget, PgLeaveSummaryRead, leave_summary,
    router_for_holdings_with_mode,
};
use erpx_people_payroll_server::public::native_r3_leave_admin::{
    LeaveAdminPorts, LeaveAdminTarget, PgLeaveAdminCommand, router as leave_admin_router,
};
use erpx_people_payroll_server::public::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

type BackendFactory = dyn Fn() -> Arc<dyn LeaveRequestsBackend> + Send + Sync;
static LEAVE_BACKENDS: OnceLock<RwLock<BTreeMap<String, Arc<BackendFactory>>>> = OnceLock::new();

/// The already assembled People Payroll composition registers one authoritative
/// backend factory per Holding slug. This module owns no Account policy, scope
/// headers, staff/approval/route port or SQL.
pub fn register_leave_backend<F>(holding_slug: &str, factory: F)
where
    F: Fn() -> Arc<dyn LeaveRequestsBackend> + Send + Sync + 'static,
{
    let mut factories = LEAVE_BACKENDS
        .get_or_init(|| RwLock::new(BTreeMap::new()))
        .write()
        .unwrap_or_else(|error| error.into_inner());
    factories.insert(holding_slug.to_owned(), Arc::new(factory));
}

fn registered_backend(holding_slug: &str) -> Option<Arc<dyn LeaveRequestsBackend>> {
    LEAVE_BACKENDS
        .get()
        .and_then(|factories| factories.read().ok())
        .and_then(|factories| factories.get(holding_slug).map(|factory| factory()))
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE",
        "The native leave backend is unavailable.",
    )
}

fn missing_context() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "LEAVE_CONTEXT_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(missing_context());
    }
    first
        .map(|value| value.to_str().map_err(|_| missing_context()))
        .transpose()
}

fn header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(missing_context)
}

fn now_ms() -> Result<i64, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .map_err(|_| unavailable())
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Explicit requested workspace path selectors only (mirrors
/// `FinanceJournalReadScopeHeaders`); the authorizer resolves their actual
/// current lineage after the Account proof.
fn scope_slugs(
    headers: &HeaderMap,
) -> Result<(Option<String>, Option<String>), BusinessError> {
    let slug = |key: &'static str| -> Result<Option<String>, BusinessError> {
        unique_request_header(headers, key)?
            .map(|value| {
                if value.is_empty()
                    || value.len() > 128
                    || !value.bytes().all(|byte| {
                        byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || matches!(byte, b'-' | b'_')
                    })
                {
                    return Err(missing_context());
                }
                Ok(value.to_owned())
            })
            .transpose()
    };
    Ok((
        slug("x-erpx-workspace-branch")?,
        slug("x-erpx-workspace-department")?,
    ))
}

/// 64-hex SHA-256 over the canonical selection facts (the
/// `member_profile_http` precedent): the owner domain requires exactly this
/// shape and binds idempotency hashes to it, so it must change whenever the
/// selected assignment, workspace lineage or revisions change.
#[derive(Clone, Copy)]
struct WorkContextInput<'a> {
    user_id: &'a str,
    holding_id: &'a str,
    company_id: &'a str,
    assignment_id: &'a str,
    branch_id: Option<&'a str>,
    department_id: Option<&'a str>,
    revision: i64,
    assignment_version: i64,
    role_revision: i64,
}

fn work_context_for(input: WorkContextInput<'_>) -> String {
    let canonical = serde_json::json!({
        "assignmentId": input.assignment_id,
        "assignmentVersion": input.assignment_version,
        "branchId": input.branch_id,
        "companyId": input.company_id,
        "departmentId": input.department_id,
        "holdingId": input.holding_id,
        "revision": input.revision,
        "roleRevision": input.role_revision,
        "userId": input.user_id,
    })
    .to_string();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

/// Mint the owner command actor from a sealed authorizer context, bound to
/// the header-derived actor the router already resolved for this request.
fn command_actor(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    header: &LeaveActor,
) -> Result<WorkforceCommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    if current.holding_id() != holding
        || workspace.company_id != *company
        || current.user_id().as_str() != header.user
        || assignment.id.as_str() != header.engagement
    {
        return Err(missing_context());
    }
    if current.expires_at() <= now_ms()? {
        return Err(changed());
    }
    if assignment.role.is_empty() {
        return Err(unavailable());
    }
    let metadata = current.command_iam_metadata();
    Ok(WorkforceCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        permissions: metadata.permissions.clone(),
        work_context: work_context_for(WorkContextInput {
            user_id: current.user_id().as_str(),
            holding_id: current.holding_id().as_str(),
            company_id: workspace.company_id.as_str(),
            assignment_id: assignment.id.as_str(),
            branch_id: workspace.branch_id.as_ref().map(|value| value.as_str()),
            department_id: workspace.department_id.as_ref().map(|value| value.as_str()),
            revision: selected.revision(),
            assignment_version: assignment.version,
            role_revision: selected.role_revision(),
        }),
        expires_at: current.expires_at(),
        beta: current.beta(),
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LeaveTarget {
    host: String,
    holding_slug: String,
    holding_id: HoldingId,
    company: Option<String>,
}

fn build_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Vec<LeaveTarget>, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_LEAVE_R3_POOL_MISMATCH");
    }
    let mut seen = BTreeSet::new();
    let mut targets = Vec::with_capacity(config.holdings.len());
    for holding in &config.holdings {
        let host = holding.host.clone();
        let holding_slug = holding.registration.slug.clone();
        if host.is_empty()
            || holding_slug.is_empty()
            || holding_slug.len() > 128
            || !holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'_')
            })
            || !seen.insert((host.clone(), holding_slug.clone()))
        {
            return Err("PRIVATE_API_LEAVE_R3_TARGET_INVALID");
        }
        let company = config.holding_company(&holding.registration.holding_id);
        targets.push(LeaveTarget {
            host,
            holding_slug,
            holding_id: holding.registration.holding_id.clone(),
            company,
        });
    }
    if targets.is_empty() {
        return Err("PRIVATE_API_LEAVE_R3_TARGET_INVALID");
    }
    Ok(targets)
}

/// Transport-only validation, repeated by both owner routers on every request.
fn validate_targets(targets: &[LeaveTarget]) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || format!("https://{}", target.host).len() <= 8
            || !seen.insert((target.host.clone(), target.holding_slug.clone()))
        {
            return Err("PRIVATE_API_LEAVE_R3_TARGET_INVALID");
        }
    }
    if seen.is_empty() {
        return Err("PRIVATE_API_LEAVE_R3_TARGET_INVALID");
    }
    Ok(())
}

struct ScopedBackend {
    pools: BTreeMap<String, DatabasePool>,
    /// Company id -> Holding slug, for registry lookup from a resolved actor
    /// (`detail`/`command` receive no slug).
    slugs: BTreeMap<String, String>,
}

impl ScopedBackend {
    fn new(targets: &[LeaveTarget], pools: &[DatabasePool]) -> Self {
        let mut pools_by_company = BTreeMap::new();
        let mut slugs = BTreeMap::new();
        for (target, pool) in targets.iter().zip(&pools[1..]) {
            if let Some(company) = &target.company {
                pools_by_company.insert(company.clone(), pool.clone());
                slugs.insert(company.clone(), target.holding_slug.clone());
            }
        }
        Self {
            pools: pools_by_company,
            slugs,
        }
    }

    fn backend_for(&self, actor: &LeaveActor) -> Option<Arc<dyn LeaveRequestsBackend>> {
        self.slugs
            .get(&actor.company)
            .and_then(|slug| registered_backend(slug))
    }

    /// Current Holding work context arrives as trusted, gateway-injected
    /// context headers. Missing, duplicate or malformed values never fall back
    /// to an anonymous actor; an authoritative backend, when registered, may
    /// refine the actor from the sealed Account session.
    fn actor_from_headers(
        &self,
        headers: &HeaderMap,
    ) -> Result<LeaveActor, BusinessError> {
        let company = header(headers, CONTEXT_COMPANY)?;
        let user = header(headers, CONTEXT_USER)?;
        let assignment = header(headers, CONTEXT_ASSIGNMENT)?;
        let branch = unique_header(headers, WORKSPACE_BRANCH)?.map(str::to_owned);
        let department = unique_header(headers, WORKSPACE_DEPARTMENT)?.map(str::to_owned);
        if !self.pools.contains_key(&company) {
            return Err(missing_context());
        }
        Ok(LeaveActor {
            company,
            user,
            // Keyset reads require the active staff engagement, which only the
            // registered authoritative backend can supply. Without it the paged
            // list is intentionally empty rather than cross-scoped.
            engagement: assignment,
            branch,
            department,
            evidence_reader: false,
        })
    }
}

/// Authoritative per-Holding backend: `actor`/`history` keep the owner
/// header/summary paths, while `detail`/`command` resolve sealed Account
/// authority through the Holding work authorizer and run the owner core on
/// the authorizer connection (W18 Option A). The inner Pg backend's
/// resolver is fail-closed and never consulted on this path.
struct AuthorizedLeaveBackend {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    company: CompanyId,
    inner: Arc<PgLeaveRequestsBackendWorkflowEvidenceBind<WorkflowLeaveApprovalPort, LeaveEvidenceFilesBind>>,
}

/// Composition binding of the owner narrow Files bind port: converts the
/// mirror 1:1 into the Files leave binder input and propagates
/// `PgTransactionError` unchanged (the owner edge maps persistence
/// failures; no permission, catalogue or SQL logic lives here).
#[derive(Clone, Copy, Debug, Default)]
struct LeaveEvidenceFilesBind;

impl LeaveEvidenceBindPort for LeaveEvidenceFilesBind {
    fn bind_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveEvidenceBinding,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let input = LeaveEvidenceBindingInput {
                company_id: request.company_id.clone(),
                actor_id: request.user_id.clone(),
                target_id: request.target_id.clone(),
                expected_version: request.expected_version,
                command_id: request.command_id.clone(),
                binding_id: request.binding_id.clone(),
                attachment_set_ids: request.attachment_set_ids.clone(),
                now: request.now,
            };
            bind_leave_evidence(connection, &input).await
        })
    }
}

struct GuardStep {
    step: StaffApprovalStep,
    id: String,
    pool: bool,
    has_next: bool,
    next: Option<String>,
}

fn view_step<'a>(steps: &'a Value, ordinal: i64) -> Option<&'a Value> {
    steps.as_array()?.iter().find(|step| {
        step.get("ordinal").and_then(Value::as_i64) == Some(ordinal)
            && step.get("state").and_then(Value::as_str) == Some("pending")
    })
}

fn guard_step(
    step: &Value,
    steps: &Value,
    ordinal: i64,
    pool_json: Option<&str>,
) -> Result<GuardStep, BusinessError> {
    let text = |key: &str| {
        step.get(key)
            .and_then(Value::as_str)
            .ok_or_else(unavailable)
            .map(str::to_owned)
    };
    let opt = |key: &str| -> Result<Option<String>, BusinessError> {
        match step.get(key) {
            Some(Value::Null) | None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(_) => Err(unavailable()),
        }
    };
    let candidates = match pool_json {
        None => Vec::new(),
        Some(text) => serde_json::from_str::<Vec<String>>(text).map_err(|_| unavailable())?,
    };
    let mut next: Option<(i64, String)> = None;
    if let Some(all) = steps.as_array() {
        for candidate in all {
            if candidate.get("state").and_then(Value::as_str) != Some("pending") {
                continue;
            }
            let Some(ord) = candidate
                .get("ordinal")
                .and_then(Value::as_i64)
                .filter(|ord| *ord > ordinal)
            else {
                continue;
            };
            let user = candidate
                .get("approverUserId")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned();
            if next.as_ref().is_none_or(|(seen, _)| ord < *seen) {
                next = Some((ord, user));
            }
        }
    }
    let (has_next, next_user) = match next {
        Some((_, user)) => (true, Some(user)),
        None => (false, None),
    };
    Ok(GuardStep {
        step: StaffApprovalStep {
            user_id: text("approverUserId")?,
            authority: text("authority")?,
            candidate_user_ids: candidates,
            required_role: opt("requiredRole")?,
            stage: opt("stage")?,
            snapshot_json: opt("routeSnapshotJson")?,
        },
        id: text("id")?,
        pool: pool_json.is_some_and(|text| !text.is_empty()),
        has_next,
        next: next_user,
    })
}

async fn replayed(
    connection: &mut PgConnection,
    request: &LeaveWorkflowPrepareRequest,
) -> Result<bool, BusinessError> {
    let row = sqlx::query(
        "SELECT d.action FROM approval_decisions d \
         JOIN approval_instances i ON i.id=d.instance_id \
         WHERE d.command_id=$1 AND i.company_id=$2 AND i.record_type=$3 AND i.record_id=$4 \
         ORDER BY d.insertion_order DESC LIMIT 1",
    )
    .bind(&request.key)
    .bind(&request.company_id)
    .bind(&request.kind)
    .bind(&request.record_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

async fn pool_json(
    connection: &mut PgConnection,
    step_id: &str,
    instance_id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query(
        "SELECT approver_pool_json FROM approval_steps WHERE id=$1 AND instance_id=$2",
    )
    .bind(step_id)
    .bind(instance_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Err(unavailable());
    };
    row.try_get::<Option<String>, _>("approver_pool_json")
        .map_err(|_| unavailable())
}

fn open_guard_facts<'a>(
    request: &'a LeaveWorkflowOpenRequest,
    steps: &'a [StaffApprovalStep],
) -> ApprovalOpenGuardFacts<'a> {
    ApprovalOpenGuardFacts {
        key: &request.key,
        company_id: &request.company_id,
        branch_id: request.branch_id.as_deref(),
        department_id: request.department_id.as_deref(),
        kind: &request.kind,
        record_id: &request.record_id,
        phase: &request.phase,
        record_version: request.record_version,
        now: request.now,
        checks: &[],
        steps,
    }
}

fn open_replay(instance_id: &str, key: &str) -> bool {
    instance_id == format!("approval-{key}")
}

async fn stage_leave_open_guards(
    connection: &mut PgConnection,
    request: &LeaveWorkflowOpenRequest,
    steps: &[StaffApprovalStep],
) -> Result<(), BusinessError> {
    if steps.is_empty()
        || request
            .blocked_reason
            .as_deref()
            .is_some_and(|reason| !reason.is_empty())
    {
        return Ok(());
    }
    let current = current_approval(
        connection,
        &request.company_id,
        &request.kind,
        &request.record_id,
    )
    .await?;
    if current.is_some_and(|instance| open_replay(&instance.id, &request.key)) {
        return Ok(());
    }
    let facts = open_guard_facts(request, steps);
    stage_and_execute_open_guards(
        connection,
        &crate::approval_open_policy::OwnerPolicy,
        &facts,
    )
    .await?;
    Ok(())
}

async fn stage_leave_guards(
    connection: &mut PgConnection,
    request: &LeaveWorkflowPrepareRequest,
) -> Result<(), BusinessError> {
    if replayed(connection, request).await? {
        return Ok(());
    }
    if (!request.approve && request.note.trim().is_empty())
        || (request.override_decision && request.note.trim().chars().count() < 3)
    {
        return Ok(());
    }
    if request.override_decision && !request.can_override {
        return Ok(());
    }
    let Some(instance) = current_approval(
        connection,
        &request.company_id,
        &request.kind,
        &request.record_id,
    )
    .await?
    else {
        return Ok(());
    };
    if instance.state != "pending" {
        return Ok(());
    }
    if request.kind == "expense" {
        return Err(unavailable());
    }
    let view = owner_approval_view(
        connection,
        ViewOwnerApproval {
            company_id: &request.company_id,
            user_id: &request.user_id,
            role: &request.role,
            record_id: &request.record_id,
            kind: &request.kind,
        },
    )
    .await?;
    let Some(current) = view_step(&view.steps, instance.current_step) else {
        return Ok(());
    };
    let step_id = current
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    let raw = pool_json(connection, step_id, &instance.id).await?;
    let parsed = guard_step(current, &view.steps, instance.current_step, raw.as_deref())?;
    let recipients: Vec<String> = if request.approve {
        parsed.next.clone().into_iter().collect()
    } else {
        Vec::new()
    };
    let facts = ApprovalDecisionGuardFacts {
        key: &request.key,
        company_id: &request.company_id,
        kind: &request.kind,
        record_id: &request.record_id,
        actor_user_id: &request.user_id,
        actor_assignment_id: &request.assignment_id,
        actor_role: &request.role,
        approve: request.approve,
        is_override: request.override_decision,
        instance_id: &instance.id,
        instance_version: instance.version,
        instance_requester_user_id: &instance.requester_user_id,
        instance_assignee_user_id: instance.assignee_user_id.as_deref(),
        instance_branch_id: instance.branch_id.as_deref(),
        instance_department_id: instance.department_id.as_deref(),
        step: &parsed.step,
        step_id: &parsed.id,
        step_ordinal: instance.current_step,
        step_pool_present: parsed.pool,
        record_version: instance.version,
        now: request.now,
        authority_snapshot_guard: None,
        has_next: parsed.has_next,
        next_recipients: &recipients,
    };
    stage_and_execute_decision_guards(
        connection,
        &crate::approval_open_policy::OwnerPolicy,
        &crate::approval_decision_policy::OwnerPolicy,
        &facts,
    )
    .await?;
    Ok(())
}

/// Composition binding of the owner narrow Workflow approval port:
/// converts each mirror request 1:1 into the landed Workflow owner
/// port call and propagates `BusinessError` unchanged (no route,
/// authority or SQL logic lives here; the Workflow ports own the
/// instance/step/decision rows on the caller's transaction).
#[derive(Clone, Copy, Debug, Default)]
struct WorkflowLeaveApprovalPort;

impl LeaveWorkflowApprovalPort for WorkflowLeaveApprovalPort {
    fn open_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveWorkflowOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            let steps: Vec<StaffApprovalStep> = request
                .steps
                .iter()
                .map(|step| StaffApprovalStep {
                    user_id: step.user_id.clone(),
                    authority: step.authority.clone(),
                    candidate_user_ids: step.candidate_user_ids.clone(),
                    required_role: step.required_role.clone(),
                    stage: step.stage.clone(),
                    snapshot_json: step.snapshot_json.clone(),
                })
                .collect();
            let input = OpenOwnerApproval {
                key: &request.key,
                company_id: &request.company_id,
                branch_id: request.branch_id.as_deref(),
                department_id: request.department_id.as_deref(),
                record_id: &request.record_id,
                phase: &request.phase,
                requester_user_id: &request.requester_user_id,
                assignee_user_id: request.assignee_user_id.as_deref(),
                record_version: request.record_version,
                steps: &steps,
                now: request.now,
                kind: &request.kind,
                blocked_reason: request.blocked_reason.as_deref(),
            };
            stage_leave_open_guards(connection, request, &steps).await?;
            open_owner_approval(connection, input)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn prepare_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveWorkflowPrepareRequest,
    ) -> PgWorkFuture<'a, LeaveWorkflowDecisionOutcome, BusinessError> {
        Box::pin(async move {
            stage_leave_guards(connection, request).await?;
            let decision = if request.override_decision {
                prepare_owner_decision_override(
                    connection,
                    PrepareOwnerDecision {
                        company_id: &request.company_id,
                        user_id: &request.user_id,
                        role: &request.role,
                        key: &request.key,
                        record_id: &request.record_id,
                        approve: request.approve,
                        note: &request.note,
                        expected_version: request.expected_version,
                        now: request.now,
                        kind: &request.kind,
                    },
                    DecisionOverride {
                        can_override: request.can_override,
                        evidence_json: &request.evidence_json,
                    },
                )
                .await?
            } else {
                prepare_owner_decision_with_evidence(
                    connection,
                    PrepareOwnerDecision {
                        company_id: &request.company_id,
                        user_id: &request.user_id,
                        role: &request.role,
                        key: &request.key,
                        record_id: &request.record_id,
                        approve: request.approve,
                        note: &request.note,
                        expected_version: request.expected_version,
                        now: request.now,
                        kind: &request.kind,
                    },
                    &request.evidence_json,
                )
                .await?
            };
            Ok(LeaveWorkflowDecisionOutcome {
                final_decision: decision.final_decision,
                phase: decision.phase,
            })
        })
    }

    fn close_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveWorkflowCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            close_owner_approvals(
                connection,
                CloseOwnerApprovals {
                    company_id: &request.company_id,
                    key: &request.key,
                    record_id: &request.record_id,
                    user_id: &request.user_id,
                    reason: &request.reason,
                    expected_version: request.expected_version,
                    now: request.now,
                    kind: &request.kind,
                },
            )
            .await
            .map_err(PgTransactionError::from)
        })
    }
}

#[derive(Clone, Copy)]
struct LeaveSources;

impl HoldingWorkSourcePreparation for LeaveSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

impl AuthorizedLeaveBackend {
    /// Admission mirrors the retired handlers: `requireWorkContext` needed a
    /// current selected assignment; per-operation permissions
    /// (`leave.self`/`people.manage`/`leave.evidence.read`, approval
    /// visibility) are enforced by the owner domain in its unit.
    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: None,
            destination: "people/leave-requests".into(),
            api: true,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        mutation: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing_context());
        }
        let (branch, department) = scope_slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let selection = if mutation {
            // Mutations require the complete rendered selection (company,
            // revision, assignment, assignment version) minted server-side.
            let selection = captured.resolve()?;
            if selection.company_id != self.company {
                return Err(missing_context());
            }
            selection
        } else {
            captured.resolve_read(self.company.clone())?
        };
        Ok((inbound.into_proof(), selection))
    }
}

impl LeaveRequestsBackend for AuthorizedLeaveBackend {
    fn actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> LeaveFuture<'a, LeaveActor> {
        self.inner.actor(host, holding_slug, headers)
    }

    fn detail<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a LeaveActor,
        id: &'a str,
    ) -> LeaveFuture<'a, Option<Value>> {
        let parsed = self.context(headers, false);
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let inner = self.inner.clone();
        let header_actor = actor.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let (proof, selection) = parsed?;
            let now = now_ms()?;
            let result = authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    Self::access(),
                    LeaveSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let inner = inner.clone();
                        let header_actor = header_actor.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            let workforce = command_actor(
                                current,
                                &holding,
                                &company,
                                &header_actor,
                            )
                            .map_err(PgTransactionError::Business)?;
                            inner
                                .detail_on(
                                    connection,
                                    &workforce,
                                    &id,
                                    TimestampMillis::new(now),
                                )
                                .await
                                .map(Some)
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(business)?;
            Ok(result)
        })
    }

    fn history<'a>(&'a self, actor: &'a LeaveActor) -> LeaveFuture<'a, Vec<Value>> {
        self.inner.history(actor)
    }

    fn command<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a LeaveActor,
        command: LeaveCommand<'a>,
    ) -> LeaveFuture<'a, Value> {
        let parsed = self.context(headers, command.kind != LeaveCommandKind::Preview);
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let inner = self.inner.clone();
        let header_actor = actor.clone();
        let kind = command.kind;
        let body = command.body.clone();
        let id = command.id.map(str::to_owned);
        let key = command.key.map(str::to_owned);
        Box::pin(async move {
            let (proof, selection) = parsed?;
            let now = now_ms()?;
            authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    Self::access(),
                    LeaveSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let inner = inner.clone();
                        let header_actor = header_actor.clone();
                        let body = body.clone();
                        let id = id.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let workforce = command_actor(
                                current,
                                &holding,
                                &company,
                                &header_actor,
                            )
                            .map_err(PgTransactionError::Business)?;
                            inner
                                .command_on(
                                    connection,
                                    &workforce,
                                    LeaveCommandOn {
                                        kind,
                                        id: id.as_deref(),
                                        body: &body,
                                        key: key.as_deref(),
                                        timestamp: TimestampMillis::new(now),
                                    },
                                )
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

impl LeaveRequestsBackend for ScopedBackend {
    fn actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> LeaveFuture<'a, LeaveActor> {
        Box::pin(async move {
            if let Some(backend) = registered_backend(holding_slug) {
                return backend.actor(host, holding_slug, headers).await;
            }
            self.actor_from_headers(headers)
        })
    }

    fn detail<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a LeaveActor,
        id: &'a str,
    ) -> LeaveFuture<'a, Option<Value>> {
        Box::pin(async move {
            match self.backend_for(actor) {
                Some(backend) => backend.detail(host, headers, actor, id).await,
                None => Err(unavailable()),
            }
        })
    }

    /// `listOwnLeave` is `leaveSummary(context).history`. The owner summary
    /// reader already executes the Company/staff-scoped SQL, so this reuses it
    /// instead of adding a second unpaged statement.
    fn history<'a>(&'a self, actor: &'a LeaveActor) -> LeaveFuture<'a, Vec<Value>> {
        let pool = self.pools.get(&actor.company).cloned();
        let actor = actor.clone();
        Box::pin(async move {
            let pool = pool.ok_or_else(missing_context)?;
            let query = LeaveSummaryQuery::try_new(&actor.company, &actor.user, now_ms()?)?;
            let reader = PgLeaveSummaryRead::new(pool);
            let summary = leave_summary(&reader, &query).await?;
            serde_json::to_value(summary.history)
                .map_err(|_| unavailable())?
                .as_array()
                .cloned()
                .ok_or_else(unavailable)
        })
    }

    fn command<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a LeaveActor,
        command: LeaveCommand<'a>,
    ) -> LeaveFuture<'a, Value> {
        Box::pin(async move {
            match self.backend_for(actor) {
                Some(backend) => backend.command(host, headers, actor, command).await,
                None => Err(unavailable()),
            }
        })
    }
}

fn package_mode(_config: &DevelopmentApiConfiguration) -> Result<PackageEnforcementMode, &'static str> {
    let mode = match std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned())
        .as_str()
    {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => return Err("PRIVATE_API_LEAVE_R3_PACKAGE_MODE_INVALID"),
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").unwrap_or_else(|_| "production".to_owned()) != "local"
    {
        return Err("PRIVATE_API_LEAVE_R3_PACKAGE_ENVIRONMENT");
    }
    Ok(mode)
}

/// Merge the native Leave routers (summary, admin, requests).
/// `pools[0]` is the Control pool;
/// `pools[i + 1]` is the registered Holding pool for `config.holdings[i]`.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let targets = build_targets(config, pools)?;
    validate_targets(&targets)?;
    let mode = package_mode(config)?;
    let summary = router_for_holdings_with_mode(
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    LeaveSummaryTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                    },
                    pools[index + 1].clone(),
                )
            })
            .collect(),
        mode,
    )
    .map_err(|_| "PRIVATE_API_LEAVE_R3_SUMMARY_INVALID")?;
    // Leave administration: real Pg reads and the native
    // `administerLeave` command engine on the same Holding pool.
    let admin = leave_admin_router(
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    LeaveAdminTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                        origin: format!("https://{}", target.host),
                    },
                    LeaveAdminPorts::with_pg(
                        pools[index + 1].clone(),
                        Arc::new(PgLeaveAdminCommand::new(pools[index + 1].clone())),
                    ),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_LEAVE_R3_ADMIN_INVALID")?;
    // Register one authorizer-backed backend per Holding with a Company
    // binding (see module docs); `ScopedBackend` consults that registry and
    // fails closed without one. Mount the command router only where a
    // Company binding exists; without it the router would fail closed and
    // the standard test configuration (no finance journal reads) could not
    // start.
    let request_targets: Vec<_> = targets
        .iter()
        .enumerate()
        .filter(|(_, target)| target.company.is_some())
        .map(|(index, target)| {
            (
                LeaveRequestsTarget {
                    host: target.host.clone(),
                    holding_slug: target.holding_slug.clone(),
                    origin: format!("https://{}", target.host),
                },
                pools[index + 1].clone(),
            )
        })
        .collect();
    if request_targets.is_empty() {
        return Ok(router.merge(summary).merge(admin));
    }
    let scoped = Arc::new(ScopedBackend::new(&targets, pools));
    for (index, target) in targets.iter().enumerate() {
        let Some(company) = &target.company else {
            continue;
        };
        let company_id = CompanyId::new(company).map_err(|_| "PRIVATE_API_LEAVE_R3_COMPANY_INVALID")?;
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[index + 1].clone(),
                target.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_LEAVE_R3_AUTHORIZER_INVALID")?,
        );
        let backend = Arc::new(AuthorizedLeaveBackend {
            authorizer,
            policy: config.account_policy(),
            holding: target.holding_id.clone(),
            company: company_id,
            inner: pg_leave_requests_backend_authorized_with_workflow_and_evidence_bind(
                scoped.pools.clone(),
                WorkflowLeaveApprovalPort,
                LeaveEvidenceFilesBind,
            ),
        });
        register_leave_backend(&target.holding_slug, move || {
            backend.clone() as Arc<dyn LeaveRequestsBackend>
        });
    }
    let requests = leave_requests_router(request_targets, scoped)
        .map_err(|_| "PRIVATE_API_LEAVE_R3_REQUESTS_INVALID")?;
    Ok(router.merge(summary).merge(admin).merge(requests))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn target(host: &str, slug: &str, company: &str) -> LeaveTarget {
        LeaveTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            holding_id: HoldingId::new("h001").unwrap(),
            company: (!company.is_empty()).then(|| company.to_owned()),
        }
    }

    fn empty_backend() -> ScopedBackend {
        ScopedBackend {
            pools: BTreeMap::new(),
            slugs: BTreeMap::new(),
        }
    }

    struct FakeBackend;

    impl LeaveRequestsBackend for FakeBackend {
        fn actor<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> LeaveFuture<'a, LeaveActor> {
            Box::pin(async move { Err(missing_context()) })
        }

        fn detail<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            _actor: &'a LeaveActor,
            id: &'a str,
        ) -> LeaveFuture<'a, Option<Value>> {
            let id = id.to_owned();
            Box::pin(async move { Ok(Some(serde_json::json!({"id": id, "delegated": true}))) })
        }

        fn history<'a>(&'a self, _actor: &'a LeaveActor) -> LeaveFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }

        fn command<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            _actor: &'a LeaveActor,
            _command: LeaveCommand<'a>,
        ) -> LeaveFuture<'a, Value> {
            Box::pin(async move { Ok(serde_json::json!({"delegated": true})) })
        }
    }

    fn company_actor(company: &str) -> LeaveActor {
        LeaveActor {
            company: company.into(),
            user: "u-1".into(),
            engagement: "e-1".into(),
            branch: None,
            department: None,
            evidence_reader: false,
        }
    }

    #[test]
    fn targets_are_exact_and_distinct() {
        assert!(validate_targets(&[target(
            "acme.jesadakorn.com",
            "acme",
            "acme-co"
        )])
        .is_ok());
        for invalid in [
            vec![],
            vec![target("acme.jesadakorn.com", "acme", "acme-co"); 2],
            vec![target("", "acme", "acme-co")],
            vec![target("acme.jesadakorn.com", "", "acme-co")],
        ] {
            assert_eq!(
                validate_targets(&invalid),
                Err("PRIVATE_API_LEAVE_R3_TARGET_INVALID")
            );
        }
    }

    #[test]
    fn missing_context_headers_fail_closed() {
        let backend = empty_backend();
        let headers = HeaderMap::new();
        let error = block_on(backend.actor("acme.jesadakorn.com", "acme", &headers))
            .err()
            .unwrap();
        assert_eq!(error.code, "LEAVE_CONTEXT_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[test]
    fn unregistered_holding_fails_closed_for_detail_and_command() {
        let backend = empty_backend();
        let actor = LeaveActor {
            company: "acme-co".into(),
            user: "u-1".into(),
            engagement: "e-1".into(),
            branch: None,
            department: None,
            evidence_reader: false,
        };
        let detail = block_on(backend.detail("acme.jesadakorn.com", &HeaderMap::new(), &actor, "leave-1")).err().unwrap();
        assert_eq!(detail.code, "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE");
        let command = block_on(backend.command(
            "acme.jesadakorn.com",
            &HeaderMap::new(),
            &actor,
            LeaveCommand {
                kind: LeaveCommandKind::Create,
                id: None,
                body: &serde_json::json!({}),
                key: Some("k1"),
            },
        ))
        .err()
        .unwrap();
        assert_eq!(command.code, "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE");
    }

    #[test]
    fn registered_backend_serves_detail_and_command_for_mapped_company() {
        register_leave_backend(
            "w18-delegation-holding",
            || -> Arc<dyn LeaveRequestsBackend> { Arc::new(FakeBackend) },
        );
        let backend = ScopedBackend {
            pools: BTreeMap::new(),
            slugs: BTreeMap::from([("w18-co".to_owned(), "w18-delegation-holding".to_owned())]),
        };
        let actor = company_actor("w18-co");
        let detail = block_on(backend.detail("acme.jesadakorn.com", &HeaderMap::new(), &actor, "leave-9"))
            .unwrap()
            .unwrap();
        assert_eq!(detail["id"], "leave-9");
        assert_eq!(detail["delegated"], true);
        let command = block_on(backend.command(
            "acme.jesadakorn.com",
            &HeaderMap::new(),
            &actor,
            LeaveCommand {
                kind: LeaveCommandKind::Create,
                id: None,
                body: &serde_json::json!({}),
                key: Some("k1"),
            },
        ))
        .unwrap();
        assert_eq!(command["delegated"], true);
    }

    #[test]
    fn unmapped_company_fails_closed_even_with_registered_backend() {
        register_leave_backend(
            "w18-delegation-holding",
            || -> Arc<dyn LeaveRequestsBackend> { Arc::new(FakeBackend) },
        );
        let backend = ScopedBackend {
            pools: BTreeMap::new(),
            slugs: BTreeMap::from([("w18-co".to_owned(), "w18-delegation-holding".to_owned())]),
        };
        let actor = company_actor("other-co");
        let detail = block_on(backend.detail("acme.jesadakorn.com", &HeaderMap::new(), &actor, "leave-9")).err().unwrap();
        assert_eq!(detail.code, "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE");
        let command = block_on(backend.command(
            "acme.jesadakorn.com",
            &HeaderMap::new(),
            &actor,
            LeaveCommand {
                kind: LeaveCommandKind::Create,
                id: None,
                body: &serde_json::json!({}),
                key: Some("k1"),
            },
        ))
        .err()
        .unwrap();
        assert_eq!(command.code, "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE");
    }

    #[test]
    fn work_context_hash_is_64_hex_and_selection_bound() {
        let base = WorkContextInput {
            user_id: "u-1",
            holding_id: "h001",
            company_id: "acme-co",
            assignment_id: "a-1",
            branch_id: None,
            department_id: None,
            revision: 7,
            assignment_version: 3,
            role_revision: 2,
        };
        let hash = work_context_for(base);
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(hash, work_context_for(base));
        for changed in [
            work_context_for(WorkContextInput {
                user_id: "u-2",
                ..base
            }),
            work_context_for(WorkContextInput {
                branch_id: Some("b-1"),
                ..base
            }),
            work_context_for(WorkContextInput {
                revision: 8,
                ..base
            }),
            work_context_for(WorkContextInput {
                assignment_version: 4,
                ..base
            }),
            work_context_for(WorkContextInput {
                role_revision: 3,
                ..base
            }),
        ] {
            assert_ne!(hash, changed);
        }
    }

    #[test]
    fn guard_step_parses_pending_step_pool_and_next() {
        let steps = serde_json::json!([
            {"id":"s1","ordinal":1,"approverUserId":"mgr","authority":"hr_admin","state":"pending","requiredRole":null,"stage":"hr_approval","routeSnapshotJson":"{\"appointedPersonId\":\"p1\"}"},
            {"id":"s2","ordinal":2,"approverUserId":"boss","authority":"holding_owner","state":"pending","requiredRole":null,"stage":null,"routeSnapshotJson":null}
        ]);
        let current = view_step(&steps, 1).unwrap();
        let parsed = guard_step(current, &steps, 1, Some("[\"mgr\",\"mgr2\"]")).unwrap();
        assert_eq!(parsed.id, "s1");
        assert_eq!(parsed.step.user_id, "mgr");
        assert_eq!(
            parsed.step.candidate_user_ids,
            vec!["mgr".to_owned(), "mgr2".to_owned()]
        );
        assert!(parsed.pool);
        assert!(parsed.has_next);
        assert_eq!(parsed.next.as_deref(), Some("boss"));
        assert_eq!(
            parsed.step.snapshot_json.as_deref(),
            Some("{\"appointedPersonId\":\"p1\"}")
        );
    }

    #[test]
    fn guard_step_without_pool_and_non_pending_current() {
        let done = serde_json::json!([
            {"id":"s1","ordinal":0,"approverUserId":"mgr","authority":"named","state":"approved"}
        ]);
        assert!(view_step(&done, 0).is_none());
        let steps = serde_json::json!([
            {"id":"s1","ordinal":0,"approverUserId":"mgr","authority":"named","state":"pending"}
        ]);
        let parsed = guard_step(view_step(&steps, 0).unwrap(), &steps, 0, None).unwrap();
        assert!(!parsed.pool);
        assert!(parsed.step.candidate_user_ids.is_empty());
        assert!(!parsed.has_next);
        assert!(parsed.next.is_none());
    }

    #[test]
    fn guard_step_rejects_malformed_pool() {
        let steps = serde_json::json!([
            {"id":"s1","ordinal":0,"approverUserId":"mgr","authority":"named","state":"pending"}
        ]);
        let result = guard_step(view_step(&steps, 0).unwrap(), &steps, 0, Some("[nope"));
        assert!(matches!(
            &result,
            Err(error) if error.code == "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE"
        ));
    }

    #[test]
    fn open_guard_facts_mirror_open_request() {
        let request = LeaveWorkflowOpenRequest {
            key: "key-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            record_id: "leave-1".to_owned(),
            kind: "leave".to_owned(),
            phase: "request".to_owned(),
            requester_user_id: "requester".to_owned(),
            assignee_user_id: None,
            record_version: 3,
            steps: Vec::new(),
            now: 42,
            blocked_reason: None,
        };
        let steps = vec![StaffApprovalStep {
            user_id: "mgr".to_owned(),
            authority: "hr_admin".to_owned(),
            candidate_user_ids: vec!["mgr".to_owned()],
            required_role: None,
            stage: Some("hr_approval".to_owned()),
            snapshot_json: Some(
                "{\"appointmentKind\":\"hr\",\"appointedPersonId\":\"p1\"}".to_owned(),
            ),
        }];
        let facts = open_guard_facts(&request, &steps);
        assert_eq!(facts.key, "key-1");
        assert_eq!(facts.company_id, "company-1");
        assert_eq!(facts.branch_id, Some("branch-1"));
        assert_eq!(facts.department_id, None);
        assert_eq!(facts.kind, "leave");
        assert_eq!(facts.record_id, "leave-1");
        assert_eq!(facts.phase, "request");
        assert_eq!(facts.record_version, 3);
        assert_eq!(facts.now, 42);
        assert!(facts.checks.is_empty());
        assert_eq!(facts.steps.len(), 1);
        assert_eq!(facts.steps[0].user_id, "mgr");
        assert_eq!(facts.steps[0].authority, "hr_admin");
    }

    #[test]
    fn open_replay_matches_only_same_key_instance() {
        assert!(open_replay("approval-key-1", "key-1"));
        assert!(!open_replay("approval-key-2", "key-1"));
        assert!(!open_replay("key-1", "key-1"));
    }
}
