//! Production Pg-backed `WorkIntakeReviewBackend` for the native Work
//! intake and Work review GET reads.
//!
//! This mirrors the retained TypeScript port shape exactly:
//!
//! - `actor_context` is `requireWorkContext(holdingSlug)` parity: the
//!   verified Account session bound to the selected Holding workspace
//!   (`HoldingWorkAuthorizer`, `SelectedAssignment`), the workspace
//!   base from `workspaceBase(publicScope(actor))`, and the workforce
//!   presentation facts `workforcePresentationContext(actor)` hashes
//!   (holding, company, branch, department, user, assignment, role,
//!   the `{sessionId, revision, assignmentVersion}` authority and the
//!   three IAM versions). The intake capability gate
//!   (`INTAKE_FORBIDDEN` before `INTAKE_KIND`) and the review source
//!   validation stay in the router domain; this resolver supplies
//!   facts only and grants nothing beyond the selected assignment the
//!   authorizer already sealed.
//! - `creation_kinds` is `getWorkCapabilities(write, actor).creation`:
//!   the real Pg probes in `work_capability_probes` (active staff,
//!   covered team) projected by the domain capability rule, with the
//!   `expense` kind kept or dropped by the bound Commercial
//!   `people.expenses` new-work probe (`expenseWorkCreationAvailable`).
//!   Until the probe is bound the expense kind stays dropped
//!   (fail-closed), exactly the `WorkNavigationBackend` gap pattern.
//! - The three intake branches and the review people ports delegate
//!   to `PgWorkIntakeReviewPeople` on the authorizer's Holding
//!   connection: `expenseOptions` (`canManagePeople` =
//!   `people.manage`), `leaveSummary` (purchase controls from the
//!   bound `LeavePurchaseProbe`, the retained
//!   `workforcePurchaseControls` observation; disabled enforcement
//!   admits `None` without a probe, enabled enforcement without a
//!   bound probe fails closed), and `requestPageOptions` (service
//!   scope replacement via the single active-staff read and
//!   `inServiceWorkspace`; the 409 no-staff arm keeps the actor scope).
//! - The people review detail ports (`expense_detail`,
//!   `leave_detail`, `leave_evidence`) delegate to the People
//!   Payroll owner reads on the authorizer's Holding connection with
//!   the sealed actor projected onto the owner `DetailActor`. The
//!   remaining detail ports (`task_detail`, `request_detail`,
//!   `flow`) have no implementation yet and fail closed with an
//!   explicit `Unavailable` error — never a fabricated fact.
//!
//! Binding for the lead: build one backend per registered Holding
//! from that Holding's `HoldingWorkAuthorizer` (built exactly as the
//! navigation backend's), the shared Account policy, the Holding id
//! and slug, plus `.with_expense_probe(...)` (the existing PDA
//! `CommercialExpenseProbe`) and `.with_leave_probe(...)`. Exact
//! wiring lines are listed in the lane report; no composition file
//! is edited here.
use crate::adapters::work_capability_probes::{
    ExpenseCreationProbe, InventoryPreparation, PeopleEnforcementMode, WorkCapabilityScope,
    expense_creation_available, people_package_enforcement_mode, read_work_capabilities,
};
use crate::adapters::work_intake_review_http::{
    WorkIntakeReviewActorContext, WorkIntakeReviewBackend, WorkIntakeReviewHttpRequest,
};
use crate::adapters::work_intake_review_postgres::{
    ExpenseOptionsScope, LeaveSummaryScope, PgWorkIntakeReviewPeople, RequestPageScope,
};
use crate::application::work_navigation::navigation_workspace_base;
use crate::domain::work_intake_review::{
    ApprovalStepFact, ApprovalViewFact, AttachmentFact, ExpenseDetailFact, FlowFact,
    LeaveDetailFact, RequestDetailFact, RoutePersonFact, TaskDetailFact, WorkReviewFuture,
    WorkforcePresentationFacts,
};
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::account_inbound_http::{
    CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
};
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{DeviceProof, RequestAudience};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_files_server::public::attachment_features::{
    attachments_v2_read_only, attachments_v2_readable,
};
use erpx_people_payroll_server::public::expense_work::ExpenseWorkPurchase;
use erpx_people_payroll_server::public::work_review_detail::{
    ApprovalStepFact as OwnerApprovalStepFact, ApprovalViewFact as OwnerApprovalViewFact,
    AttachmentFact as OwnerAttachmentFact,
    DetailActor, DetailScope, ExpenseDetailFact as OwnerExpenseDetailFact,
    LeaveDetailFact as OwnerLeaveDetailFact, expense_detail as owner_expense_detail,
    leave_detail as owner_leave_detail, leave_evidence as owner_leave_evidence,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId, TimestampMillis};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_INTAKE_REVIEW_BACKEND_UNAVAILABLE",
        "The native Work intake/review service is unavailable.",
    )
}

/// Fail-closed marker for the review detail ports without a bound
/// owner implementation yet (records/workflow owner reads). A
/// mounted router answers 503, never a fake detail.
fn detail_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_REVIEW_DETAIL_UNAVAILABLE",
        "The native Work review detail service is unavailable.",
    )
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn unexpired(expires_at: i64, now: i64) -> Result<(), BusinessError> {
    if expires_at <= now {
        return Err(context_changed());
    }
    Ok(())
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORK_INTAKE_REVIEW_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

fn db(error: sqlx::Error) -> BusinessError {
    let _ = error;
    unavailable()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
struct IntakeReviewSources;

impl HoldingWorkSourcePreparation for IntakeReviewSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn slug(header: &HeaderMap, name: &'static str) -> Result<Option<String>, BusinessError> {
    unique_request_header(header, name)?
        .map(|value| {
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
            Ok(value.to_owned())
        })
        .transpose()
}

/// Plain actor facts extracted from the sealed `AuthorizedWorkContext`
/// inside the authorizer callback. This is the `WorkContext` field
/// subset the retained intake/review application reads:
/// `holdingId/companyId/branchId/departmentId/userId/assignmentId/
/// role/beta`, the `authority` witness and the IAM versions, plus the
/// two derivable permission facts (`canManagePeople`, inventory
/// preparation). Slugs ride along for `workspaceBase(publicScope)`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkIntakeReviewActorFacts {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub beta: bool,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub identity_version: i64,
    pub role_revision: i64,
    pub hr_appointment_version: Option<i64>,
    pub can_manage_people: bool,
    pub inventory: InventoryPreparation,
}

/// Retained `canPrepareCounts`/`canPrepareTransfers`: both are
/// exactly `!actor.departmentId && hasPermission(actor,
/// "inventory.prepare")` (inventory domain `counts.ts`/`transfers.ts`).
pub fn inventory_preparation(
    department_id: Option<&str>,
    has_prepare_permission: bool,
) -> InventoryPreparation {
    let can_prepare = department_id.is_none() && has_prepare_permission;
    InventoryPreparation {
        can_prepare_counts: can_prepare,
        can_prepare_transfers: can_prepare,
    }
}

/// Extracts the plain facts from the sealed context. Runs only inside
/// the authorizer callback, on the Holding transaction that sealed
/// the context; nothing here mints or widens authority.
pub fn actor_facts_from_context(current: &AuthorizedWorkContext) -> WorkIntakeReviewActorFacts {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let metadata = current.command_iam_metadata();
    WorkIntakeReviewActorFacts {
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        branch_slug: workspace.branch_slug.clone(),
        department_slug: workspace.department_slug.clone(),
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        beta: current.beta(),
        session_id: current.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
        identity_version: metadata.identity_version,
        role_revision: metadata.role_revision,
        hr_appointment_version: metadata.hr_appointment_version,
        can_manage_people: current.has_permission("people.manage"),
        inventory: inventory_preparation(
            workspace.department_id.as_ref().map(|value| value.as_str()),
            current.has_permission("inventory.prepare"),
        ),
    }
}

/// `requireWorkContext` field projection for the intake/review
/// backend trait: `workspaceBase(publicScope(actor))` from the
/// lineage slugs, company/user/assignment ids, and the workforce
/// presentation tuple (`workforcePresentationContext` input). The TS
/// authority witness is `{sessionId, revision, assignmentVersion}`
/// in that key order (see the lane report on JSON key ordering).
pub fn actor_context_from_facts(
    holding_slug: &str,
    facts: &WorkIntakeReviewActorFacts,
) -> WorkIntakeReviewActorContext {
    WorkIntakeReviewActorContext {
        workspace_base: navigation_workspace_base(
            holding_slug,
            facts.branch_slug.as_deref(),
            facts.department_slug.as_deref(),
        ),
        company_id: facts.company_id.clone(),
        user_id: facts.user_id.clone(),
        assignment_id: facts.assignment_id.clone(),
        workforce: WorkforcePresentationFacts {
            holding_id: facts.holding_id.clone(),
            company_id: facts.company_id.clone(),
            branch_id: facts.branch_id.clone(),
            department_id: facts.department_id.clone(),
            user_id: facts.user_id.clone(),
            assignment_id: facts.assignment_id.clone(),
            role: facts.role.clone(),
            authority: Some(json!({
                "sessionId": facts.session_id,
                "revision": facts.revision,
                "assignmentVersion": facts.assignment_version,
            })),
            identity_version: Some(json!(facts.identity_version)),
            role_revision: Some(json!(facts.role_revision)),
            hr_appointment_version: facts.hr_appointment_version.map(|version| json!(version)),
        },
    }
}

/// Retained active-staff read (`pc_staff_active_person`, identity
/// control plan) renumbered `$1..$4` (company, now, now, user). The
/// request-page application reads the single active engagement's
/// company/branch/department from this statement; the full retained
/// projection is kept so the row source matches byte for byte apart
/// from bind numbering.
pub const SQL_ACTIVE_STAFF_SCOPE: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)"#;

/// Exact retained `inServiceWorkspace(actor, staff)` (support domain
/// `service-access.ts`): same company, and each actor scope the actor
/// carries must equal the staff engagement's branch/department.
pub fn in_service_workspace(
    actor_company_id: &str,
    actor_branch_id: Option<&str>,
    actor_department_id: Option<&str>,
    staff_company_id: &str,
    staff_branch_id: Option<&str>,
    staff_department_id: Option<&str>,
) -> bool {
    actor_company_id == staff_company_id
        && actor_branch_id.is_none_or(|branch| Some(branch) == staff_branch_id)
        && actor_department_id.is_none_or(|department| Some(department) == staff_department_id)
}

/// The `requestPageOptions` service-scope replacement facts: `Some`
/// staff `(branch, department)` when the single active engagement is
/// in the actor's workspace, `None` otherwise. Zero or multiple
/// active engagements are the retained `activeStaff` 409 arm, which
/// `requestPageOptions` swallows and keeps the actor scope; any
/// other read failure fails the branch read.
pub async fn active_staff_service_scope(
    connection: &mut PgConnection,
    facts: &WorkIntakeReviewActorFacts,
    now: i64,
) -> Result<Option<(Option<String>, Option<String>)>, BusinessError> {
    let rows = sqlx::query(SQL_ACTIVE_STAFF_SCOPE)
        .bind(&facts.company_id)
        .bind(now)
        .bind(now)
        .bind(&facts.user_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(db)?;
    if rows.len() != 1 {
        return Ok(None);
    }
    let staff_company_id: String = rows[0].try_get("company_id").map_err(db)?;
    let staff_branch_id: Option<String> = rows[0].try_get("branch_id").map_err(db)?;
    let staff_department_id: Option<String> = rows[0].try_get("department_id").map_err(db)?;
    Ok(in_service_workspace(
        &facts.company_id,
        facts.branch_id.as_deref(),
        facts.department_id.as_deref(),
        &staff_company_id,
        staff_branch_id.as_deref(),
        staff_department_id.as_deref(),
    )
    .then_some((staff_branch_id, staff_department_id)))
}

/// The Commercial-formatted leave purchase observation bound by
/// composition on the caller's own Holding connection: the grouped
/// `people.workforce` purchased access
/// (`{newWork, settleExisting, history, revision}`) behind the
/// retained `workforcePurchaseControls` read. It must never open a
/// transaction, mint authority or read any other capability.
/// Disabled mode is never delegated: the retained oracle returns no
/// controls before reading purchase facts (see
/// [`resolve_leave_purchase`]).
pub trait LeavePurchaseProbe: Send + Sync {
    fn leave_purchase_controls<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        mode: PeopleEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError>;
}

/// Exact retained rule: disabled mode yields no controls without
/// consulting the probe; shadow/enforced delegate to the bound
/// observation, and a probe that yields no controls in an enabled
/// mode fails closed instead of silently omitting the purchase
/// field. A probe error propagates unchanged.
pub async fn resolve_leave_purchase<Fut>(
    mode: PeopleEnforcementMode,
    probe_call: Fut,
) -> Result<Option<Value>, PgTransactionError<BusinessError>>
where
    Fut: std::future::Future<Output = Result<Option<Value>, PgTransactionError<BusinessError>>>,
{
    if mode == PeopleEnforcementMode::Disabled {
        return Ok(None);
    }
    match probe_call.await? {
        Some(controls) => Ok(Some(controls)),
        None => Err(unavailable().into()),
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExpenseDetailPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

pub trait ExpenseDetailPurchaseProbe: Send + Sync {
    fn expense_detail_purchase<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        mode: PeopleEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ExpenseDetailPurchase, BusinessError>;
}

pub async fn resolve_expense_detail_purchase<Fut>(
    mode: PeopleEnforcementMode,
    probe_call: Fut,
) -> Result<Option<ExpenseDetailPurchase>, PgTransactionError<BusinessError>>
where
    Fut: std::future::Future<
        Output = Result<ExpenseDetailPurchase, PgTransactionError<BusinessError>>,
    >,
{
    if mode == PeopleEnforcementMode::Disabled {
        return Ok(None);
    }
    Ok(Some(probe_call.await?))
}

fn work_context_for(facts: &WorkIntakeReviewActorFacts) -> String {
    let canonical = json!({
        "assignmentId": facts.assignment_id,
        "assignmentVersion": facts.assignment_version,
        "branchId": facts.branch_id,
        "companyId": facts.company_id,
        "departmentId": facts.department_id,
        "holdingId": facts.holding_id,
        "revision": facts.revision,
        "roleRevision": facts.role_revision,
        "userId": facts.user_id,
    })
    .to_string();
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn detail_actor_from_facts(
    facts: &WorkIntakeReviewActorFacts,
    permissions: Vec<String>,
    person_user_ids: Vec<String>,
    expires_at: i64,
) -> DetailActor {
    DetailActor {
        user_id: facts.user_id.clone(),
        holding_id: facts.holding_id.clone(),
        company_id: facts.company_id.clone(),
        branch_id: facts.branch_id.clone(),
        department_id: facts.department_id.clone(),
        assignment_id: facts.assignment_id.clone(),
        role: facts.role.clone(),
        permissions,
        person_user_ids,
        work_context: work_context_for(facts),
        expires_at,
    }
}

fn detail_actor(
    current: &AuthorizedWorkContext,
    facts: &WorkIntakeReviewActorFacts,
    now: i64,
) -> Result<DetailActor, BusinessError> {
    unexpired(current.expires_at(), now)?;
    let metadata = current.command_iam_metadata();
    Ok(detail_actor_from_facts(
        facts,
        metadata.permissions.clone(),
        metadata
            .person_user_ids
            .iter()
            .map(|user| user.as_str().to_owned())
            .collect(),
        current.expires_at(),
    ))
}

fn detail_scope(
    purchase: Option<ExpenseDetailPurchase>,
    attachments_v2_readable: bool,
    attachments_v2_read_only: bool,
) -> DetailScope {
    DetailScope {
        purchase: purchase.map(|purchase| ExpenseWorkPurchase {
            new_work: purchase.new_work,
            settle_existing: purchase.settle_existing,
            history: purchase.history,
        }),
        attachments_v2_readable,
        attachments_v2_read_only,
    }
}

fn attachment_fact(owner: OwnerAttachmentFact) -> AttachmentFact {
    AttachmentFact {
        id: owner.id,
        original_name: owner.original_name,
        media_type: owner.media_type,
        bytes: owner.bytes,
        set_id: owner.set_id,
        preview_available: owner.preview_available,
    }
}

fn approval_fact(owner: OwnerApprovalViewFact) -> ApprovalViewFact {
    ApprovalViewFact {
        steps: owner
            .steps
            .into_iter()
            .map(|step| ApprovalStepFact {
                stage: step.stage,
                authority: step.authority,
                approver_name: step.approver_name,
                state: step.state,
                ordinal: step.ordinal,
            })
            .collect(),
        blocked_reason: owner.blocked_reason,
        current_approver_name: owner.current_approver_name,
        current_approver_ordinal: owner.current_approver_ordinal,
    }
}

fn expense_detail_fact(owner: OwnerExpenseDetailFact) -> ExpenseDetailFact {
    ExpenseDetailFact {
        merchant: owner.merchant,
        legal_name: owner.legal_name,
        status: owner.status,
        version: owner.version,
        business_purpose: owner.business_purpose,
        description: owner.description,
        currency: owner.currency,
        amount_minor: owner.amount_minor,
        tax_minor: owner.tax_minor,
        expense_date: owner.expense_date,
        request_kind: owner.request_kind,
        workflow_stage: owner.workflow_stage,
        attachments: owner.attachments.into_iter().map(attachment_fact).collect(),
        approval: owner.approval.map(approval_fact),
        permitted_actions: owner.permitted_actions,
    }
}

fn leave_detail_fact(owner: OwnerLeaveDetailFact) -> LeaveDetailFact {
    LeaveDetailFact {
        number: owner.number,
        created_by: owner.created_by,
        state: owner.state,
        version: owner.version,
        handover_note: owner.handover_note,
        leave_type_name: owner.leave_type_name,
        start_date: owner.start_date,
        end_date: owner.end_date,
        requested_units: owner.requested_units,
        cancellation_state: owner.cancellation_state,
        approval: owner.approval.map(approval_fact),
        permitted_actions: owner.permitted_actions,
    }
}

/// The registered-Holding backend injected by composition into
/// [`crate::adapters::work_intake_review_http::work_intake_review_router`].
/// One authorizer per Holding, exactly as the navigation backend is
/// built in composition.
pub struct PgWorkIntakeReviewBackend {
    policy: Arc<AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    holding_slug: String,
    expense_probe: Option<Arc<dyn ExpenseCreationProbe>>,
    leave_probe: Option<Arc<dyn LeavePurchaseProbe>>,
    expense_purchase_probe: Option<Arc<dyn ExpenseDetailPurchaseProbe>>,
}

impl PgWorkIntakeReviewBackend {
    pub fn new(
        policy: Arc<AccountPolicy>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding_id: HoldingId,
        holding_slug: impl Into<String>,
    ) -> Self {
        Self {
            policy,
            authorizer,
            holding_id,
            holding_slug: holding_slug.into(),
            expense_probe: None,
            leave_probe: None,
            expense_purchase_probe: None,
        }
    }

    /// Binds the Commercial `people.expenses` new-work observation on
    /// the caller's Holding connection. Until bound, the `expense`
    /// creation kind stays dropped (fail-closed gap, never a
    /// fabricated admission); once bound, disabled mode admits
    /// without a purchase read, shadow/enforced delegate to the
    /// Commercial reader, and a probe error fails the read.
    pub fn with_expense_probe(mut self, probe: Arc<dyn ExpenseCreationProbe>) -> Self {
        self.expense_probe = Some(probe);
        self
    }

    /// Binds the grouped `people.workforce` purchase observation for
    /// the leave intake branch. Until bound, disabled enforcement
    /// still resolves (no controls, the retained shape) and enabled
    /// enforcement fails closed instead of omitting controls.
    pub fn with_leave_probe(mut self, probe: Arc<dyn LeavePurchaseProbe>) -> Self {
        self.leave_probe = Some(probe);
        self
    }

    pub fn with_expense_purchase_probe(
        mut self,
        probe: Arc<dyn ExpenseDetailPurchaseProbe>,
    ) -> Self {
        self.expense_purchase_probe = Some(probe);
        self
    }

    /// `requireWorkContext(holdingSlug)` ingress facts: verified
    /// Holding audience, bounded workspace slug selectors, then the
    /// rendered-read selection the authorizer seals per attempt.
    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let branch = slug(headers, "x-erpx-workspace-branch")?;
        let department = slug(headers, "x-erpx-workspace-department")?;
        let selection = CapturedHoldingMutation::capture(headers, branch, department)
            .resolve_rendered_read()?;
        Ok((inbound.into_proof(), selection))
    }

    /// Runs one trait call on one serializable Holding transaction:
    /// seals the selected assignment, fences the Holding identity,
    /// extracts the plain actor facts, then runs the caller's Pg
    /// read on the same connection. The callback may run per retry
    /// attempt; every read here is side-effect free.
    async fn execute<T, F>(
        &self,
        request: WorkIntakeReviewHttpRequest<'_>,
        destination: &str,
        action: F,
    ) -> Result<T, BusinessError>
    where
        T: Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                &'c WorkIntakeReviewActorFacts,
            ) -> WorkReviewFuture<'c, T>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let (proof, selection) = self.context(request.headers)?;
        let holding = self.holding_id.clone();
        self.authorizer
            .execute_with_sources_deferred(
                request.host,
                proof,
                move || Ok(selection),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: destination.to_owned(),
                    api: true,
                },
                IntakeReviewSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope_error().into());
                        }
                        let facts = actor_facts_from_context(current);
                        action(connection, current, &facts)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                },
            )
            .await
            .map_err(business)
    }

    /// Retained `workforcePurchaseControls` resolution for the leave
    /// branch: environment mode first (its configuration/environment
    /// errors fail closed unchanged), disabled yields no controls,
    /// enabled delegates to the bound probe or fails closed.
    async fn leave_purchase_with(
        probe: Option<&dyn LeavePurchaseProbe>,
        connection: &mut PgConnection,
        facts: &WorkIntakeReviewActorFacts,
        now: i64,
    ) -> Result<Option<Value>, BusinessError> {
        let mode = people_package_enforcement_mode()?;
        match probe {
            Some(probe) => resolve_leave_purchase(
                mode,
                probe.leave_purchase_controls(
                    connection,
                    &facts.company_id,
                    mode,
                    TimestampMillis::new(now),
                ),
            )
            .await
            .map_err(business),
            None if mode == PeopleEnforcementMode::Disabled => Ok(None),
            None => Err(unavailable()),
        }
    }

    async fn expense_purchase_with(
        probe: Option<&dyn ExpenseDetailPurchaseProbe>,
        connection: &mut PgConnection,
        facts: &WorkIntakeReviewActorFacts,
        now: i64,
    ) -> Result<Option<ExpenseDetailPurchase>, BusinessError> {
        let mode = people_package_enforcement_mode()?;
        match probe {
            Some(probe) => resolve_expense_detail_purchase(
                mode,
                probe.expense_detail_purchase(
                    connection,
                    &facts.company_id,
                    mode,
                    TimestampMillis::new(now),
                ),
            )
            .await
            .map_err(business),
            None if mode == PeopleEnforcementMode::Disabled => Ok(None),
            None => Err(unavailable()),
        }
    }
}

impl WorkIntakeReviewBackend for PgWorkIntakeReviewBackend {
    fn actor_context<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
    ) -> WorkReviewFuture<'a, WorkIntakeReviewActorContext> {
        Box::pin(async move {
            let holding_slug = self.holding_slug.clone();
            self.execute(request, "work/intake-review", move |_, _, facts| {
                let holding_slug = holding_slug.clone();
                Box::pin(async move { Ok(actor_context_from_facts(&holding_slug, facts)) })
            })
            .await
        })
    }

    fn creation_kinds<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Vec<String>> {
        Box::pin(async move {
            let expense_probe = self.expense_probe.clone();
            self.execute(request, "work/intake", move |connection, _, facts| {
                let expense_probe = expense_probe.clone();
                Box::pin(async move {
                    let now = now_ms();
                    let expense_available = match expense_probe.as_deref() {
                        Some(probe) => expense_creation_available(
                            probe,
                            &mut *connection,
                            &facts.company_id,
                            TimestampMillis::new(now),
                        )
                        .await
                        .map_err(business)?,
                        None => false,
                    };
                    let scope = WorkCapabilityScope {
                        company_id: &facts.company_id,
                        user_id: &facts.user_id,
                        branch_id: facts.branch_id.as_deref(),
                        department_id: facts.department_id.as_deref(),
                        beta: facts.beta,
                    };
                    let capabilities = read_work_capabilities(
                        connection,
                        &scope,
                        now,
                        facts.inventory,
                        expense_available,
                    )
                    .await
                    .map_err(db)?;
                    Ok(capabilities.creation)
                })
            })
            .await
        })
    }

    fn expense_options<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Value> {
        Box::pin(async move {
            self.execute(request, "work/intake", |connection, _, facts| {
                Box::pin(async move {
                    let scope = ExpenseOptionsScope {
                        company_id: facts.company_id.clone(),
                        user_id: facts.user_id.clone(),
                        assignment_id: facts.assignment_id.clone(),
                        branch_id: facts.branch_id.clone(),
                        department_id: facts.department_id.clone(),
                        can_manage_people: facts.can_manage_people,
                        now_ms: now_ms(),
                    };
                    PgWorkIntakeReviewPeople::new(connection)
                        .expense_options(&scope)
                        .await
                })
            })
            .await
        })
    }

    fn leave_summary<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Value> {
        Box::pin(async move {
            let leave_probe = self.leave_probe.clone();
            self.execute(request, "work/intake", move |connection, _, facts| {
                let leave_probe = leave_probe.clone();
                Box::pin(async move {
                    let now = now_ms();
                    let purchase =
                        Self::leave_purchase_with(leave_probe.as_deref(), connection, facts, now)
                            .await?;
                    let scope = LeaveSummaryScope {
                        company_id: facts.company_id.clone(),
                        user_id: facts.user_id.clone(),
                        now_ms: now,
                        purchase,
                    };
                    PgWorkIntakeReviewPeople::new(connection)
                        .leave_summary(&scope)
                        .await
                })
            })
            .await
        })
    }

    fn request_page_options<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Value> {
        Box::pin(async move {
            self.execute(request, "work/intake", |connection, _, facts| {
                Box::pin(async move {
                    let service_scope =
                        active_staff_service_scope(connection, facts, now_ms()).await?;
                    let scope = RequestPageScope {
                        company_id: facts.company_id.clone(),
                        user_id: facts.user_id.clone(),
                        assignment_id: facts.assignment_id.clone(),
                        branch_id: facts.branch_id.clone(),
                        department_id: facts.department_id.clone(),
                        service_scope,
                    };
                    PgWorkIntakeReviewPeople::new(connection)
                        .request_page_options(&scope)
                        .await
                })
            })
            .await
        })
    }

    fn expense_detail<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, ExpenseDetailFact> {
        Box::pin(async move {
            let purchase_probe = self.expense_purchase_probe.clone();
            let headers = request.headers.clone();
            let id = id.to_owned();
            self.execute(request, "work/review", move |connection, current, facts| {
                let purchase_probe = purchase_probe.clone();
                let headers = headers.clone();
                let id = id.clone();
                Box::pin(async move {
                    let now = now_ms();
                    let actor = detail_actor(current, facts, now)?;
                    let purchase = Self::expense_purchase_with(
                        purchase_probe.as_deref(),
                        connection,
                        facts,
                        now,
                    )
                    .await?;
                    let scope = detail_scope(
                        purchase,
                        attachments_v2_readable(),
                        attachments_v2_read_only(),
                    );
                    let owner = owner_expense_detail(
                        connection,
                        &actor,
                        &scope,
                        &headers,
                        &id,
                        TimestampMillis::new(now),
                    )
                    .await
                    .map_err(business)?;
                    Ok(expense_detail_fact(owner))
                })
            })
            .await
        })
    }

    fn leave_detail<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, LeaveDetailFact> {
        Box::pin(async move {
            let headers = request.headers.clone();
            let id = id.to_owned();
            self.execute(request, "work/review", move |connection, current, facts| {
                let headers = headers.clone();
                let id = id.clone();
                Box::pin(async move {
                    let now = now_ms();
                    let actor = detail_actor(current, facts, now)?;
                    let scope = detail_scope(
                        None,
                        attachments_v2_readable(),
                        attachments_v2_read_only(),
                    );
                    let owner = owner_leave_detail(
                        connection,
                        &actor,
                        &scope,
                        &headers,
                        &id,
                        TimestampMillis::new(now),
                    )
                    .await
                    .map_err(business)?;
                    Ok(leave_detail_fact(owner))
                })
            })
            .await
        })
    }

    fn leave_evidence<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, Vec<AttachmentFact>> {
        Box::pin(async move {
            let headers = request.headers.clone();
            let id = id.to_owned();
            self.execute(request, "work/review", move |connection, current, facts| {
                let headers = headers.clone();
                let id = id.clone();
                Box::pin(async move {
                    let now = now_ms();
                    let actor = detail_actor(current, facts, now)?;
                    let scope = detail_scope(
                        None,
                        attachments_v2_readable(),
                        attachments_v2_read_only(),
                    );
                    let owner = owner_leave_evidence(
                        connection,
                        &actor,
                        &scope,
                        &headers,
                        &id,
                        TimestampMillis::new(now),
                    )
                    .await
                    .map_err(business)?;
                    Ok(owner.into_iter().map(attachment_fact).collect())
                })
            })
            .await
        })
    }

    fn task_detail<'a>(
        &'a self,
        _request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        _id: &'a str,
    ) -> WorkReviewFuture<'a, TaskDetailFact> {
        Box::pin(async move { Err(detail_unavailable()) })
    }

    fn request_detail<'a>(
        &'a self,
        _request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        _id: &'a str,
    ) -> WorkReviewFuture<'a, RequestDetailFact> {
        Box::pin(async move { Err(detail_unavailable()) })
    }

    fn flow<'a>(
        &'a self,
        _request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        _flow_kind: &'a str,
        _id: &'a str,
    ) -> WorkReviewFuture<'a, FlowFact> {
        Box::pin(async move { Err(detail_unavailable()) })
    }

    fn route_people<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        company_id: &'a str,
        user_ids: &'a [String],
    ) -> WorkReviewFuture<'a, Vec<RoutePersonFact>> {
        Box::pin(async move {
            let company = company_id.to_owned();
            let ids = user_ids.to_vec();
            self.execute(request, "work/review", move |connection, _, facts| {
                let company = company.clone();
                let ids = ids.clone();
                Box::pin(async move {
                    if facts.company_id != company {
                        return Err(scope_error());
                    }
                    let people = PgWorkIntakeReviewPeople::new(connection)
                        .route_people(&company, &ids)
                        .await?;
                    Ok(people
                        .into_iter()
                        .map(|(user_id, legal_name)| RoutePersonFact {
                            user_id,
                            legal_name,
                        })
                        .collect())
                })
            })
            .await
        })
    }

    fn requester<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        _context: &'a WorkIntakeReviewActorContext,
        company_id: &'a str,
        user_id: &'a str,
    ) -> WorkReviewFuture<'a, Option<String>> {
        Box::pin(async move {
            let company = company_id.to_owned();
            let user = user_id.to_owned();
            self.execute(request, "work/review", move |connection, _, facts| {
                let company = company.clone();
                let user = user.clone();
                Box::pin(async move {
                    if facts.company_id != company {
                        return Err(scope_error());
                    }
                    PgWorkIntakeReviewPeople::new(connection)
                        .requester_legal_name(&company, &user)
                        .await
                })
            })
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> WorkIntakeReviewActorFacts {
        WorkIntakeReviewActorFacts {
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: Some("b1".into()),
            department_id: Some("d1".into()),
            branch_slug: Some("bangkok".into()),
            department_slug: Some("sales".into()),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            role: "staff".into(),
            beta: false,
            session_id: "s1".into(),
            revision: 7,
            assignment_version: 3,
            identity_version: 11,
            role_revision: 5,
            hr_appointment_version: None,
            can_manage_people: true,
            inventory: InventoryPreparation {
                can_prepare_counts: false,
                can_prepare_transfers: false,
            },
        }
    }

    #[test]
    fn actor_context_maps_base_and_workforce_tuple() {
        let context = actor_context_from_facts("acme", &facts());
        assert_eq!(
            context.workspace_base,
            "/holdings/acme/branches/bangkok/departments/sales"
        );
        assert_eq!(context.company_id, "c1");
        assert_eq!(context.user_id, "u1");
        assert_eq!(context.assignment_id, "a1");
        let workforce = &context.workforce;
        assert_eq!(workforce.holding_id, "h1");
        assert_eq!(workforce.branch_id.as_deref(), Some("b1"));
        assert_eq!(workforce.department_id.as_deref(), Some("d1"));
        assert_eq!(workforce.role, "staff");
        assert_eq!(
            workforce.authority,
            Some(json!({"sessionId": "s1", "revision": 7, "assignmentVersion": 3}))
        );
        assert_eq!(workforce.identity_version, Some(json!(11)));
        assert_eq!(workforce.role_revision, Some(json!(5)));
        assert_eq!(workforce.hr_appointment_version, None);
    }

    #[test]
    fn actor_context_holding_scope_has_plain_base() {
        let mut plain = facts();
        plain.branch_slug = None;
        plain.department_slug = None;
        plain.hr_appointment_version = Some(9);
        let context = actor_context_from_facts("acme", &plain);
        assert_eq!(context.workspace_base, "/holdings/acme");
        assert_eq!(context.workforce.hr_appointment_version, Some(json!(9)));
    }

    #[test]
    fn inventory_preparation_requires_no_department_and_permission() {
        assert_eq!(
            inventory_preparation(None, true),
            InventoryPreparation {
                can_prepare_counts: true,
                can_prepare_transfers: true,
            }
        );
        assert!(!inventory_preparation(Some("d1"), true).can_prepare_counts);
        assert!(!inventory_preparation(None, false).can_prepare_transfers);
        assert!(!inventory_preparation(Some("d1"), false).can_prepare_counts);
    }

    #[test]
    fn in_service_workspace_matches_the_retained_rule() {
        assert!(in_service_workspace(
            "c1",
            None,
            None,
            "c1",
            Some("b1"),
            None
        ));
        assert!(in_service_workspace(
            "c1",
            Some("b1"),
            Some("d1"),
            "c1",
            Some("b1"),
            Some("d1")
        ));
        assert!(!in_service_workspace(
            "c1",
            Some("b1"),
            None,
            "c1",
            Some("b2"),
            None
        ));
        assert!(!in_service_workspace(
            "c1",
            Some("b1"),
            None,
            "c1",
            None,
            None
        ));
        assert!(!in_service_workspace("c2", None, None, "c1", None, None));
    }

    fn probe_error() -> PgTransactionError<BusinessError> {
        BusinessError::new(
            FailureKind::Unavailable,
            "LEAVE_PROBE_UNAVAILABLE",
            "Probe unavailable.",
        )
        .into()
    }

    #[tokio::test]
    async fn leave_purchase_disabled_bypasses_the_probe() {
        let controls = resolve_leave_purchase(PeopleEnforcementMode::Disabled, async {
            Err(probe_error())
        })
        .await
        .unwrap();
        assert_eq!(controls, None);
    }

    #[tokio::test]
    async fn leave_purchase_enabled_delegates_and_fails_closed_on_none() {
        let controls = resolve_leave_purchase(PeopleEnforcementMode::Enforced, async {
            Ok(Some(json!({"newWork": true})))
        })
        .await
        .unwrap();
        assert_eq!(controls, Some(json!({"newWork": true})));
        let denied = resolve_leave_purchase(PeopleEnforcementMode::Shadow, async { Ok(None) })
            .await
            .unwrap_err();
        match denied {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "WORK_INTAKE_REVIEW_BACKEND_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("business error expected"),
        }
        let failed = resolve_leave_purchase(PeopleEnforcementMode::Enforced, async {
            Err(probe_error())
        })
        .await
        .unwrap_err();
        match failed {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "LEAVE_PROBE_UNAVAILABLE");
            }
            PgTransactionError::Persistence(_) => panic!("business error expected"),
        }
    }

    #[test]
    fn active_staff_scope_sql_keeps_the_retained_guards() {
        assert!(SQL_ACTIVE_STAFF_SCOPE.contains("p.merged_into_id IS NULL"));
        assert!(SQL_ACTIVE_STAFF_SCOPE.contains("p.company_id=$1"));
        assert!(SQL_ACTIVE_STAFF_SCOPE.contains("a.valid_from<=$2 AND a.valid_until>$3"));
        assert!(SQL_ACTIVE_STAFF_SCOPE.contains("iam_same_person(p.user_id,$4,p.company_id)"));
    }

    #[test]
    fn detail_ports_fail_closed_unavailable() {
        let error = detail_unavailable();
        assert_eq!(error.code, "WORK_REVIEW_DETAIL_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn detail_actor_projects_sealed_tenant_scope() {
        let actor = detail_actor_from_facts(
            &facts(),
            vec!["expense.read".into(), "leave.evidence.read".into()],
            vec!["u-alias".into()],
            9_000_000_000_000,
        );
        assert_eq!(actor.user_id, "u1");
        assert_eq!(actor.holding_id, "h1");
        assert_eq!(actor.company_id, "c1");
        assert_eq!(actor.branch_id.as_deref(), Some("b1"));
        assert_eq!(actor.department_id.as_deref(), Some("d1"));
        assert_eq!(actor.assignment_id, "a1");
        assert_eq!(actor.role, "staff");
        assert_eq!(
            actor.permissions,
            vec!["expense.read".to_owned(), "leave.evidence.read".to_owned()]
        );
        assert_eq!(actor.person_user_ids, vec!["u-alias".to_owned()]);
        assert_eq!(actor.expires_at, 9_000_000_000_000);
        assert_eq!(
            actor.work_context,
            "3bfac9a64fef2c64a11ec4f4ae6430efbde2e8fdb52aacad81bb2a81856e91bc"
        );
    }

    #[test]
    fn detail_actor_holding_scope_work_context() {
        let mut plain = facts();
        plain.branch_id = None;
        plain.department_id = None;
        let actor = detail_actor_from_facts(&plain, vec![], vec![], 9_000_000_000_000);
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id, None);
        assert_eq!(
            actor.work_context,
            "7174dda12b5ccd659a03881f44c8f2739527b6bce33b9522f16ae4b849c04a11"
        );
    }

    #[test]
    fn expired_authority_is_conflict_at_the_boundary() {
        let error = unexpired(100, 100).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert!(unexpired(101, 100).is_ok());
        assert!(unexpired(99, 100).is_err());
    }

    #[tokio::test]
    async fn expense_purchase_disabled_bypasses_the_probe() {
        let purchase =
            resolve_expense_detail_purchase(PeopleEnforcementMode::Disabled, async {
                Err(probe_error())
            })
            .await
            .unwrap();
        assert_eq!(purchase, None);
    }

    #[tokio::test]
    async fn expense_purchase_enabled_delegates_and_propagates() {
        let fixture = ExpenseDetailPurchase {
            new_work: true,
            settle_existing: false,
            history: true,
        };
        let purchase =
            resolve_expense_detail_purchase(PeopleEnforcementMode::Enforced, async {
                Ok(fixture)
            })
            .await
            .unwrap();
        assert_eq!(purchase, Some(fixture));
        let failed = resolve_expense_detail_purchase(PeopleEnforcementMode::Shadow, async {
            Err(probe_error())
        })
        .await
        .unwrap_err();
        match failed {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "LEAVE_PROBE_UNAVAILABLE");
            }
            PgTransactionError::Persistence(_) => panic!("business error expected"),
        }
    }

    #[test]
    fn detail_scope_maps_purchase_and_attachment_flags() {
        let scope = detail_scope(
            Some(ExpenseDetailPurchase {
                new_work: true,
                settle_existing: false,
                history: true,
            }),
            true,
            false,
        );
        assert_eq!(
            scope.purchase,
            Some(ExpenseWorkPurchase {
                new_work: true,
                settle_existing: false,
                history: true,
            })
        );
        assert!(scope.attachments_v2_readable);
        assert!(!scope.attachments_v2_read_only);
        let disabled = detail_scope(None, false, true);
        assert_eq!(disabled.purchase, None);
        assert!(!disabled.attachments_v2_readable);
        assert!(disabled.attachments_v2_read_only);
    }

    #[test]
    fn expense_fact_mapping_is_field_exact() {
        let mapped = expense_detail_fact(OwnerExpenseDetailFact {
            merchant: Some("Cafe".into()),
            legal_name: Some("Owner User".into()),
            status: "in_review".into(),
            version: 4,
            business_purpose: Some("Team books".into()),
            description: Some("Receipts".into()),
            currency: "THB".into(),
            amount_minor: 10_000,
            tax_minor: 700,
            expense_date: Some("2026-11-01".into()),
            request_kind: "expense".into(),
            workflow_stage: "department_approval".into(),
            attachments: vec![OwnerAttachmentFact {
                id: "att-1".into(),
                original_name: "receipt.pdf".into(),
                media_type: Some("application/pdf".into()),
                bytes: 2048,
                set_id: Some("set-1".into()),
                preview_available: true,
            }],
            approval: Some(OwnerApprovalViewFact {
                steps: vec![
                    OwnerApprovalStepFact {
                        stage: Some("department".into()),
                        authority: "role:manager".into(),
                        approver_name: Some("Manager One".into()),
                        state: "pending".into(),
                        ordinal: 1,
                    },
                    OwnerApprovalStepFact {
                        stage: None,
                        authority: "role:finance".into(),
                        approver_name: None,
                        state: "waiting".into(),
                        ordinal: 2,
                    },
                ],
                blocked_reason: Some("Waiting on manager.".into()),
                current_approver_name: Some("Manager One".into()),
                current_approver_ordinal: Some(1),
            }),
            permitted_actions: vec!["approve".into(), "reject".into()],
        });
        assert_eq!(mapped.merchant.as_deref(), Some("Cafe"));
        assert_eq!(mapped.legal_name.as_deref(), Some("Owner User"));
        assert_eq!(mapped.status, "in_review");
        assert_eq!(mapped.version, 4);
        assert_eq!(mapped.business_purpose.as_deref(), Some("Team books"));
        assert_eq!(mapped.description.as_deref(), Some("Receipts"));
        assert_eq!(mapped.currency, "THB");
        assert_eq!(mapped.amount_minor, 10_000);
        assert_eq!(mapped.tax_minor, 700);
        assert_eq!(mapped.expense_date.as_deref(), Some("2026-11-01"));
        assert_eq!(mapped.request_kind, "expense");
        assert_eq!(mapped.workflow_stage, "department_approval");
        assert_eq!(mapped.attachments.len(), 1);
        assert_eq!(mapped.attachments[0].id, "att-1");
        assert_eq!(mapped.attachments[0].original_name, "receipt.pdf");
        assert_eq!(
            mapped.attachments[0].media_type.as_deref(),
            Some("application/pdf")
        );
        assert_eq!(mapped.attachments[0].bytes, 2048);
        assert_eq!(mapped.attachments[0].set_id.as_deref(), Some("set-1"));
        assert!(mapped.attachments[0].preview_available);
        let approval = mapped.approval.as_ref().unwrap();
        assert_eq!(approval.steps.len(), 2);
        assert_eq!(approval.steps[0].stage.as_deref(), Some("department"));
        assert_eq!(approval.steps[0].authority, "role:manager");
        assert_eq!(approval.steps[0].approver_name.as_deref(), Some("Manager One"));
        assert_eq!(approval.steps[0].state, "pending");
        assert_eq!(approval.steps[0].ordinal, 1);
        assert_eq!(approval.steps[1].stage, None);
        assert_eq!(approval.steps[1].approver_name, None);
        assert_eq!(approval.blocked_reason.as_deref(), Some("Waiting on manager."));
        assert_eq!(
            approval.current_approver_name.as_deref(),
            Some("Manager One")
        );
        assert_eq!(approval.current_approver_ordinal, Some(1));
        assert_eq!(mapped.permitted_actions, vec!["approve", "reject"]);
    }

    #[test]
    fn leave_fact_mapping_is_field_exact() {
        let mapped = leave_detail_fact(OwnerLeaveDetailFact {
            number: "LV-1".into(),
            created_by: "u1".into(),
            state: "pending_approval".into(),
            version: 2,
            handover_note: "Cover: u2".into(),
            leave_type_name: Some("Annual".into()),
            start_date: "2026-12-01".into(),
            end_date: Some("2026-12-03".into()),
            requested_units: "3".into(),
            cancellation_state: "".into(),
            approval: None,
            permitted_actions: vec!["approve".into()],
        });
        assert_eq!(mapped.number, "LV-1");
        assert_eq!(mapped.created_by, "u1");
        assert_eq!(mapped.state, "pending_approval");
        assert_eq!(mapped.version, 2);
        assert_eq!(mapped.handover_note, "Cover: u2");
        assert_eq!(mapped.leave_type_name.as_deref(), Some("Annual"));
        assert_eq!(mapped.start_date, "2026-12-01");
        assert_eq!(mapped.end_date.as_deref(), Some("2026-12-03"));
        assert_eq!(mapped.requested_units, "3");
        assert_eq!(mapped.cancellation_state, "");
        assert_eq!(mapped.approval, None);
        assert_eq!(mapped.permitted_actions, vec!["approve"]);
    }
}
