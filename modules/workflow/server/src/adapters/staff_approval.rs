//! Native Workflow approval ports for Staff Work and owner record kinds.
//!
//! These ports own the retained owner-local branch of
//! `createApprovalPlanningApplication` (`openApproval`, `approvalView`,
//! `prepareDecision` and `closeApprovals`). The `*_staff_*` entry points are
//! the Staff Work task branch; the `*_owner_*` entry points generalize the same
//! transaction-local SQL and guards to expense, leave, leave_cancellation and
//! overtime. Every statement runs directly on the caller's retained
//! `&mut sqlx::PgConnection`; there is no staged effect list, no notification
//! row and no dependency on the Organization or People crates. `hr_people` is
//! read only to resolve approver/actor display names.
//!
//! Route computation, live assignment/department/HR authority, expense pool
//! eligibility, record state transitions and notification rows remain the
//! owning crates' and composition's duties. This adapter never infers or
//! fabricates an approval: it refuses missing, stale, blocked, illegal-kind or
//! self-approving decisions with the retained policy codes.
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

use crate::adapters::postgres_commands::validate_key;

const INSTANCE_CURRENT_STEP_MISSING: &str = "The current approval step is missing.";
const CURRENT_APPROVER_MISSING: &str = "Only the named approver of the current step can decide.";
const SELF_APPROVAL_MESSAGE: &str = "This approval would be a self-approval.";
const MAX_STEP_FIELDS: usize = 500;

#[derive(Clone, Debug)]
pub struct StaffApprovalStep {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot_json: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OpenStaffApproval<'a> {
    pub key: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub task_id: &'a str,
    pub phase: &'a str,
    pub requester_user_id: &'a str,
    pub assignee_user_id: Option<&'a str>,
    pub record_version: i64,
    pub steps: &'a [StaffApprovalStep],
    pub now: i64,
    /// Retained `route.blockedReason`: a truthy reason refuses the
    /// open with `409 APPROVAL_ROUTE_BLOCKED` before any write.
    pub blocked_reason: Option<&'a str>,
}

impl<'a> OpenStaffApproval<'a> {
    /// Attach the route blocked reason (see the field doc).
    pub fn with_blocked_reason(mut self, reason: &'a str) -> Self {
        self.blocked_reason = Some(reason);
        self
    }
}

#[derive(Clone, Debug)]
pub struct OpenOwnerApproval<'a> {
    pub key: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub record_id: &'a str,
    pub phase: &'a str,
    pub requester_user_id: &'a str,
    pub assignee_user_id: Option<&'a str>,
    pub record_version: i64,
    pub steps: &'a [StaffApprovalStep],
    pub now: i64,
    pub kind: &'a str,
    /// Retained `route.blockedReason`: a truthy reason refuses the
    /// open with `409 APPROVAL_ROUTE_BLOCKED` before any write.
    pub blocked_reason: Option<&'a str>,
}

impl<'a> OpenOwnerApproval<'a> {
    /// Attach the route blocked reason (see the field doc).
    pub fn with_blocked_reason(mut self, reason: &'a str) -> Self {
        self.blocked_reason = Some(reason);
        self
    }
}

/// Retained blocked-route refusal (`openApproval` first statement):
/// `409 APPROVAL_ROUTE_BLOCKED`. The retained error carries the
/// route reason as its message; `BusinessError.message` is
/// `&'static str`, so the dynamic reason cannot ride verbatim —
/// callers that surface reason text keep their own blocked outcome
/// (composition route computation already does) and use this code
/// as the refusal gate.
pub fn route_blocked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "APPROVAL_ROUTE_BLOCKED",
        "The approval route is blocked.",
    )
}

/// The retained truthiness gate: only a non-empty reason blocks.
fn blocked_refusal(reason: Option<&str>) -> Option<BusinessError> {
    reason
        .filter(|reason| !reason.is_empty())
        .map(|_| route_blocked())
}

#[derive(Clone, Debug)]
pub struct StaffApprovalView {
    pub state: String,
    pub phase: Option<String>,
    pub can_decide: bool,
    pub blocked_reason: Option<String>,
    pub steps: Value,
}

#[derive(Clone, Debug)]
pub struct StaffDecision {
    pub phase: String,
    pub final_decision: bool,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_APPROVAL_UNAVAILABLE",
        "The workflow approval is unavailable.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TASK_APPROVAL_CHANGED",
        "The task approval changed; reload before deciding.",
    )
}

fn phase_invalid() -> BusinessError {
    BusinessError::invalid(
        "TASK_APPROVAL_PHASE_INVALID",
        "Use a start or completion task approval phase.",
    )
}

fn owner_phase_invalid() -> BusinessError {
    BusinessError::invalid(
        "OWNER_APPROVAL_PHASE_INVALID",
        "Use a request, start or completion approval phase.",
    )
}

/// The owner vertical covers the four Workflow-owned expense/leave/overtime
/// kinds. Legal decisions remain in the Legal owner with document and signer
/// checks, and task decisions stay on the dedicated Staff Work ports.
fn validate_owner_kind(kind: &str) -> Result<(), BusinessError> {
    if matches!(
        kind,
        "expense" | "leave" | "leave_cancellation" | "overtime"
    ) {
        return Ok(());
    }
    if kind == "legal" {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "LEGAL_OWNER_REQUIRED",
            "Use the Legal approval endpoint with record access checks.",
        ));
    }
    Err(BusinessError::invalid(
        "OWNER_APPROVAL_KIND_INVALID",
        "Use an expense, leave, leave_cancellation or overtime approval.",
    ))
}

fn not_pending() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "APPROVAL_NOT_PENDING",
        "Only a pending approval can be decided.",
    )
}

fn step_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "APPROVAL_STEP_MISSING",
        INSTANCE_CURRENT_STEP_MISSING,
    )
}

fn current_approver_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CURRENT_APPROVER_REQUIRED",
        CURRENT_APPROVER_MISSING,
    )
}

fn self_approval() -> BusinessError {
    BusinessError::invalid("SELF_APPROVAL", SELF_APPROVAL_MESSAGE)
}

const CURRENT_ASSIGNMENT_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments \
    WHERE user_id=$1 AND company_id=$2 AND revoked_at IS NULL \
    AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
    AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
    AND valid_from<=$3 AND valid_until>$4 \
    AND ($5::text IS NULL OR iam_role_allows(role,company_id,'workflow.'||$5)))";

fn require_current_assignment(authorized: bool) -> Result<(), BusinessError> {
    if authorized {
        Ok(())
    } else {
        Err(current_approver_required())
    }
}

async fn check_current_assignment(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
    required_role: Option<&str>,
) -> Result<(), BusinessError> {
    let authorized: bool = persistence(
        sqlx::query_scalar(CURRENT_ASSIGNMENT_SQL)
            .bind(user_id)
            .bind(company_id)
            .bind(now)
            .bind(now)
            .bind(required_role)
            .fetch_one(&mut *connection)
            .await,
    )?;
    require_current_assignment(authorized)
}

fn reason_required() -> BusinessError {
    BusinessError::invalid(
        "REASON_REQUIRED",
        "Explain why this work is being rejected.",
    )
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key was already used for a different approval decision.",
    )
}

fn persistence<T>(result: Result<T, sqlx::Error>) -> Result<T, BusinessError> {
    result.map_err(|_| unavailable())
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|failure| failure.code())
        .as_deref()
        == Some("23505")
}

fn bounded(value: &str) -> String {
    value.chars().take(MAX_STEP_FIELDS).collect()
}

fn pool_ids(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|value| serde_json::from_str::<Vec<String>>(value).ok())
        .unwrap_or_default()
}

fn in_pool(step: &StepRow, user_id: &str) -> bool {
    step.approver_user_id == user_id
        || pool_ids(step.approver_pool_json.as_deref())
            .iter()
            .any(|candidate| candidate == user_id)
}

#[derive(Clone, Debug)]
struct DecisionRow {
    action: String,
    actor_user_id: String,
    actor_name: Option<String>,
    reason: String,
    created_at: i64,
}

#[derive(Clone, Debug)]
struct StepRow {
    id: String,
    ordinal: i64,
    approver_user_id: String,
    authority: String,
    state: String,
    approver_pool_json: Option<String>,
    required_role: Option<String>,
    stage: Option<String>,
    route_snapshot_json: Option<String>,
    approver_name: Option<String>,
    decision: Option<DecisionRow>,
}

impl StepRow {
    fn to_json(&self) -> Value {
        let decision = match &self.decision {
            Some(decision) => json!({
                "action": decision.action,
                "actorUserId": decision.actor_user_id,
                "actorName": decision.actor_name.as_deref().map(bounded),
                "reason": bounded(&decision.reason),
                "createdAt": decision.created_at,
            }),
            None => Value::Null,
        };
        json!({
            "id": self.id,
            "ordinal": self.ordinal,
            "approverUserId": self.approver_user_id,
            "approverName": self.approver_name.as_deref().map(bounded),
            "authority": self.authority,
            "state": self.state,
            "requiredRole": self.required_role,
            "stage": self.stage,
            "routeSnapshotJson": self.route_snapshot_json,
            "decidedAt": self.decision.as_ref().map(|decision| decision.created_at),
            "decision": decision,
        })
    }
}

#[derive(Clone, Debug)]
struct InstanceRow {
    id: String,
    phase: String,
    requester_user_id: String,
    assignee_user_id: Option<String>,
    state: String,
    current_step: i64,
    blocked_reason: Option<String>,
    version: i64,
}

/// Full current approval instance (retained TS `ApprovalInstance`,
/// `domain/approvals.ts`) as read by `currentApproval`. Read-only:
/// any kind the retained reader served may be read here, including
/// `legal` (the Legal adapter reads its instance through this port
/// and keeps its own document/signer checks) and `task`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalInstance {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_type: String,
    pub record_id: String,
    pub phase: String,
    pub cycle: i64,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub state: String,
    pub current_step: i64,
    pub blocked_reason: Option<String>,
    pub version: i64,
    pub created_at: i64,
}

/// Retained `currentApproval(kind, id, companyId)`: the latest
/// instance for the record, or `None` when no cycle exists.
pub async fn current_approval(
    connection: &mut PgConnection,
    company_id: &str,
    kind: &str,
    record_id: &str,
) -> Result<Option<ApprovalInstance>, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let row = persistence(
        sqlx::query(
            "SELECT id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,\
             requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at \
             FROM approval_instances WHERE record_type=$3 AND record_id=$1 AND company_id=$2 \
             ORDER BY insertion_order DESC LIMIT 1",
        )
        .bind(record_id)
        .bind(company.as_str())
        .bind(kind)
        .fetch_optional(&mut *connection)
        .await,
    )?;
    row.map(|row| {
        Ok(ApprovalInstance {
            id: persistence(row.try_get("id"))?,
            company_id: persistence(row.try_get("company_id"))?,
            branch_id: persistence(row.try_get("branch_id"))?,
            department_id: persistence(row.try_get("department_id"))?,
            record_type: persistence(row.try_get("record_type"))?,
            record_id: persistence(row.try_get("record_id"))?,
            phase: persistence(row.try_get("phase"))?,
            cycle: persistence(row.try_get("cycle"))?,
            requester_user_id: persistence(row.try_get("requester_user_id"))?,
            assignee_user_id: persistence(row.try_get("assignee_user_id"))?,
            state: persistence(row.try_get("state"))?,
            current_step: persistence(row.try_get("current_step"))?,
            blocked_reason: persistence(row.try_get("blocked_reason"))?,
            version: persistence(row.try_get("version"))?,
            created_at: persistence(row.try_get("created_at"))?,
        })
    })
    .transpose()
}

async fn read_latest_instance(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
    kind: &str,
    lock: bool,
) -> Result<Option<InstanceRow>, BusinessError> {
    const CURRENT: &str = "SELECT id,phase,requester_user_id,assignee_user_id,\
         state,current_step,blocked_reason,version FROM approval_instances \
         WHERE record_type=$3 AND record_id=$1 AND company_id=$2 \
         ORDER BY insertion_order DESC LIMIT 1";
    const LOCKED: &str = "SELECT id,phase,requester_user_id,assignee_user_id,\
         state,current_step,blocked_reason,version FROM approval_instances \
         WHERE record_type=$3 AND record_id=$1 AND company_id=$2 \
         ORDER BY insertion_order DESC LIMIT 1 FOR UPDATE";
    let row = if lock {
        persistence(
            sqlx::query(LOCKED)
                .bind(record_id)
                .bind(company_id)
                .bind(kind)
                .fetch_optional(&mut *connection)
                .await,
        )?
    } else {
        persistence(
            sqlx::query(CURRENT)
                .bind(record_id)
                .bind(company_id)
                .bind(kind)
                .fetch_optional(&mut *connection)
                .await,
        )?
    };
    row.map(|row| {
        Ok(InstanceRow {
            id: persistence(row.try_get("id"))?,
            phase: persistence(row.try_get("phase"))?,
            requester_user_id: persistence(row.try_get("requester_user_id"))?,
            assignee_user_id: persistence(row.try_get("assignee_user_id"))?,
            state: persistence(row.try_get("state"))?,
            current_step: persistence(row.try_get("current_step"))?,
            blocked_reason: persistence(row.try_get("blocked_reason"))?,
            version: persistence(row.try_get("version"))?,
        })
    })
    .transpose()
}

async fn read_steps(
    connection: &mut PgConnection,
    instance_id: &str,
    company_id: &str,
) -> Result<Vec<StepRow>, BusinessError> {
    let rows = persistence(
        sqlx::query(
            "SELECT s.id,s.ordinal,s.approver_user_id,s.authority,s.state,\
             s.approver_pool_json,s.required_role,s.stage,s.route_snapshot_json,\
             p.legal_name approver_name,\
             d.action,d.actor_user_id,d.reason,d.created_at,pa.legal_name actor_name \
             FROM approval_steps s \
             LEFT JOIN hr_people p ON p.user_id=s.approver_user_id \
             AND p.company_id=$2 AND p.merged_into_id IS NULL \
             LEFT JOIN LATERAL (SELECT action,actor_user_id,reason,created_at \
             FROM approval_decisions WHERE step_id=s.id \
             ORDER BY insertion_order DESC LIMIT 1) d ON TRUE \
             LEFT JOIN hr_people pa ON pa.user_id=d.actor_user_id \
             AND pa.company_id=$2 AND pa.merged_into_id IS NULL \
             WHERE s.instance_id=$1 ORDER BY s.ordinal LIMIT 100",
        )
        .bind(instance_id)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await,
    )?;
    rows.iter()
        .map(|row| {
            let decision = match persistence(row.try_get::<Option<String>, _>("action"))? {
                Some(action) => Some(DecisionRow {
                    action,
                    actor_user_id: persistence(row.try_get("actor_user_id"))?,
                    actor_name: persistence(row.try_get("actor_name"))?,
                    reason: persistence(row.try_get("reason"))?,
                    created_at: persistence(row.try_get("created_at"))?,
                }),
                None => None,
            };
            Ok(StepRow {
                id: persistence(row.try_get("id"))?,
                ordinal: persistence(row.try_get("ordinal"))?,
                approver_user_id: persistence(row.try_get("approver_user_id"))?,
                authority: persistence(row.try_get("authority"))?,
                state: persistence(row.try_get("state"))?,
                approver_pool_json: persistence(row.try_get("approver_pool_json"))?,
                required_role: persistence(row.try_get("required_role"))?,
                stage: persistence(row.try_get("stage"))?,
                route_snapshot_json: persistence(row.try_get("route_snapshot_json"))?,
                approver_name: persistence(row.try_get("approver_name"))?,
                decision,
            })
        })
        .collect()
}

fn current_step<'a>(instance: &InstanceRow, steps: &'a [StepRow]) -> Option<&'a StepRow> {
    steps
        .iter()
        .find(|step| step.ordinal == instance.current_step)
}

/// Owner-local decision eligibility. It mirrors the retained task rules and
/// `named_task_authority`: the named approver or pool member may decide, but
/// the assignee must never decide, and the requester cannot decide their own
/// start approval. Live assignment/staff/role authority stays in composition.
fn can_decide(
    instance: &InstanceRow,
    step: Option<&StepRow>,
    user_id: &str,
    role: &str,
) -> (bool, Option<String>) {
    if instance.state != "pending" {
        return (false, instance.blocked_reason.clone());
    }
    if let Some(reason) = &instance.blocked_reason {
        return (false, Some(reason.clone()));
    }
    let Some(step) = step else {
        return (false, Some(INSTANCE_CURRENT_STEP_MISSING.into()));
    };
    if step.state != "pending" {
        return (
            false,
            Some("The current approval step is not pending.".into()),
        );
    }
    if !in_pool(step, user_id) {
        return (false, Some(CURRENT_APPROVER_MISSING.into()));
    }
    if instance.assignee_user_id.as_deref() == Some(user_id) {
        return (false, Some(SELF_APPROVAL_MESSAGE.into()));
    }
    if instance.phase != "completion" && instance.requester_user_id == user_id {
        return (false, Some(SELF_APPROVAL_MESSAGE.into()));
    }
    if let Some(required_role) = &step.required_role
        && role != required_role
    {
        return (false, Some(CURRENT_APPROVER_MISSING.into()));
    }
    (true, None)
}
/// Step facts the retained `stepBlock` reads (subset of the TS
/// `ApprovalStep` row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalStepInfo {
    pub ordinal: i64,
    pub approver_user_id: String,
    pub authority: String,
    pub approver_pool_json: Option<String>,
    pub stage: Option<String>,
    pub route_snapshot_json: Option<String>,
}

/// Live eligibility facts `stepBlock` resolves through owner ports
/// (`departmentStepEligible`, `appointedHrEligible`,
/// `expensePoolCandidates`, `activeStaff`, `currentPersonPrincipals`,
/// `eligibleRoleUsers`); composition supplies them precomputed, so
/// [`approval_step_block`] stays pure and order-exact.
#[derive(Clone, Debug, Default)]
pub struct StepBlockFacts {
    pub department_step_eligible: bool,
    pub appointed_hr_eligible: bool,
    pub expense_pool_has_eligible: bool,
    pub approver_active: bool,
    pub assignee_active: bool,
    pub eligible_role_user: bool,
    /// `(user_id, person_id)` principal resolutions; a user with no
    /// entry resolves to itself, as in the retained `?? id` fallback.
    pub principal_ids: Vec<(String, String)>,
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Null) | Some(Value::Bool(false)) | None => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(_) => true,
    }
}

/// Retained `stepBlock(instance, step, steps)`: the reason the
/// current step cannot be decided, or `None` when it may proceed.
/// Branch order and messages are byte-identical to the TS port;
/// live authority/pool/principal resolution is caller-supplied
/// facts (see [`StepBlockFacts`]).
pub fn approval_step_block(
    instance: &ApprovalInstance,
    step: &ApprovalStepInfo,
    steps: &[ApprovalStepInfo],
    facts: &StepBlockFacts,
) -> Option<String> {
    let snapshot: Value = serde_json::from_str(step.route_snapshot_json.as_deref().unwrap_or("{}"))
        .unwrap_or(Value::Null);
    let appointed = truthy(snapshot.get("appointedPersonId"));
    if step.stage.as_deref() == Some("department_approval")
        && snapshot.get("departmentPolicyVersion").is_some()
        && !facts.department_step_eligible
    {
        return Some(
            "The selected department approver no longer occupies the saved position. \
             Reroute with a reason."
                .into(),
        );
    }
    if step.stage.as_deref() == Some("hr_approval") && appointed && !facts.appointed_hr_eligible {
        return Some("The appointed HR reviewer is unavailable. Reroute with a reason.".into());
    }
    if instance.record_type == "expense"
        && step
            .approver_pool_json
            .as_deref()
            .is_some_and(|pool| !pool.is_empty())
    {
        return if facts.expense_pool_has_eligible {
            None
        } else {
            Some(
                "No eligible independent reviewer remains. \
                 Resolve this approval in Administration."
                    .into(),
            )
        };
    }
    // Retained try/catch arm: either active-staff read failing
    // surfaces as the unavailable message.
    if !facts.approver_active || (instance.assignee_user_id.is_some() && !facts.assignee_active) {
        return Some(
            "The assigned approver is unavailable. \
             An administrator must reroute with a reason."
                .into(),
        );
    }
    let principal = |user_id: &str| -> String {
        facts
            .principal_ids
            .iter()
            .find(|(user, _)| user == user_id)
            .map(|(_, person)| person.clone())
            .unwrap_or_else(|| user_id.to_owned())
    };
    if (instance
        .assignee_user_id
        .as_deref()
        .is_some_and(|assignee| principal(assignee) == principal(&step.approver_user_id)))
        || (instance.phase != "completion"
            && principal(&instance.requester_user_id) == principal(&step.approver_user_id))
    {
        return Some("This approval would be a self-approval.".into());
    }
    if (step.authority == "hr_admin" && !appointed) || step.authority == "holding_owner" {
        if !facts.eligible_role_user {
            return Some(
                "The assigned approver no longer has the required company or HR authority.".into(),
            );
        }
        if step.authority == "hr_admin"
            && steps.iter().any(|earlier| {
                earlier.ordinal < step.ordinal
                    && principal(&earlier.approver_user_id) == principal(&step.approver_user_id)
            })
        {
            return Some("The HR decision must be independent of the department decision.".into());
        }
    }
    None
}

/// Open one task approval cycle on the caller's transaction.
///
/// The instance id is `approval-{key}`; replaying the same key returns the
/// already-committed instance without superseding it or creating another cycle.
pub async fn open_staff_approval(
    connection: &mut PgConnection,
    request: OpenStaffApproval<'_>,
) -> Result<String, BusinessError> {
    // Retained precedence: the blocked-route refusal precedes every
    // read/write (including idempotent replay) in `openApproval`.
    if let Some(error) = blocked_refusal(request.blocked_reason) {
        return Err(error);
    }
    if !matches!(request.phase, "start" | "completion") {
        return Err(phase_invalid());
    }
    if request.task_id.is_empty() {
        return Err(BusinessError::invalid(
            "TASK_APPROVAL_INPUT_INVALID",
            "Review the task approval request and try again.",
        ));
    }
    open_approval_inner(
        connection,
        OpenParams {
            key: request.key,
            company_id: request.company_id,
            branch_id: request.branch_id,
            department_id: request.department_id,
            record_id: request.task_id,
            phase: request.phase,
            requester_user_id: request.requester_user_id,
            assignee_user_id: request.assignee_user_id,
            steps: request.steps,
            now: request.now,
            kind: "task",
        },
    )
    .await
}

/// Open one owner approval cycle (expense, leave, leave_cancellation or
/// overtime) on the caller's transaction. Route computation, live authority
/// and notification rows stay with the owning crate/composition; this port owns
/// only the Workflow instance, its steps and the cycle bookkeeping.
pub async fn open_owner_approval(
    connection: &mut PgConnection,
    request: OpenOwnerApproval<'_>,
) -> Result<String, BusinessError> {
    // Retained precedence: blocked route refuses before validation
    // reads, replay checks, supersede or any write.
    if let Some(error) = blocked_refusal(request.blocked_reason) {
        return Err(error);
    }
    validate_owner_kind(request.kind)?;
    if request.phase.is_empty() {
        return Err(owner_phase_invalid());
    }
    if request.record_id.is_empty() {
        return Err(BusinessError::invalid(
            "OWNER_APPROVAL_INPUT_INVALID",
            "Review the approval request and try again.",
        ));
    }
    open_approval_inner(
        connection,
        OpenParams {
            key: request.key,
            company_id: request.company_id,
            branch_id: request.branch_id,
            department_id: request.department_id,
            record_id: request.record_id,
            phase: request.phase,
            requester_user_id: request.requester_user_id,
            assignee_user_id: request.assignee_user_id,
            steps: request.steps,
            now: request.now,
            kind: request.kind,
        },
    )
    .await
}

/// Retained pool encoding (`openApproval`, approvals.ts:244):
/// `candidateUserIds` present encodes the JSON pool **unless** the
/// route snapshot carries a `departmentPolicyVersion` key (any
/// value), in which case the named approver alone stands. The
/// native step carries candidates as a plain list, so an empty
/// list reads as the retained absent arm (`null`); a present-but-
/// empty TS list would encode `"[]"` — a degenerate route shape no
/// builder emits, documented here rather than modelled.
pub fn approval_pool_json(step: &StaffApprovalStep) -> Result<Option<String>, BusinessError> {
    if step.candidate_user_ids.is_empty() {
        return Ok(None);
    }
    let department_policy = step.snapshot_json.as_deref().is_some_and(|text| {
        serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .is_some_and(|object| object.contains_key("departmentPolicyVersion"))
    });
    if department_policy {
        return Ok(None);
    }
    serde_json::to_string(&step.candidate_user_ids)
        .map(Some)
        .map_err(|_| {
            BusinessError::invalid(
                "TASK_APPROVAL_STEPS_INVALID",
                "Choose an ordered set of approvers.",
            )
        })
}

struct OpenParams<'a> {
    key: &'a str,
    company_id: &'a str,
    branch_id: Option<&'a str>,
    department_id: Option<&'a str>,
    record_id: &'a str,
    phase: &'a str,
    requester_user_id: &'a str,
    assignee_user_id: Option<&'a str>,
    steps: &'a [StaffApprovalStep],
    now: i64,
    kind: &'a str,
}

async fn open_approval_inner(
    connection: &mut PgConnection,
    params: OpenParams<'_>,
) -> Result<String, BusinessError> {
    let OpenParams {
        key,
        company_id,
        branch_id,
        department_id,
        record_id,
        phase,
        requester_user_id,
        assignee_user_id,
        steps,
        now,
        kind,
    } = params;
    validate_key(key)?;
    let company = CompanyId::new(company_id)?;
    let instance_id = format!("approval-{}", key);

    if let Some(existing) = read_instance_identity(connection, &instance_id).await? {
        if existing.matches(company.as_str(), record_id, phase, &instance_id, kind) {
            return Ok(instance_id);
        }
        return Err(idempotency_conflict());
    }

    // Retained previous-cycle read (registered plan
    // `wf_native_open_approval_previous`, byte-identical): no
    // company predicate — the cycle aggregate spans companies in
    // the Holding store exactly as the retained TS point read did.
    let cycle: i64 = persistence(
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(cycle),0) FROM approval_instances \
             WHERE record_type=$1 AND record_id=$2 AND phase=$3",
        )
        .bind(kind)
        .bind(record_id)
        .bind(phase)
        .fetch_one(&mut *connection)
        .await,
    )?;
    let cycle = cycle.checked_add(1).ok_or_else(|| {
        BusinessError::invalid(
            "TASK_APPROVAL_CYCLE_INVALID",
            "The approval cycle is invalid.",
        )
    })?;

    // Retained supersede statement (registered plan
    // `wf_openapproval`, verbatim): no company predicate.
    persistence(
        sqlx::query(
            "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$1 \
             WHERE record_type=$2 AND record_id=$3 \
             AND state IN ('pending','blocked')",
        )
        .bind(now)
        .bind(kind)
        .bind(record_id)
        .execute(&mut *connection)
        .await,
    )?;

    let state = if steps.is_empty() {
        "approved"
    } else {
        "pending"
    };
    let inserted = sqlx::query(
        "INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,\
         record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,version,\
         created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,0,1,$12,$12)",
    )
    .bind(&instance_id)
    .bind(company.as_str())
    .bind(branch_id)
    .bind(department_id)
    .bind(kind)
    .bind(record_id)
    .bind(phase)
    .bind(cycle)
    .bind(requester_user_id)
    .bind(assignee_user_id)
    .bind(state)
    .bind(now)
    .execute(&mut *connection)
    .await;

    if let Err(error) = inserted {
        // A concurrent commit with the same key is still an idempotent success
        // when it produced the exact same kind/record/phase instance.
        if is_unique_violation(&error) {
            if let Some(existing) = read_instance_identity(connection, &instance_id).await?
                && existing.matches(company.as_str(), record_id, phase, &instance_id, kind)
            {
                return Ok(instance_id);
            }
            return Err(idempotency_conflict());
        }
        return Err(unavailable());
    }

    for (ordinal, step) in steps.iter().enumerate() {
        let ordinal = i64::try_from(ordinal).map_err(|_| {
            BusinessError::invalid(
                "TASK_APPROVAL_STEPS_INVALID",
                "Choose an ordered set of approvers.",
            )
        })?;
        let pool_json = approval_pool_json(step)?;
        persistence(
            sqlx::query(
                "INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,\
                 approver_pool_json,required_role,stage,route_snapshot_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(format!("{instance_id}-{ordinal}"))
            .bind(&instance_id)
            .bind(ordinal)
            .bind(&step.user_id)
            .bind(&step.authority)
            .bind(pool_json)
            .bind(&step.required_role)
            .bind(&step.stage)
            .bind(&step.snapshot_json)
            .execute(&mut *connection)
            .await,
        )?;
    }

    Ok(instance_id)
}

struct InstanceIdentity {
    company_id: String,
    record_type: String,
    record_id: String,
    phase: String,
    id: String,
}

impl InstanceIdentity {
    fn matches(
        &self,
        company_id: &str,
        record_id: &str,
        phase: &str,
        id: &str,
        kind: &str,
    ) -> bool {
        self.company_id == company_id
            && self.record_type == kind
            && self.record_id == record_id
            && self.phase == phase
            && self.id == id
    }
}

async fn read_instance_identity(
    connection: &mut PgConnection,
    instance_id: &str,
) -> Result<Option<InstanceIdentity>, BusinessError> {
    let row = persistence(
        sqlx::query(
            "SELECT id,company_id,record_type,record_id,phase FROM approval_instances \
             WHERE id=$1",
        )
        .bind(instance_id)
        .fetch_optional(&mut *connection)
        .await,
    )?;
    row.map(|row| {
        Ok(InstanceIdentity {
            id: persistence(row.try_get("id"))?,
            company_id: persistence(row.try_get("company_id"))?,
            record_type: persistence(row.try_get("record_type"))?,
            record_id: persistence(row.try_get("record_id"))?,
            phase: persistence(row.try_get("phase"))?,
        })
    })
    .transpose()
}

/// Read the current task approval for Staff Work. Missing approval is
/// `not_required`, matching the retained viewer used by `isOrdinaryTask`.
#[derive(Clone, Debug)]
pub struct ViewStaffApproval<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub task_id: &'a str,
}

pub async fn staff_approval_view(
    connection: &mut PgConnection,
    request: ViewStaffApproval<'_>,
) -> Result<StaffApprovalView, BusinessError> {
    approval_view_inner(
        connection,
        ViewParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            record_id: request.task_id,
            kind: "task",
        },
    )
    .await
}

/// Read the current owner approval. Missing approval is `not_required`, matching
/// the retained viewer. Live department/HR authority and expense pool
/// eligibility stay with the owning crate/composition.
#[derive(Clone, Debug)]
pub struct ViewOwnerApproval<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub record_id: &'a str,
    pub kind: &'a str,
}

pub async fn owner_approval_view(
    connection: &mut PgConnection,
    request: ViewOwnerApproval<'_>,
) -> Result<StaffApprovalView, BusinessError> {
    validate_owner_kind(request.kind)?;
    approval_view_inner(
        connection,
        ViewParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            record_id: request.record_id,
            kind: request.kind,
        },
    )
    .await
}

/// Retained `expenseApprovalReadBatch`: views for up to 250
/// distinct expense records. Ids are deduped in first-seen order
/// (the TS `Set` shape) and returned as `(record_id, view)` pairs
/// in that order; a missing approval reads `not_required` exactly
/// like [`owner_approval_view`]. The TS port batch-reads rows and
/// re-runs the legacy-init view for `blocked` instances; legacy
/// initialization stays with [`crate::adapters::legacy_approval_init`]
/// and composition, so a blocked instance here reads as its stored
/// blocked view without initialization.
#[derive(Clone, Debug)]
pub struct ExpenseApprovalBatchViews<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub record_ids: &'a [String],
}

pub async fn expense_approval_batch_views(
    connection: &mut PgConnection,
    request: ExpenseApprovalBatchViews<'_>,
) -> Result<Vec<(String, StaffApprovalView)>, BusinessError> {
    let mut ids: Vec<String> = Vec::new();
    for id in request.record_ids {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    if ids.len() > 250 {
        return Err(BusinessError::invalid(
            "EXPENSE_BATCH_TOO_LARGE",
            "Read at most 250 expense approvals at once.",
        ));
    }
    let mut views = Vec::with_capacity(ids.len());
    for id in ids {
        let view = owner_approval_view(
            connection,
            ViewOwnerApproval {
                company_id: request.company_id,
                user_id: request.user_id,
                role: request.role,
                record_id: &id,
                kind: "expense",
            },
        )
        .await?;
        views.push((id, view));
    }
    Ok(views)
}

struct ViewParams<'a> {
    company_id: &'a str,
    user_id: &'a str,
    role: &'a str,
    record_id: &'a str,
    kind: &'a str,
}

async fn approval_view_inner(
    connection: &mut PgConnection,
    params: ViewParams<'_>,
) -> Result<StaffApprovalView, BusinessError> {
    let ViewParams {
        company_id,
        user_id,
        role,
        record_id,
        kind,
    } = params;
    let company = CompanyId::new(company_id)?;
    let Some(instance) =
        read_latest_instance(connection, company.as_str(), record_id, kind, false).await?
    else {
        return Ok(StaffApprovalView {
            state: "not_required".into(),
            phase: None,
            can_decide: false,
            blocked_reason: None,
            steps: json!([]),
        });
    };
    let steps = read_steps(connection, &instance.id, company.as_str()).await?;
    let current = current_step(&instance, &steps);
    let (allowed, reason) = can_decide(&instance, current, user_id, role);
    Ok(StaffApprovalView {
        state: instance.state.clone(),
        phase: Some(instance.phase.clone()),
        can_decide: allowed,
        blocked_reason: reason.or(instance.blocked_reason),
        steps: Value::Array(steps.iter().map(StepRow::to_json).collect()),
    })
}

async fn read_decision_by_command(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
    key: &str,
    kind: &str,
) -> Result<Option<(String, String, String)>, BusinessError> {
    let row = persistence(
        sqlx::query(
            "SELECT d.action,i.phase,i.state FROM approval_decisions d \
             JOIN approval_instances i ON i.id=d.instance_id \
             WHERE d.command_id=$1 AND i.company_id=$2 AND i.record_type=$4 \
             AND i.record_id=$3 ORDER BY d.insertion_order DESC LIMIT 1",
        )
        .bind(key)
        .bind(company_id)
        .bind(record_id)
        .bind(kind)
        .fetch_optional(&mut *connection)
        .await,
    )?;
    row.map(|row| {
        Ok((
            persistence(row.try_get("action"))?,
            persistence(row.try_get("phase"))?,
            persistence(row.try_get("state"))?,
        ))
    })
    .transpose()
}

fn replay_decision(
    action: &str,
    phase: String,
    instance_state: &str,
    approve: bool,
    is_override: bool,
) -> Result<StaffDecision, BusinessError> {
    let expected_action = if is_override {
        "override"
    } else if approve {
        "approve"
    } else {
        "reject"
    };
    if action != expected_action {
        return Err(idempotency_conflict());
    }
    Ok(StaffDecision {
        phase,
        final_decision: !approve || instance_state == "approved",
    })
}

/// The retained `prepareDecision` receives the record's expected version. Staff
/// Work composition forwards task rows here, so the task branch compares the
/// staff_tasks version when the row exists and falls back to the instance
/// version only when the caller exercises the port without a task record. Owner
/// kinds (expense/leave/leave_cancellation/overtime) stay on the Workflow-owned
/// instance version; their record version is guarded by the owning crate.
async fn expected_version_is_current(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
    kind: &str,
    instance_version: i64,
    expected_version: i64,
) -> Result<bool, BusinessError> {
    if kind != "task" {
        return Ok(instance_version == expected_version);
    }
    let task_version: Option<i64> = persistence(
        sqlx::query_scalar("SELECT version FROM staff_tasks WHERE id=$1 AND company_id=$2")
            .bind(record_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await,
    )?;
    Ok(task_version.unwrap_or(instance_version) == expected_version)
}

/// Override execution facts supplied by the caller (composition):
/// `can_override` is the view-layer eligibility (`view.canOverride`
/// in retained TS — reporting-chain/level/independence computation
/// stays composition-side), and `evidence_json` is the retained
/// decision-evidence payload (`authority_json` column), built by
/// the caller in the TS override shape
/// (`{override:true,outcome,originalApproverUserId,
/// actualApproverUserId,activeAuthority}`).
#[derive(Clone, Copy, Debug)]
pub struct DecisionOverride<'a> {
    pub can_override: bool,
    pub evidence_json: &'a str,
}

/// How the inner decide path records decision evidence: plain
/// decisions embed caller-built `authority_json` exactly like TS
/// (expense-pool evidence or the plain activeAuthority shape);
/// the legacy entry points pass `None` and keep NULL.
#[derive(Clone, Copy, Debug)]
pub enum DecisionMode<'a> {
    Plain,
    PlainWithEvidence(&'a str),
    Override(&'a DecisionOverride<'a>),
}

impl<'a> DecisionMode<'a> {
    fn is_override(self) -> bool {
        matches!(self, DecisionMode::Override(_))
    }
}

/// Prepare a task approve/reject decision, recording the decision and advancing
/// the instance on the caller's transaction.
#[derive(Clone, Debug)]
pub struct PrepareStaffDecision<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub key: &'a str,
    pub task_id: &'a str,
    pub approve: bool,
    pub note: &'a str,
    pub expected_version: i64,
    pub now: i64,
}

pub async fn prepare_staff_decision(
    connection: &mut PgConnection,
    request: PrepareStaffDecision<'_>,
) -> Result<StaffDecision, BusinessError> {
    prepare_decision_inner(
        connection,
        DecisionParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            key: request.key,
            record_id: request.task_id,
            approve: request.approve,
            note: request.note,
            expected_version: request.expected_version,
            now: request.now,
            kind: "task",
            mode: DecisionMode::Plain,
        },
    )
    .await
}

/// Override variant of [`prepare_staff_decision`]: the actor
/// stands in for the current approver (previous approver recorded,
/// evidence persisted verbatim). Eligibility is caller-supplied
/// (`can_override`, the retained view computation); the staged
/// override guards remain composition's execution-half.
pub async fn prepare_staff_decision_override(
    connection: &mut PgConnection,
    request: PrepareStaffDecision<'_>,
    decision_override: DecisionOverride<'_>,
) -> Result<StaffDecision, BusinessError> {
    prepare_decision_inner(
        connection,
        DecisionParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            key: request.key,
            record_id: request.task_id,
            approve: request.approve,
            note: request.note,
            expected_version: request.expected_version,
            now: request.now,
            kind: "task",
            mode: DecisionMode::Override(&decision_override),
        },
    )
    .await
}

/// Plain variant recording caller-built `authority_json` evidence
/// verbatim (TS embeds evidence on every plain decision:
/// expense-pool rich evidence or the plain activeAuthority shape,
/// both composition-built — see `DecisionMode`).
pub async fn prepare_staff_decision_with_evidence(
    connection: &mut PgConnection,
    request: PrepareStaffDecision<'_>,
    evidence_json: &str,
) -> Result<StaffDecision, BusinessError> {
    prepare_decision_inner(
        connection,
        DecisionParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            key: request.key,
            record_id: request.task_id,
            approve: request.approve,
            note: request.note,
            expected_version: request.expected_version,
            now: request.now,
            kind: "task",
            mode: DecisionMode::PlainWithEvidence(evidence_json),
        },
    )
    .await
}

/// Prepare an owner approve/reject decision for expense, leave,
/// leave_cancellation or overtime. Decision authority and notification rows are
/// checked/written by the owning crate/composition; this port owns the
/// Workflow-owned instance/step/decision transition on the caller's transaction.
#[derive(Clone, Debug)]
pub struct PrepareOwnerDecision<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub key: &'a str,
    pub record_id: &'a str,
    pub approve: bool,
    pub note: &'a str,
    pub expected_version: i64,
    pub now: i64,
    pub kind: &'a str,
}

pub async fn prepare_owner_decision(
    connection: &mut PgConnection,
    request: PrepareOwnerDecision<'_>,
) -> Result<StaffDecision, BusinessError> {
    validate_owner_kind(request.kind)?;
    prepare_decision_inner(
        connection,
        DecisionParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            key: request.key,
            record_id: request.record_id,
            approve: request.approve,
            note: request.note,
            expected_version: request.expected_version,
            now: request.now,
            kind: request.kind,
            mode: DecisionMode::Plain,
        },
    )
    .await
}

/// Override variant of [`prepare_owner_decision`] (see
/// [`prepare_staff_decision_override`] for the contract).
pub async fn prepare_owner_decision_override(
    connection: &mut PgConnection,
    request: PrepareOwnerDecision<'_>,
    decision_override: DecisionOverride<'_>,
) -> Result<StaffDecision, BusinessError> {
    validate_owner_kind(request.kind)?;
    prepare_decision_inner(
        connection,
        DecisionParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            key: request.key,
            record_id: request.record_id,
            approve: request.approve,
            note: request.note,
            expected_version: request.expected_version,
            now: request.now,
            kind: request.kind,
            mode: DecisionMode::Override(&decision_override),
        },
    )
    .await
}

/// Plain variant recording caller-built `authority_json` evidence
/// verbatim (see [`prepare_staff_decision_with_evidence`]).
pub async fn prepare_owner_decision_with_evidence(
    connection: &mut PgConnection,
    request: PrepareOwnerDecision<'_>,
    evidence_json: &str,
) -> Result<StaffDecision, BusinessError> {
    validate_owner_kind(request.kind)?;
    prepare_decision_inner(
        connection,
        DecisionParams {
            company_id: request.company_id,
            user_id: request.user_id,
            role: request.role,
            key: request.key,
            record_id: request.record_id,
            approve: request.approve,
            note: request.note,
            expected_version: request.expected_version,
            now: request.now,
            kind: request.kind,
            mode: DecisionMode::PlainWithEvidence(evidence_json),
        },
    )
    .await
}

struct DecisionParams<'a> {
    company_id: &'a str,
    user_id: &'a str,
    role: &'a str,
    key: &'a str,
    record_id: &'a str,
    approve: bool,
    note: &'a str,
    expected_version: i64,
    now: i64,
    kind: &'a str,
    mode: DecisionMode<'a>,
}

async fn prepare_decision_inner(
    connection: &mut PgConnection,
    params: DecisionParams<'_>,
) -> Result<StaffDecision, BusinessError> {
    let DecisionParams {
        company_id,
        user_id,
        role,
        key,
        record_id,
        approve,
        note,
        expected_version,
        now,
        kind,
        mode,
    } = params;
    validate_key(key)?;
    let company = CompanyId::new(company_id)?;
    if !approve && note.trim().is_empty() {
        return Err(reason_required());
    }
    // Retained override reason gate (trimmed length ≥ 3), checked
    // before replay reads exactly like TS line 444.
    if mode.is_override() && note.trim().chars().count() < 3 {
        return Err(reason_required());
    }

    if let Some((action, phase, state)) =
        read_decision_by_command(connection, company.as_str(), record_id, key, kind).await?
    {
        return replay_decision(&action, phase, &state, approve, mode.is_override());
    }

    let instance = read_latest_instance(connection, company.as_str(), record_id, kind, true)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "APPROVAL_INSTANCE_NOT_FOUND",
                "The approval is not available.",
            )
        })?;
    if instance.state != "pending" {
        return Err(not_pending());
    }
    if !expected_version_is_current(
        connection,
        company.as_str(),
        record_id,
        kind,
        instance.version,
        expected_version,
    )
    .await?
    {
        return Err(changed());
    }
    let steps = read_steps(connection, &instance.id, company.as_str()).await?;
    let step = current_step(&instance, &steps).ok_or_else(step_missing)?;
    if step.state != "pending" {
        return Err(step_missing());
    }
    // Retained eligibility split: override decides on the
    // view-computed `canOverride` (caller-supplied) and skips the
    // pool/self/required-role checks the staged override guards
    // own; the plain path keeps the landed checks byte-identical.
    if let DecisionMode::Override(decision_override) = mode {
        if !decision_override.can_override {
            return Err(current_approver_required());
        }
    } else {
        if !in_pool(step, user_id) {
            return Err(current_approver_required());
        }
        if instance.assignee_user_id.as_deref() == Some(user_id) {
            return Err(self_approval());
        }
        if instance.phase != "completion" && instance.requester_user_id == user_id {
            return Err(self_approval());
        }
        if let Some(required_role) = &step.required_role
            && role != required_role
        {
            return Err(current_approver_required());
        }
    }
    let required_role = if mode.is_override() {
        None
    } else {
        step.required_role.as_deref()
    };
    check_current_assignment(connection, company.as_str(), user_id, now, required_role).await?;

    let action = if mode.is_override() {
        "override"
    } else if approve {
        "approve"
    } else {
        "reject"
    };
    let step_state = if approve { "approved" } else { "rejected" };
    let decision_id = format!("decision-{key}");
    // Override records the original approver + evidence verbatim
    // (retained stage3 shape); plain-with-evidence records only the
    // caller-built authority_json (previous stays NULL); the legacy
    // plain path keeps the landed insert byte-identical.
    let inserted = if let DecisionMode::Override(decision_override) = mode {
        sqlx::query(
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,\
             previous_approver_user_id,approver_user_id,reason,reviewed_version,command_id,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$5,$7,$8,$9,$10,$11) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&decision_id)
        .bind(&instance.id)
        .bind(&step.id)
        .bind(action)
        .bind(user_id)
        .bind(&step.approver_user_id)
        .bind(note)
        .bind(expected_version)
        .bind(key)
        .bind(now)
        .bind(decision_override.evidence_json)
        .execute(&mut *connection)
        .await
    } else if let DecisionMode::PlainWithEvidence(evidence_json) = mode {
        sqlx::query(
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,\
             approver_user_id,reason,reviewed_version,command_id,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$5,$6,$7,$8,$9,$10) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&decision_id)
        .bind(&instance.id)
        .bind(&step.id)
        .bind(action)
        .bind(user_id)
        .bind(note)
        .bind(expected_version)
        .bind(key)
        .bind(now)
        .bind(evidence_json)
        .execute(&mut *connection)
        .await
    } else {
        sqlx::query(
            "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,\
             approver_user_id,reason,reviewed_version,command_id,created_at) \
             VALUES($1,$2,$3,$4,$5,$5,$6,$7,$8,$9) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&decision_id)
        .bind(&instance.id)
        .bind(&step.id)
        .bind(action)
        .bind(user_id)
        .bind(note)
        .bind(expected_version)
        .bind(key)
        .bind(now)
        .execute(&mut *connection)
        .await
    };
    match inserted {
        Ok(result) if result.rows_affected() == 0 => {
            let existing: (String, String, String) = persistence(
                sqlx::query_as(
                    "SELECT d.action,d.instance_id,i.state FROM approval_decisions d \
                     JOIN approval_instances i ON i.id=d.instance_id WHERE d.id=$1",
                )
                .bind(&decision_id)
                .fetch_one(&mut *connection)
                .await,
            )?;
            if existing.0 != action || existing.1 != instance.id {
                return Err(idempotency_conflict());
            }
            return replay_decision(
                &existing.0,
                instance.phase.clone(),
                &existing.2,
                approve,
                mode.is_override(),
            );
        }
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(idempotency_conflict()),
        Err(_) => return Err(unavailable()),
    }

    let updated_step = persistence(
        sqlx::query(
            "UPDATE approval_steps SET state=$1,approver_user_id=$2 \
             WHERE id=$3 AND state='pending'",
        )
        .bind(step_state)
        .bind(user_id)
        .bind(&step.id)
        .execute(&mut *connection)
        .await,
    )?;
    if updated_step.rows_affected() != 1 {
        return Err(changed());
    }

    let next = if approve {
        steps
            .iter()
            .filter(|candidate| candidate.ordinal > step.ordinal && candidate.state == "pending")
            .min_by_key(|candidate| candidate.ordinal)
    } else {
        None
    };
    let (instance_state, current_step) = if !approve {
        ("rejected", step.ordinal)
    } else if let Some(next) = next {
        ("pending", next.ordinal)
    } else {
        ("approved", step.ordinal)
    };
    let updated_instance = persistence(
        sqlx::query(
            "UPDATE approval_instances SET state=$1,current_step=$2,version=version+1,\
             updated_at=$3 WHERE id=$4 AND version=$5 AND state='pending'",
        )
        .bind(instance_state)
        .bind(current_step)
        .bind(now)
        .bind(&instance.id)
        .bind(instance.version)
        .execute(&mut *connection)
        .await,
    )?;
    if updated_instance.rows_affected() != 1 {
        return Err(changed());
    }
    Ok(StaffDecision {
        phase: instance.phase,
        final_decision: !approve || next.is_none(),
    })
}

/// Close every open task approval for the record. The command key is
/// idempotent: a replayed close returns success without another supersede or
/// decision row.
#[derive(Clone, Debug)]
pub struct CloseStaffApprovals<'a> {
    pub company_id: &'a str,
    pub key: &'a str,
    pub task_id: &'a str,
    pub user_id: &'a str,
    pub reason: &'a str,
    pub expected_version: i64,
    pub now: i64,
}

pub async fn close_staff_approvals(
    connection: &mut PgConnection,
    request: CloseStaffApprovals<'_>,
) -> Result<(), BusinessError> {
    close_approvals_inner(
        connection,
        CloseParams {
            company_id: request.company_id,
            key: request.key,
            record_id: request.task_id,
            user_id: request.user_id,
            reason: request.reason,
            expected_version: request.expected_version,
            now: request.now,
            kind: "task",
        },
    )
    .await
}

/// Close every open owner approval for the record. The command key is
/// idempotent: a replayed close returns success without another supersede or
/// decision row.
#[derive(Clone, Debug)]
pub struct CloseOwnerApprovals<'a> {
    pub company_id: &'a str,
    pub key: &'a str,
    pub record_id: &'a str,
    pub user_id: &'a str,
    pub reason: &'a str,
    pub expected_version: i64,
    pub now: i64,
    pub kind: &'a str,
}

pub async fn close_owner_approvals(
    connection: &mut PgConnection,
    request: CloseOwnerApprovals<'_>,
) -> Result<(), BusinessError> {
    validate_owner_kind(request.kind)?;
    close_approvals_inner(
        connection,
        CloseParams {
            company_id: request.company_id,
            key: request.key,
            record_id: request.record_id,
            user_id: request.user_id,
            reason: request.reason,
            expected_version: request.expected_version,
            now: request.now,
            kind: request.kind,
        },
    )
    .await
}

struct CloseParams<'a> {
    company_id: &'a str,
    key: &'a str,
    record_id: &'a str,
    user_id: &'a str,
    reason: &'a str,
    expected_version: i64,
    now: i64,
    kind: &'a str,
}

async fn close_approvals_inner(
    connection: &mut PgConnection,
    params: CloseParams<'_>,
) -> Result<(), BusinessError> {
    let CloseParams {
        company_id,
        key,
        record_id,
        user_id,
        reason,
        expected_version,
        now,
        kind,
    } = params;
    validate_key(key)?;
    let company = CompanyId::new(company_id)?;
    let prior: Option<(String, String, String, String)> = persistence(
        sqlx::query_as(
            "SELECT d.action,i.company_id,i.record_type,i.record_id FROM approval_decisions d \
             JOIN approval_instances i ON i.id=d.instance_id \
             WHERE d.command_id=$1 ORDER BY d.insertion_order DESC LIMIT 1",
        )
        .bind(key)
        .fetch_optional(&mut *connection)
        .await,
    )?;
    if let Some((action, prior_company, prior_type, prior_record)) = prior {
        if action == "cancel"
            && prior_company == company.as_str()
            && prior_type == kind
            && prior_record == record_id
        {
            return Ok(());
        }
        return Err(idempotency_conflict());
    }
    // The retained owner `closeApprovals` closes pending, blocked and approved
    // instances; Staff Work's task close keeps its narrower open-only set.
    let states = if kind == "task" {
        "'pending','blocked'"
    } else {
        "'pending','blocked','approved'"
    };
    let statement = format!(
        "WITH closed AS ( \
         UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$4 \
         WHERE record_type=$8 AND record_id=$1 AND company_id=$2 \
         AND state IN ({states}) RETURNING id \
         ) \
         INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,\
         reviewed_version,command_id,created_at) \
         SELECT $3||'-'||id,id,'cancel',$5,$6,$7,$3,$4 FROM closed \
         ON CONFLICT (id) DO NOTHING"
    );
    // `states` is a literal chosen above, never caller input.
    persistence(
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(record_id)
            .bind(company.as_str())
            .bind(key)
            .bind(now)
            .bind(user_id)
            .bind(reason)
            .bind(expected_version)
            .bind(kind)
            .execute(&mut *connection)
            .await,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool_step(candidates: &[&str], snapshot_json: Option<&str>) -> StaffApprovalStep {
        StaffApprovalStep {
            user_id: "alice".into(),
            authority: "named".into(),
            candidate_user_ids: candidates.iter().map(|id| (*id).to_owned()).collect(),
            required_role: None,
            stage: None,
            snapshot_json: snapshot_json.map(str::to_owned),
        }
    }

    #[test]
    fn pool_encoding_encodes_single_and_multi_candidate_pools() {
        assert_eq!(
            approval_pool_json(&pool_step(&["alice"], None))
                .unwrap()
                .as_deref(),
            Some("[\"alice\"]")
        );
        assert_eq!(
            approval_pool_json(&pool_step(&["alice", "bob"], None))
                .unwrap()
                .as_deref(),
            Some("[\"alice\",\"bob\"]")
        );
        // Absent candidates read as the retained null arm.
        assert_eq!(approval_pool_json(&pool_step(&[], None)).unwrap(), None);
    }

    #[test]
    fn pool_encoding_skips_department_policy_snapshots() {
        // Key present with any value (even falsy) suppresses the pool.
        for snapshot in [
            "{\"departmentPolicyVersion\":1}",
            "{\"departmentPolicyVersion\":false}",
            "{\"departmentPolicyVersion\":null,\"spendingPolicy\":1}",
        ] {
            assert_eq!(
                approval_pool_json(&pool_step(&["alice", "bob"], Some(snapshot))).unwrap(),
                None,
                "{snapshot}"
            );
        }
        // Other snapshot keys (and non-object snapshots) keep the pool.
        assert_eq!(
            approval_pool_json(&pool_step(&["alice"], Some("{\"spendingPolicy\":1}")))
                .unwrap()
                .as_deref(),
            Some("[\"alice\"]")
        );
        assert_eq!(
            approval_pool_json(&pool_step(&["alice"], Some("not-json")))
                .unwrap()
                .as_deref(),
            Some("[\"alice\"]")
        );
    }

    fn step_info(
        ordinal: i64,
        approver: &str,
        authority: &str,
        stage: Option<&str>,
        snapshot: Option<&str>,
    ) -> ApprovalStepInfo {
        ApprovalStepInfo {
            ordinal,
            approver_user_id: approver.into(),
            authority: authority.into(),
            approver_pool_json: None,
            stage: stage.map(str::to_owned),
            route_snapshot_json: snapshot.map(str::to_owned),
        }
    }

    fn instance() -> ApprovalInstance {
        ApprovalInstance {
            id: "approval-1".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            record_type: "leave".into(),
            record_id: "leave-1".into(),
            phase: "request".into(),
            cycle: 1,
            requester_user_id: "requester".into(),
            assignee_user_id: Some("assignee".into()),
            state: "pending".into(),
            current_step: 0,
            blocked_reason: None,
            version: 1,
            created_at: 1,
        }
    }

    fn clear_facts() -> StepBlockFacts {
        StepBlockFacts {
            department_step_eligible: true,
            appointed_hr_eligible: true,
            expense_pool_has_eligible: true,
            approver_active: true,
            assignee_active: true,
            eligible_role_user: true,
            principal_ids: Vec::new(),
        }
    }

    #[test]
    fn step_block_department_and_appointed_hr_branches_precede_active_checks() {
        let step = step_info(
            0,
            "alice",
            "department",
            Some("department_approval"),
            Some("{\"departmentPolicyVersion\":2}"),
        );
        let facts = StepBlockFacts {
            department_step_eligible: false,
            approver_active: false,
            ..clear_facts()
        };
        assert_eq!(
            approval_step_block(&instance(), &step, &[step.clone()], &facts).as_deref(),
            Some(
                "The selected department approver no longer occupies the saved position. \
                 Reroute with a reason."
            )
        );
        let hr_step = step_info(
            0,
            "bob",
            "hr_admin",
            Some("hr_approval"),
            Some("{\"appointedPersonId\":\"person-bob\"}"),
        );
        let facts = StepBlockFacts {
            appointed_hr_eligible: false,
            ..clear_facts()
        };
        assert_eq!(
            approval_step_block(&instance(), &hr_step, &[hr_step.clone()], &facts).as_deref(),
            Some("The appointed HR reviewer is unavailable. Reroute with a reason.")
        );
    }

    #[test]
    fn step_block_expense_pool_self_and_availability_branches() {
        let mut expense = instance();
        expense.record_type = "expense".into();
        let mut pooled = step_info(0, "alice", "named", None, None);
        pooled.approver_pool_json = Some("[\"alice\"]".into());
        let facts = StepBlockFacts {
            expense_pool_has_eligible: false,
            ..clear_facts()
        };
        assert_eq!(
            approval_step_block(&expense, &pooled, &[pooled.clone()], &facts).as_deref(),
            Some(
                "No eligible independent reviewer remains. \
                 Resolve this approval in Administration."
            )
        );
        // Inactive assignee surfaces the retained unavailable message.
        let clean = step_info(0, "alice", "named", None, None);
        let facts = StepBlockFacts {
            assignee_active: false,
            ..clear_facts()
        };
        assert!(
            approval_step_block(&instance(), &clean, &[clean.clone()], &facts)
                .unwrap()
                .starts_with("The assigned approver is unavailable.")
        );
        // Requester as approver (same principal under another user
        // id) is a self-approval outside the completion phase.
        let facts = StepBlockFacts {
            principal_ids: vec![
                ("alice".into(), "person-requester".into()),
                ("requester".into(), "person-requester".into()),
            ],
            ..clear_facts()
        };
        assert_eq!(
            approval_step_block(&instance(), &clean, &[clean.clone()], &facts).as_deref(),
            Some("This approval would be a self-approval.")
        );
    }

    #[test]
    fn step_block_hr_role_and_independence_and_clear_path() {
        let department = step_info(0, "alice", "department", None, None);
        let hr = step_info(1, "bob", "hr_admin", None, None);
        let steps = vec![department, hr.clone()];
        let facts = StepBlockFacts {
            eligible_role_user: false,
            ..clear_facts()
        };
        assert_eq!(
            approval_step_block(&instance(), &hr, &steps, &facts).as_deref(),
            Some("The assigned approver no longer has the required company or HR authority.")
        );
        // Same principal as an earlier step breaks HR independence.
        let facts = StepBlockFacts {
            principal_ids: vec![
                ("alice".into(), "person-same".into()),
                ("bob".into(), "person-same".into()),
            ],
            ..clear_facts()
        };
        assert_eq!(
            approval_step_block(&instance(), &hr, &steps, &facts).as_deref(),
            Some("The HR decision must be independent of the department decision.")
        );
        let named = step_info(0, "carol", "named", None, None);
        assert_eq!(
            approval_step_block(&instance(), &named, &[named.clone()], &clear_facts()),
            None
        );
    }

    #[test]
    fn current_assignment_guard_denies_revoked_assignee() {
        assert!(require_current_assignment(true).is_ok());
        let error = require_current_assignment(false).unwrap_err();
        assert_eq!(error.code, "CURRENT_APPROVER_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn current_assignment_sql_requires_unrevoked_active_assignment() {
        for needle in [
            "revoked_at IS NULL",
            "iam_assignment_active",
            "iam_principal_active",
            "valid_from<=$3",
            "valid_until>$4",
            "iam_role_allows",
        ] {
            assert!(CURRENT_ASSIGNMENT_SQL.contains(needle), "{needle}");
        }
    }
}
