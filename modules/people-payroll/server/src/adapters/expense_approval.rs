//! Full-parity owner-local [`ExpenseApprovalPort`] for expense work
//! rows: retained Workflow `approvalView('expense', id, actor)`
//! semantics, the Organization department-route blocked reason, and
//! the v2 requirements read with attachment-feature selection.
//!
//! Provenance of the owner-local reads (this crate deliberately has
//! no workflow/identity-access/organization dependency; small fixed
//! predicates are executed verbatim with their registered-plan
//! provenance, the `expense_ports` precedent):
//!
//! * current instance + steps: Workflow `staff_approval` reads
//!   (`read_latest_instance` CURRENT form, `read_steps`), extended
//!   with the `branch_id`/`department_id`/`route_snapshot_json`
//!   columns the retained `ApprovalInstance`/`ApprovalStep` carry;
//! * active scope: Identity Access lane-12
//!   `APPROVAL_ACTIVE_SCOPE_SQL_TS` (`approvalViewActiveScope`),
//!   binds `[assignment, user, company, role, now, now, policyStep,
//!   branch, department]`;
//! * eligible role users: Identity Access
//!   `pc_eligible_role_users` (`SQL_ELIGIBLE_ROLE_USERS` in the
//!   workflow flow-resolution SQL), binds `[company, role, now,
//!   now, role, branch, department]`;
//! * HR seat: Organization registry plan `dept_auth_read_seat`
//!   (same predicate the landed department port executes);
//! * person principals: `iam_members.principal_id` (lane-11
//!   `currentPersonPrincipals` mapping), falling back to the user
//!   id itself exactly as retained (`map.get(id) ?? id`);
//! * pool candidates, department route + step eligibility, person
//!   identity expansion: the landed owner ports
//!   ([`expense_pool_candidates`], [`PgExpenseDepartmentPort`],
//!   [`PgExpenseIdentityPort`]).
//!
//! Documented non-parity (precise):
//!
//! * `initializeLegacyApproval` is a write-side lazy initialization
//!   (route + notifications + guards) the retained view performs
//!   for blocked, step-less legacy instances. This read port never
//!   writes: such instances surface with their stored
//!   `blocked_reason`. The trigger predicate, detection reads and
//!   init-request builder are landed owner-side in
//!   `legacy_approval_init` behind its composition-bound port; the
//!   workflow command path retains the actual initialization write,
//!   and composition may sequence the prep inside its unit (see
//!   that module's wrapper contract).
//! * `canOverride` IS computed by the shared
//!   [`approval_view_for`] core (`canOverrideDepartment` over the
//!   landed staff/reporting reads); the expense decorate simply
//!   does not consume it, while the leave decorate does.
//! * `hasWorkflowPermission` evaluates `workflow.<role>` against
//!   the actor's projected effective permissions; the retained
//!   catalogue availability/scope checks are part of the binding's
//!   permission projection, as with every other owner port here.
//! * Flow facts (`canAct`/primary/blocker) are delegated to the
//!   injected [`ExpenseFlowPort`]: the faithful implementation is
//!   the workflow crate's `PgExpenseFlowResolver`, parameterized by
//!   an `ExpenseFlowFactsPort` (expense route + pool candidates —
//!   both landed owner-side in `expense_route`). Composition binds
//!   that resolver through a thin [`ExpenseFlowPort`] adapter;
//!   [`NarrowExpenseFlow`] keeps the previous narrow step read for
//!   fallback/tests. Until composition binds the workflow flow
//!   resolver, `can_post`/`can_pay`/`can_decide` keep the narrow
//!   flow caveat and nothing else changes.
use crate::adapters::expense_ports::{PgExpenseDepartmentPort, PgExpenseIdentityPort};
use crate::adapters::expense_route::{
    ExpenseDepartmentPort, ExpenseIdentityPort, PoolInstanceFact, PoolStepFact,
    expense_pool_candidates,
};
use crate::adapters::expense_work::{
    ExpenseApprovalFacts, ExpenseApprovalFuture, ExpenseApprovalPort, ExpenseFlowFact,
    ExpenseWorkActor, ExpenseWorkSourceRow, PgExpenseApproval, pg_expense_requirements_v2,
};
use crate::adapters::staff_facts::{StaffPersonFact, staff_people};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this approval port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-approval.v1";

const MSG_NO_REVIEWER: &str =
    "No eligible independent reviewer remains. Resolve this approval in Administration.";
const MSG_DEPT_STALE: &str = "The selected department approver no longer occupies the saved position. Reroute with a reason.";
const MSG_HR_STALE: &str = "The appointed HR reviewer is unavailable. Reroute with a reason.";
const MSG_SELF: &str = "This approval would be a self-approval.";
const MSG_AUTHORITY: &str =
    "The assigned approver no longer has the required company or HR authority.";
const MSG_HR_INDEPENDENT: &str = "The HR decision must be independent of the department decision.";
const MSG_UNAVAILABLE_STEP: &str =
    "The assigned approver is unavailable. An administrator must reroute with a reason.";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_APPROVAL_UNAVAILABLE",
        "The expense approval view is unavailable.",
    )
}

fn staff_link_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        "An active employee or contractor engagement and account are required in this company.",
    )
}

/// The injected flow-facts port (retained native flow reader).
/// Composition binds the workflow `PgExpenseFlowResolver` here via
/// its `ExpenseFlowFactsPort` surface.
pub trait ExpenseFlowPort: Send {
    fn flow<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact>;
}

/// Fallback flow port: the previous narrow named-step read,
/// retained for tests and unbound compositions.
pub struct NarrowExpenseFlow;

impl ExpenseFlowPort for NarrowExpenseFlow {
    fn flow<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact> {
        Box::pin(async move {
            let mut narrow = PgExpenseApproval;
            narrow.flow(unit, actor, row).await
        })
    }
}

/// Retained `policyStep` predicate: a department-policy step or an
/// appointed-HR step needs no workflow-permission check.
pub fn policy_step(stage: Option<&str>, snapshot: &Value) -> bool {
    match stage {
        Some("department_approval") => snapshot
            .as_object()
            .is_some_and(|object| object.contains_key("departmentPolicyVersion")),
        Some("hr_approval") => snapshot
            .get("appointedPersonId")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty()),
        _ => false,
    }
}

/// Retained `hasWorkflowPermission(actor, role)` over the actor's
/// projected effective permissions.
pub fn has_workflow_permission(actor: &ExpenseWorkActor, role: &str) -> bool {
    actor.has_permission(&format!("workflow.{role}"))
}

fn has_perm(permissions: &[String], role: &str) -> bool {
    permissions
        .iter()
        .any(|value| value == &format!("workflow.{role}"))
}

/// The workflow permission role for a step without `required_role`:
/// named/department authorities map to `people_manager`, every
/// other authority is its own role key.
pub fn workflow_role_for_step(authority: &str, required_role: Option<&str>) -> String {
    match required_role {
        Some(role) => role.to_owned(),
        None if matches!(authority, "named" | "department") => "people_manager".to_owned(),
        None => authority.to_owned(),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct InstanceRow {
    id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    record_type: String,
    record_id: String,
    phase: String,
    cycle: i64,
    requester_user_id: String,
    assignee_user_id: Option<String>,
    state: String,
    current_step: i64,
    blocked_reason: Option<String>,
    version: i64,
    created_at: i64,
}

#[derive(Clone, Debug)]
struct StepRow {
    id: String,
    instance_id: String,
    ordinal: i64,
    approver_user_id: String,
    authority: String,
    state: String,
    approver_pool_json: Option<String>,
    required_role: Option<String>,
    stage: Option<String>,
    route_snapshot_json: Option<String>,
    approver_name: Option<String>,
}

impl StepRow {
    fn snapshot(&self) -> Value {
        serde_json::from_str(self.route_snapshot_json.as_deref().unwrap_or("{}"))
            .unwrap_or(Value::Null)
    }

    fn has_pool(&self) -> bool {
        self.approver_pool_json
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }

    fn pool_fact(&self) -> PoolStepFact {
        PoolStepFact {
            ordinal: self.ordinal,
            approver_user_id: self.approver_user_id.clone(),
            state: self.state.clone(),
            stage: self.stage.clone(),
            required_role: self.required_role.clone(),
            candidate_user_ids: self
                .approver_pool_json
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
                .unwrap_or_default(),
            snapshot: Some(self.snapshot()),
        }
    }
}

/// Workflow `read_latest_instance` CURRENT form (provenance:
/// `modules/workflow/server/src/adapters/staff_approval.rs`),
/// extended with the instance branch/department columns the
/// retained instance carries for the active-scope binds. Binds:
/// record_id, company, record_type.
const SQL_CURRENT_INSTANCE: &str = "SELECT id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at FROM approval_instances WHERE record_type=$3 AND record_id=$1 AND company_id=$2 ORDER BY insertion_order DESC LIMIT 1";

/// Workflow `read_steps` columns (ibid.), extended with
/// `route_snapshot_json` the retained step carries and the
/// approver display name join. Binds: instance_id, company.
const SQL_STEPS: &str = "SELECT s.id,s.instance_id,s.ordinal,s.approver_user_id,s.authority,s.state,s.approver_pool_json,s.required_role,s.stage,s.route_snapshot_json,p.legal_name approver_name FROM approval_steps s LEFT JOIN hr_people p ON p.user_id=s.approver_user_id AND p.company_id=$2 AND p.merged_into_id IS NULL WHERE s.instance_id=$1 ORDER BY s.ordinal LIMIT 100";

/// Retained `approvalView` history read (`wf_native_approval_view_history`,
/// workflow `workflow_wave3` statement): every `approval_decisions`
/// column plus actor/previous-approver/approver display names, scoped
/// by kind, record and company. Binds: record_type, record_id, company.
const SQL_HISTORY: &str = "SELECT d.id,d.instance_id,d.step_id,d.action,d.actor_user_id,d.previous_approver_user_id,d.approver_user_id,d.reason,d.reviewed_version,d.command_id,d.created_at,d.authority_json,COALESCE(p.legal_name,d.actor_user_id) actor_name,(SELECT legal_name FROM hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.previous_approver_user_id,company_id) AND merged_into_id IS NULL LIMIT 1) previous_approver_name,(SELECT legal_name FROM hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.approver_user_id,company_id) AND merged_into_id IS NULL LIMIT 1) approver_name FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id LEFT JOIN hr_people p ON p.user_id=d.actor_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type=$1 AND i.record_id=$2 AND i.company_id=$3 ORDER BY d.created_at,d.insertion_order";

/// Identity Access lane-12 `APPROVAL_OVERRIDE_SQL`
/// (`readCanOverrideStaffStepRole`), renumbered. Binds:
/// assignment, company, user, branch, department.
const SQL_OVERRIDE_ROLE: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$4 OR scope_kind='department' AND scope_node_id=$5)";

/// Organization registry plan `org_read_appointed_authority`
/// (company, reviewer person, now): an effective CEO/HR seat row.
const SQL_APPOINTED_AUTHORITY: &str = "SELECT 1 FROM authority_seats WHERE company_id=$1 AND person_id=$2 AND kind IN ('ceo','hr') AND effective_at<=$3 LIMIT 1";

/// Identity Access lane-12 `APPROVAL_ACTIVE_SCOPE_SQL_TS`
/// (`approvalViewActiveScope`), renumbered.
pub(crate) const SQL_ACTIVE_SCOPE: &str = "SELECT 1 FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND role=$4 AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$5 AND valid_until>$6 AND ($7 OR scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$8 OR scope_kind='department' AND scope_node_id=$9)";

/// Identity Access `pc_eligible_role_users` predicate (workflow
/// `SQL_ELIGIBLE_ROLE_USERS`), binds `[company, role, now, now,
/// role, branch, department]`.
pub(crate) const SQL_ELIGIBLE_ROLE_USERS: &str = "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND iam_role_allows(role,company_id,'workflow.'||$2) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$3 AND valid_until>$4 AND (scope_kind='holding' OR ($5='hr_admin' AND ((scope_kind='branch' AND scope_node_id=$6) OR (scope_kind='department' AND scope_node_id=$7)))) ORDER BY user_id";

/// Organization registry plan `dept_auth_read_seat` (company, kind,
/// scope) — the HR seat projection of the retained
/// `appointedHrEligible` read.
pub(crate) const SQL_HR_SEAT: &str = "SELECT person_id,effective_at FROM authority_seats WHERE company_id=$1 AND kind=$2 AND scope_id=$3";

pub(crate) async fn clock_now(connection: &mut PgConnection) -> Result<i64, Error> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    )
    .fetch_one(&mut *connection)
    .await?)
}

pub(crate) async fn active_person(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<StaffPersonFact, Error> {
    let people = staff_people(connection, company_id).await?;
    let mut rows = people
        .into_iter()
        .filter(|person| person.user_id == user_id);
    match (rows.next(), rows.next()) {
        (Some(person), None) => Ok(person),
        _ => Err(staff_link_required().into()),
    }
}

pub(crate) async fn principals(
    connection: &mut PgConnection,
    company_id: &str,
    ids: &[String],
) -> Result<BTreeMap<String, String>, Error> {
    let mut map: BTreeMap<String, String> = ids.iter().map(|id| (id.clone(), id.clone())).collect();
    if ids.is_empty() {
        return Ok(map);
    }
    let placeholders = ids
        .iter()
        .enumerate()
        .map(|(index, _)| format!("${}", index + 2))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT user_id,principal_id FROM iam_members WHERE company_id=$1 AND user_id IN ({placeholders})"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(company_id);
    for id in ids {
        query = query.bind(id);
    }
    for row in query.fetch_all(&mut *connection).await? {
        let user: String = row.try_get("user_id")?;
        if let Ok(Some(principal)) = row.try_get::<Option<String>, _>("principal_id") {
            map.insert(user, principal);
        }
    }
    Ok(map)
}

async fn hr_still_eligible(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    appointed_person_id: &str,
    now: i64,
) -> Result<bool, Error> {
    let seat = sqlx::query(SQL_HR_SEAT)
        .bind(company_id)
        .bind("hr")
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(seat) = seat else {
        return Ok(false);
    };
    let seat_person: Option<String> = seat.try_get("person_id")?;
    let effective_at: Option<i64> = seat.try_get("effective_at")?;
    if seat_person.as_deref() != Some(appointed_person_id)
        || effective_at.is_none_or(|value| value > now)
    {
        return Ok(false);
    }
    match active_person(connection, company_id, user_id).await {
        Ok(person) => Ok(person.person_id == appointed_person_id),
        Err(Error::Business(error)) if error.code == "STAFF_LINK_REQUIRED" => Ok(false),
        Err(error) => Err(error),
    }
}

struct StepCtx<'a> {
    company_id: &'a str,
    record_type: &'static str,
    record_id: &'a str,
    instance: &'a InstanceRow,
    step: &'a StepRow,
    steps: &'a [StepRow],
    now: i64,
}

async fn step_block(
    connection: &mut PgConnection,
    ctx: StepCtx<'_>,
) -> Result<Option<String>, Error> {
    let StepCtx {
        company_id,
        record_type,
        record_id,
        instance,
        step,
        steps,
        now,
    } = ctx;
    let snapshot = step.snapshot();
    if step.stage.as_deref() == Some("department_approval")
        && snapshot
            .as_object()
            .is_some_and(|object| object.contains_key("departmentPolicyVersion"))
    {
        let mut department = PgExpenseDepartmentPort;
        let eligible = department
            .department_step_eligible(connection, company_id, &step.approver_user_id, &snapshot)
            .await?;
        if !eligible {
            return Ok(Some(MSG_DEPT_STALE.to_owned()));
        }
    }
    if step.stage.as_deref() == Some("hr_approval")
        && let Some(appointed) = snapshot.get("appointedPersonId").and_then(Value::as_str)
        && (appointed.is_empty()
            || !hr_still_eligible(
                connection,
                company_id,
                &step.approver_user_id,
                appointed,
                now,
            )
            .await?)
    {
        return Ok(Some(MSG_HR_STALE.to_owned()));
    }
    if record_type == "expense" && step.has_pool() {
        let candidates = pool_candidates(
            connection, company_id, record_id, instance, step, steps, now,
        )
        .await?;
        return Ok(if candidates.is_empty() {
            Some(MSG_NO_REVIEWER.to_owned())
        } else {
            None
        });
    }
    // Retained try-block: principal map, active-staff probes,
    // self-approval and authority rules. A staff-link refusal is
    // the retained BusinessRuleError catch; anything else
    // propagates.
    let mut principal_ids: Vec<String> = vec![step.approver_user_id.clone()];
    principal_ids.extend(steps.iter().map(|s| s.approver_user_id.clone()));
    principal_ids.push(instance.requester_user_id.clone());
    if let Some(assignee) = &instance.assignee_user_id {
        principal_ids.push(assignee.clone());
    }
    let map = principals(connection, company_id, &principal_ids).await?;
    let principal = |id: &str| map.get(id).cloned().unwrap_or_else(|| id.to_owned());
    if let Err(Error::Business(error)) =
        active_person(connection, company_id, &step.approver_user_id).await
    {
        if error.code == "STAFF_LINK_REQUIRED" {
            return Ok(Some(MSG_UNAVAILABLE_STEP.to_owned()));
        }
        return Err(Error::Business(error));
    }
    if let Some(assignee) = &instance.assignee_user_id
        && let Err(Error::Business(error)) =
            active_person(connection, company_id, assignee).await
    {
        if error.code == "STAFF_LINK_REQUIRED" {
            return Ok(Some(MSG_UNAVAILABLE_STEP.to_owned()));
        }
        return Err(Error::Business(error));
    }
    let approver_principal = principal(&step.approver_user_id);
    let self_approval = instance
        .assignee_user_id
        .as_deref()
        .is_some_and(|assignee| principal(assignee) == approver_principal)
        || (instance.phase != "completion"
            && principal(&instance.requester_user_id) == approver_principal);
    if self_approval {
        return Ok(Some(MSG_SELF.to_owned()));
    }
    let snapshot_appointed = snapshot.get("appointedPersonId").and_then(Value::as_str);
    if (step.authority == "hr_admin" && snapshot_appointed.is_none_or(str::is_empty))
        || step.authority == "holding_owner"
    {
        let eligible_now =
            eligible_role_users_at(connection, company_id, instance, &step.authority, now).await?;
        if !eligible_now.contains(&approver_principal) {
            return Ok(Some(MSG_AUTHORITY.to_owned()));
        }
        if step.authority == "hr_admin"
            && steps.iter().any(|s| {
                s.ordinal < step.ordinal && principal(&s.approver_user_id) == approver_principal
            })
        {
            return Ok(Some(MSG_HR_INDEPENDENT.to_owned()));
        }
    }
    Ok(None)
}

pub(crate) async fn eligible_role_users_at(
    connection: &mut PgConnection,
    company_id: &str,
    instance: &InstanceRow,
    role: &str,
    now: i64,
) -> Result<Vec<String>, Error> {
    let rows = sqlx::query(SQL_ELIGIBLE_ROLE_USERS)
        .bind(company_id)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(role)
        .bind(&instance.branch_id)
        .bind(&instance.department_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        ids.push(row.try_get::<String, _>("user_id")?);
    }
    Ok(ids)
}

async fn pool_candidates(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
    instance: &InstanceRow,
    step: &StepRow,
    steps: &[StepRow],
    now: i64,
) -> Result<Vec<String>, Error> {
    let instance_fact = PoolInstanceFact {
        record_id: record_id.to_owned(),
        company_id: company_id.to_owned(),
        branch_id: instance.branch_id.clone(),
        department_id: instance.department_id.clone(),
    };
    let step_fact = step.pool_fact();
    let facts: Vec<PoolStepFact> = steps.iter().map(StepRow::pool_fact).collect();
    let mut department = PgExpenseDepartmentPort;
    let mut identities = PgExpenseIdentityPort;
    expense_pool_candidates(
        connection,
        &mut department,
        &mut identities,
        &instance_fact,
        &step_fact,
        &facts,
        TimestampMillis::new(now),
    )
    .await
}

/// Full-parity PG approval port. See the module docs for
/// provenance and the precise remaining narrowing (flow facts).
pub struct PgExpenseApprovalFull<F> {
    flow: F,
    /// Attachment-feature selection for the v2 requirements read
    /// (retained `attachmentsV2Readable()`): composition binds the
    /// files feature verdict; `false` selects the v1 plan exactly
    /// as the narrow fallback did.
    pub attachments_v2_readable: bool,
}

impl<F> PgExpenseApprovalFull<F> {
    pub fn new(flow: F) -> Self {
        Self {
            flow,
            attachments_v2_readable: false,
        }
    }

    pub fn with_attachments_v2(flow: F, attachments_v2_readable: bool) -> Self {
        Self {
            flow,
            attachments_v2_readable,
        }
    }

    async fn approval_view(
        connection: &mut PgConnection,
        actor: &ExpenseWorkActor,
        row: &ExpenseWorkSourceRow,
    ) -> Result<ExpenseApprovalFacts, Error> {
        let view = approval_view_for(
            connection,
            &actor.user_id,
            &actor.assignment_id,
            &actor.role,
            &actor.company_id,
            &actor.permissions,
            "expense",
            &row.id,
        )
        .await?;
        Ok(ExpenseApprovalFacts {
            can_decide: view.can_decide,
            blocked_reason: view.blocked_reason,
            current_approver_id: view.current_approver_id,
        })
    }
}

/// The full retained `approvalView` result, kind-parameterized
/// (`expense`, `leave`, `leave_cancellation`). `can_override` and
/// the approver display name ride along for consumers that need
/// them (leave permitted actions); the expense decorate ignores
/// both.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct FullApprovalView {
    pub can_decide: bool,
    pub can_override: bool,
    pub blocked_reason: Option<String>,
    pub current_approver_id: Option<String>,
    pub current_approver_name: Option<String>,
}

impl FullApprovalView {
    pub const NONE: Self = Self {
        can_decide: false,
        can_override: false,
        blocked_reason: None,
        current_approver_id: None,
        current_approver_name: None,
    };
}

/// Shared `approvalView` core result: the narrow
/// [`FullApprovalView`] plus the instance/steps/current step and
/// the identity-expanded eligible ids the full retained
/// `ApprovalView` JSON carries. `eligible_ids` is empty when there
/// is no current step or a blocked reason stands (retained fold).
#[derive(Clone, Debug)]
struct ApprovalCore {
    view: FullApprovalView,
    instance: Option<InstanceRow>,
    steps: Vec<StepRow>,
    current: Option<StepRow>,
    eligible_ids: Vec<String>,
}

/// Retained `approvalView(kind, id, actor)` read semantics
/// (initialization writes excluded — see module docs), executed
/// owner-side over the registered/provenanced predicates.
#[allow(clippy::too_many_arguments)]
async fn approval_view_core(
    connection: &mut PgConnection,
    user_id: &str,
    assignment_id: &str,
    role: &str,
    company_id: &str,
    permissions: &[String],
    record_type: &'static str,
    record_id: &str,
) -> Result<ApprovalCore, Error> {
    let now = clock_now(connection).await?;
    let instance_row = sqlx::query(SQL_CURRENT_INSTANCE)
        .bind(record_id)
        .bind(company_id)
        .bind(record_type)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(instance_row) = instance_row else {
        return Ok(ApprovalCore {
            view: FullApprovalView::NONE,
            instance: None,
            steps: Vec::new(),
            current: None,
            eligible_ids: Vec::new(),
        });
    };
    let instance = InstanceRow {
        id: instance_row.try_get("id")?,
        company_id: instance_row.try_get("company_id")?,
        branch_id: instance_row.try_get("branch_id")?,
        department_id: instance_row.try_get("department_id")?,
        record_type: instance_row.try_get("record_type")?,
        record_id: instance_row.try_get("record_id")?,
        phase: instance_row.try_get("phase")?,
        cycle: instance_row.try_get("cycle")?,
        requester_user_id: instance_row.try_get("requester_user_id")?,
        assignee_user_id: instance_row.try_get("assignee_user_id")?,
        state: instance_row.try_get("state")?,
        current_step: instance_row.try_get("current_step")?,
        blocked_reason: instance_row.try_get("blocked_reason")?,
        version: instance_row.try_get("version")?,
        created_at: instance_row.try_get("created_at")?,
    };
    let step_rows = sqlx::query(SQL_STEPS)
        .bind(&instance.id)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut steps = Vec::with_capacity(step_rows.len());
    for found in step_rows {
        steps.push(StepRow {
            id: found.try_get("id")?,
            instance_id: found.try_get("instance_id")?,
            ordinal: found.try_get("ordinal")?,
            approver_user_id: found.try_get("approver_user_id")?,
            authority: found.try_get("authority")?,
            state: found.try_get("state")?,
            approver_pool_json: found.try_get("approver_pool_json")?,
            required_role: found.try_get("required_role")?,
            stage: found.try_get("stage")?,
            route_snapshot_json: found.try_get("route_snapshot_json")?,
            approver_name: found.try_get("approver_name")?,
        });
    }
    let current = if instance.state == "pending" {
        steps
            .iter()
            .find(|step| step.ordinal == instance.current_step)
    } else {
        None
    };
    let pool = match current {
        Some(step) if record_type == "expense" && step.has_pool() => Some(
            pool_candidates(
                connection, company_id, record_id, &instance, step, &steps, now,
            )
            .await?,
        ),
        _ => None,
    };
    let blocked_reason = match &instance.blocked_reason {
        Some(reason) => Some(reason.clone()),
        None => match current {
            Some(step) => match &pool {
                Some(candidates) => {
                    if candidates.is_empty() {
                        Some(MSG_NO_REVIEWER.to_owned())
                    } else {
                        None
                    }
                }
                None => {
                    step_block(
                        connection,
                        StepCtx {
                            company_id,
                            record_type,
                            record_id,
                            instance: &instance,
                            step,
                            steps: &steps,
                            now,
                        },
                    )
                    .await?
                }
            },
            None => None,
        },
    };
    let policy = current.is_some_and(|step| policy_step(step.stage.as_deref(), &step.snapshot()));
    let active_scope = sqlx::query_scalar::<_, Option<i32>>(SQL_ACTIVE_SCOPE)
        .bind(assignment_id)
        .bind(user_id)
        .bind(company_id)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(policy)
        .bind(&instance.branch_id)
        .bind(&instance.department_id)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    let seed_ids: Vec<String> = match current {
        Some(step) => match &pool {
            Some(candidates) => candidates.clone(),
            None => vec![step.approver_user_id.clone()],
        },
        None => Vec::new(),
    };
    let eligible_ids = if current.is_some() && blocked_reason.is_none() && !seed_ids.is_empty() {
        let mut identities = PgExpenseIdentityPort;
        identities
            .identity_ids(connection, company_id, &seed_ids)
            .await?
    } else {
        Vec::new()
    };
    let can_decide = match (current, &blocked_reason) {
        (Some(step), None) if active_scope => {
            let permitted = policy
                || has_perm(
                    permissions,
                    &workflow_role_for_step(&step.authority, step.required_role.as_deref()),
                );
            permitted && eligible_ids.iter().any(|id| *id == user_id)
        }
        _ => false,
    };
    let can_override = match current {
        Some(step) => {
            can_override_department(
                connection,
                company_id,
                user_id,
                assignment_id,
                &instance,
                step,
                now,
            )
            .await?
        }
        None => false,
    };
    let view = FullApprovalView {
        can_decide,
        can_override,
        blocked_reason,
        current_approver_id: current.map(|step| step.approver_user_id.clone()),
        current_approver_name: current.and_then(|step| step.approver_name.clone()),
    };
    Ok(ApprovalCore {
        view,
        instance: Some(instance),
        current: current.cloned(),
        steps,
        eligible_ids,
    })
}

/// Retained `approvalView` narrow projection over the shared
/// [`approval_view_core`] (existing consumers: expense work rows,
/// overtime, attachment authority).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn approval_view_for(
    connection: &mut PgConnection,
    user_id: &str,
    assignment_id: &str,
    role: &str,
    company_id: &str,
    permissions: &[String],
    record_type: &'static str,
    record_id: &str,
) -> Result<FullApprovalView, Error> {
    Ok(approval_view_core(
        connection,
        user_id,
        assignment_id,
        role,
        company_id,
        permissions,
        record_type,
        record_id,
    )
    .await?
    .view)
}

/// One `approval_decisions` history row (retained
/// `ApprovalDecision` columns plus the joined display names).
#[derive(Clone, Debug)]
struct DecisionRow {
    id: String,
    instance_id: String,
    step_id: Option<String>,
    action: String,
    actor_user_id: String,
    previous_approver_user_id: Option<String>,
    approver_user_id: Option<String>,
    reason: String,
    reviewed_version: i64,
    command_id: String,
    created_at: i64,
    authority_json: Option<String>,
    actor_name: Option<String>,
    previous_approver_name: Option<String>,
    approver_name: Option<String>,
}

impl DecisionRow {
    fn json(&self) -> Value {
        json!({
            "id": self.id,
            "instance_id": self.instance_id,
            "step_id": self.step_id,
            "action": self.action,
            "actor_user_id": self.actor_user_id,
            "previous_approver_user_id": self.previous_approver_user_id,
            "approver_user_id": self.approver_user_id,
            "reason": self.reason,
            "reviewed_version": self.reviewed_version,
            "command_id": self.command_id,
            "created_at": self.created_at,
            "authority_json": self.authority_json,
            "actor_name": self.actor_name,
            "previous_approver_name": self.previous_approver_name,
            "approver_name": self.approver_name,
        })
    }
}

async fn approval_history(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
) -> Result<Vec<DecisionRow>, Error> {
    let rows = sqlx::query(SQL_HISTORY)
        .bind("expense")
        .bind(record_id)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut history = Vec::with_capacity(rows.len());
    for found in rows {
        history.push(DecisionRow {
            id: found.try_get("id")?,
            instance_id: found.try_get("instance_id")?,
            step_id: found.try_get("step_id")?,
            action: found.try_get("action")?,
            actor_user_id: found.try_get("actor_user_id")?,
            previous_approver_user_id: found.try_get("previous_approver_user_id")?,
            approver_user_id: found.try_get("approver_user_id")?,
            reason: found.try_get("reason")?,
            reviewed_version: found.try_get("reviewed_version")?,
            command_id: found.try_get("command_id")?,
            created_at: found.try_get("created_at")?,
            authority_json: found.try_get("authority_json")?,
            actor_name: found.try_get("actor_name")?,
            previous_approver_name: found.try_get("previous_approver_name")?,
            approver_name: found.try_get("approver_name")?,
        });
    }
    Ok(history)
}

fn instance_json(instance: &InstanceRow) -> Value {
    json!({
        "id": instance.id,
        "company_id": instance.company_id,
        "branch_id": instance.branch_id,
        "department_id": instance.department_id,
        "record_type": instance.record_type,
        "record_id": instance.record_id,
        "phase": instance.phase,
        "cycle": instance.cycle,
        "requester_user_id": instance.requester_user_id,
        "assignee_user_id": instance.assignee_user_id,
        "state": instance.state,
        "current_step": instance.current_step,
        "blocked_reason": instance.blocked_reason,
        "version": instance.version,
        "created_at": instance.created_at,
    })
}

fn step_json(step: &StepRow) -> Value {
    json!({
        "id": step.id,
        "instance_id": step.instance_id,
        "ordinal": step.ordinal,
        "approver_user_id": step.approver_user_id,
        "authority": step.authority,
        "state": step.state,
        // Retained steps read coalesces the display name to the id.
        "approver_name": step
            .approver_name
            .clone()
            .unwrap_or_else(|| step.approver_user_id.clone()),
        "approver_pool_json": step.approver_pool_json,
        "required_role": step.required_role,
        "stage": step.stage,
        // Raw DB text by contract: consumers parse it themselves.
        "route_snapshot_json": step.route_snapshot_json,
    })
}

fn approval_view_json(core: &ApprovalCore, history: &[DecisionRow]) -> Value {
    json!({
        "instance": core.instance.as_ref().map(instance_json),
        "steps": core.steps.iter().map(step_json).collect::<Vec<_>>(),
        "history": history.iter().map(DecisionRow::json).collect::<Vec<_>>(),
        "currentApprover": core.current.as_ref().map(step_json),
        "blockedReason": core.view.blocked_reason,
        "eligibleApproverIds": core.eligible_ids,
        "canOverride": core.view.can_override,
        "canDecide": core.view.can_decide,
    })
}

/// Full retained `ApprovalView` JSON for one expense record over
/// the shared [`approval_view_core`]: the value the native receipt
/// `detail_bundle` embeds verbatim as `"approval"`. No instance
/// yields the retained empty view (`instance: null`, empty
/// steps/history, no decider). `steps[].route_snapshot_json` stays
/// the raw DB text. Legacy initialization writes stay excluded
/// (see module docs): blocked step-less instances surface their
/// stored `blocked_reason`.
#[allow(clippy::too_many_arguments)]
pub async fn approval_view_value(
    connection: &mut PgConnection,
    user_id: &str,
    assignment_id: &str,
    role: &str,
    company_id: &str,
    permissions: &[String],
    record_id: &str,
) -> Result<Value, Error> {
    let core = approval_view_core(
        connection,
        user_id,
        assignment_id,
        role,
        company_id,
        permissions,
        "expense",
        record_id,
    )
    .await?;
    let history = approval_history(connection, company_id, record_id).await?;
    Ok(approval_view_json(&core, &history))
}

async fn active_person_opt(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<Option<StaffPersonFact>, Error> {
    match active_person(connection, company_id, user_id).await {
        Ok(person) => Ok(Some(person)),
        Err(Error::Business(error)) if error.code == "STAFF_LINK_REQUIRED" => Ok(None),
        Err(error) => Err(error),
    }
}

/// Retained `canOverrideDepartment` + `canOverrideStaffStep`.
async fn can_override_department(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    assignment_id: &str,
    instance: &InstanceRow,
    step: &StepRow,
    now: i64,
) -> Result<bool, Error> {
    if instance.state != "pending"
        || !(step.stage.as_deref() == Some("department_approval") || step.authority == "department")
    {
        return Ok(false);
    }
    let people = staff_people(connection, company_id).await?;
    let Some(assigned) = active_person_opt(connection, company_id, &step.approver_user_id).await?
    else {
        return Ok(false);
    };
    let Some(reviewer) = active_person_opt(connection, company_id, user_id).await? else {
        return Ok(false);
    };
    let (Some(assigned_level), Some(reviewer_level)) =
        (assigned.level_number, reviewer.level_number)
    else {
        return Ok(false);
    };
    if reviewer_level >= assigned_level {
        return Ok(false);
    }
    let preparer = instance.assignee_user_id.as_deref();
    let tied = [Some(instance.requester_user_id.as_str()), preparer]
        .into_iter()
        .flatten()
        .any(|id| {
            people
                .iter()
                .any(|person| person.user_id == id && person.person_id == reviewer.person_id)
        });
    if tied {
        return Ok(false);
    }
    let chain = crate::adapters::expense_route::reporting_chain(&people, &assigned.person_id)
        .map_err(Error::from)?;
    if !chain
        .iter()
        .any(|person| person.person_id == reviewer.person_id)
    {
        return Ok(false);
    }
    let appointed = sqlx::query_scalar::<_, Option<i32>>(SQL_APPOINTED_AUTHORITY)
        .bind(company_id)
        .bind(&reviewer.person_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    if appointed {
        return Ok(true);
    }
    Ok(sqlx::query_scalar::<_, Option<i32>>(SQL_OVERRIDE_ROLE)
        .bind(assignment_id)
        .bind(company_id)
        .bind(user_id)
        .bind(&instance.branch_id)
        .bind(&instance.department_id)
        .fetch_optional(&mut *connection)
        .await?
        .is_some())
}

impl<F: ExpenseFlowPort> ExpenseApprovalPort for PgExpenseApprovalFull<F> {
    fn approval<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseApprovalFacts> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            Self::approval_view(connection, actor, row).await
        })
    }

    fn flow<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact> {
        self.flow.flow(unit, actor, row)
    }

    fn payers<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
        now: TimestampMillis,
    ) -> ExpenseApprovalFuture<'a, Vec<String>> {
        Box::pin(async move {
            let mut narrow = PgExpenseApproval;
            narrow.payers(unit, actor, row, now).await
        })
    }

    fn department_blocked<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Option<String>> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let user = row
                .claimant_user_id
                .as_deref()
                .unwrap_or(row.created_by.as_str());
            let excluded = vec![
                row.prepared_by
                    .as_deref()
                    .unwrap_or(row.created_by.as_str())
                    .to_owned(),
            ];
            let mut department = PgExpenseDepartmentPort;
            let route = department
                .department_route(connection, &actor.company_id, user, &excluded)
                .await?;
            Ok(route.blocked_reason)
        })
    }

    fn requirements<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Vec<String>> {
        let attachments_v2_readable = self.attachments_v2_readable;
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            pg_expense_requirements_v2(connection, row, attachments_v2_readable).await
        })
    }
}

/// Connection-based view arm for the native R3 expenses receipt
/// slice: composition (B4) opens its own unit, projects the sealed
/// actor context to [`ExpenseWorkActor`], and calls [`Self::view_on`]
/// on that connection. Delegates to [`approval_view_value`]; a
/// missing connection fails with `EXPENSE_APPROVAL_UNAVAILABLE`,
/// exactly as the sibling port above.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgExpenseApprovalView;

impl PgExpenseApprovalView {
    pub fn view_on<'a>(
        &'a self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        id: &'a str,
    ) -> ExpenseApprovalFuture<'a, Value> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            approval_view_value(
                connection,
                &actor.user_id,
                &actor.assignment_id,
                &actor.role,
                &actor.company_id,
                &actor.permissions,
                id,
            )
            .await
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(permissions: &[&str]) -> ExpenseWorkActor {
        ExpenseWorkActor {
            user_id: "approver".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-approver".into(),
            role: "work_role".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[test]
    fn policy_step_and_permission_mapping_match_retained_rules() {
        assert!(policy_step(
            Some("department_approval"),
            &json!({"departmentPolicyVersion": 2})
        ));
        assert!(!policy_step(Some("department_approval"), &json!({})));
        assert!(policy_step(
            Some("hr_approval"),
            &json!({"appointedPersonId": "person-hr"})
        ));
        assert!(!policy_step(
            Some("hr_approval"),
            &json!({"appointedPersonId": ""})
        ));
        assert!(!policy_step(
            Some("accounts_review"),
            &json!({"departmentPolicyVersion": 2})
        ));

        assert_eq!(workflow_role_for_step("named", None), "people_manager");
        assert_eq!(workflow_role_for_step("department", None), "people_manager");
        assert_eq!(workflow_role_for_step("hr_admin", None), "hr_admin");
        assert_eq!(
            workflow_role_for_step("named", Some("finance_approver")),
            "finance_approver"
        );

        let granted = actor(&["workflow.people_manager"]);
        assert!(has_workflow_permission(&granted, "people_manager"));
        assert!(!has_workflow_permission(&granted, "hr_admin"));
    }

    fn shape_instance(blocked_reason: Option<&str>) -> InstanceRow {
        InstanceRow {
            id: "inst-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            record_type: "expense".into(),
            record_id: "exp-1".into(),
            phase: "request".into(),
            cycle: 1,
            requester_user_id: "claimant".into(),
            assignee_user_id: Some("manager".into()),
            state: "pending".into(),
            current_step: 0,
            blocked_reason: blocked_reason.map(str::to_owned),
            version: 1,
            created_at: 1,
        }
    }

    fn shape_step() -> StepRow {
        StepRow {
            id: "step-1".into(),
            instance_id: "inst-1".into(),
            ordinal: 0,
            approver_user_id: "approver".into(),
            authority: "named".into(),
            state: "pending".into(),
            approver_pool_json: None,
            required_role: None,
            stage: Some("department_approval".into()),
            route_snapshot_json: Some("{\"templateVersion\":2}".into()),
            approver_name: Some("Approver Person".into()),
        }
    }

    #[test]
    fn approval_view_value_none_pins_ts_shape() {
        let core = ApprovalCore {
            view: FullApprovalView::NONE,
            instance: None,
            steps: Vec::new(),
            current: None,
            eligible_ids: Vec::new(),
        };
        assert_eq!(
            approval_view_json(&core, &[]),
            json!({
                "instance": null,
                "steps": [],
                "history": [],
                "currentApprover": null,
                "blockedReason": null,
                "eligibleApproverIds": [],
                "canOverride": false,
                "canDecide": false,
            })
        );
    }

    #[test]
    fn approval_view_payload_keeps_route_snapshot_raw_and_current_step() {
        let step = shape_step();
        let core = ApprovalCore {
            view: FullApprovalView {
                can_decide: true,
                can_override: false,
                blocked_reason: None,
                current_approver_id: Some("approver".into()),
                current_approver_name: Some("Approver Person".into()),
            },
            instance: Some(shape_instance(None)),
            steps: vec![step.clone()],
            current: Some(step),
            eligible_ids: vec!["approver".into()],
        };
        let history = vec![DecisionRow {
            id: "dec-1".into(),
            instance_id: "inst-1".into(),
            step_id: None,
            action: "initialize".into(),
            actor_user_id: "claimant".into(),
            previous_approver_user_id: None,
            approver_user_id: None,
            reason: String::new(),
            reviewed_version: 1,
            command_id: "cmd-1".into(),
            created_at: 10,
            authority_json: None,
            actor_name: Some("Claimant Person".into()),
            previous_approver_name: None,
            approver_name: None,
        }];
        let value = approval_view_json(&core, &history);
        assert_eq!(value["instance"]["id"], json!("inst-1"));
        assert_eq!(value["instance"]["record_type"], json!("expense"));
        assert_eq!(value["instance"]["state"], json!("pending"));
        assert_eq!(
            value["steps"][0]["route_snapshot_json"],
            json!("{\"templateVersion\":2}")
        );
        assert!(value["steps"][0]["route_snapshot_json"].is_string());
        assert_eq!(
            value["currentApprover"]["approver_user_id"],
            json!("approver")
        );
        assert_eq!(
            value["currentApprover"]["approver_name"],
            json!("Approver Person")
        );
        assert_eq!(value["canDecide"], json!(true));
        assert_eq!(value["eligibleApproverIds"], json!(["approver"]));
        assert_eq!(value["history"][0]["action"], json!("initialize"));
        assert_eq!(value["history"][0]["actor_name"], json!("Claimant Person"));
    }

    #[test]
    fn approval_view_payload_blocked_reason_wins_and_eligible_empty() {
        let step = shape_step();
        let core = ApprovalCore {
            view: FullApprovalView {
                can_decide: false,
                can_override: false,
                blocked_reason: Some("stored block".into()),
                current_approver_id: Some("approver".into()),
                current_approver_name: Some("Approver Person".into()),
            },
            instance: Some(shape_instance(Some("stored block"))),
            steps: vec![step.clone()],
            current: Some(step),
            eligible_ids: Vec::new(),
        };
        let value = approval_view_json(&core, &[]);
        assert_eq!(value["blockedReason"], json!("stored block"));
        assert_eq!(value["instance"]["blocked_reason"], json!("stored block"));
        assert_eq!(value["eligibleApproverIds"], json!([]));
        assert_eq!(value["canDecide"], json!(false));
    }

    #[tokio::test]
    async fn view_on_without_connection_is_unavailable() {
        let view = PgExpenseApprovalView;
        let granted = actor(&["workflow.people_manager"]);
        match view.view_on(None, &granted, "exp-named").await {
            Err(Error::Business(error)) => {
                assert_eq!(error.code, "EXPENSE_APPROVAL_UNAVAILABLE");
                assert!(matches!(error.kind, FailureKind::Unavailable));
            }
            other => panic!("expected unavailable, got {other:?}"),
        }
    }

    // -- DB-gated full approvalView coverage ------------------------------

    use crate::adapters::expense_work::ExpenseWorkSourceRow;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1),\
             ('dept','department','two','Dept Two','branch','company','branch','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-claimant','claimant','company','Claimant Person','TH','active',1,'fixture',0,0),\
             ('person-approver','approver','company','Approver Person','TH','active',1,'fixture',0,0),\
             ('person-manager','manager','company','Manager Person','TH','active',1,'fixture',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','work_role','Expense work role',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','work_role',1,'[\"workflow.people_manager\",\"workflow.finance_approver\",\"workflow.treasury\",\"expense.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','approver','local:approver','person-approver','active','local',1),\
             ('company','claimant','local:claimant','person-claimant','active','local',1),\
             ('company','manager','local:manager','person-manager','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('assignment-approver','approver','work_role','[]','company','branch',0,9007199254740991,1,'holding',NULL),\
             ('assignment-claimant','claimant','work_role','[]','company','branch',0,9007199254740991,1,'branch','branch'),\
             ('assignment-manager','manager','work_role','[]','company','branch',0,9007199254740991,1,'holding',NULL);\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('level-1','company','L1','Level 1',1,1,1,0,0,1);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-claimant','person-claimant','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('eng-approver','person-approver','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('eng-manager','person-manager','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('eng-claimant-v2','person-claimant','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-exp','chart-1','company','6000','Meals','expense','THB',0,0),\
             ('acct-pay','chart-1','company','2100','Payables','liability','THB',0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,status,workflow_version,workflow_stage,version,created_by,approved_by,created_at,updated_at,accounting_json) VALUES \
             ('exp-named','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp','R-1','Team lunch',NULL,'in_review',2,'department_approval',1,'claimant',NULL,1,100,'{}'),\
             ('exp-self','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp','R-2','Team lunch',NULL,'in_review',2,'department_approval',1,'claimant',NULL,1,200,'{}'),\
             ('exp-pool','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp','R-3','Team lunch','claimant','in_review',2,'accounts_approval',1,'claimant',NULL,1,300,'{}'),\
             ('exp-v2draft','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp',NULL,'Team lunch',NULL,'draft',2,'draft',1,'claimant',NULL,1,400,'{}');\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-named','company','branch','dept','expense','exp-named','request',1,'claimant','manager','pending',0,NULL,1,1,1),\
             ('inst-self','company','branch','dept','expense','exp-self','request',1,'claimant','manager','pending',0,NULL,1,1,1),\
             ('inst-pool','company','branch','dept','expense','exp-pool','request',1,'claimant','manager','pending',0,NULL,1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-named','inst-named',0,'approver','named','pending',NULL,NULL,'department_approval','{}'),\
             ('step-self','inst-self',0,'manager','named','pending',NULL,NULL,'department_approval','{}'),\
             ('step-pool','inst-pool',0,'approver','named','pending','[\"approver\",\"claimant\"]','finance_approver','accounts_approval','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn source_row(id: &str, status: &str, version: i64) -> ExpenseWorkSourceRow {
        ExpenseWorkSourceRow {
            id: id.into(),
            company_id: "company".into(),
            legal_name: "Claimant Person".into(),
            merchant: Some("Cafe".into()),
            currency: Some("THB".into()),
            amount_minor: Some(10000),
            tax_minor: 700,
            outstanding_minor: None,
            status: status.into(),
            workflow_version: version,
            workflow_stage: Some("draft".into()),
            created_by: "claimant".into(),
            prepared_by: None,
            claimant_user_id: Some("claimant".into()),
            approved_by: None,
            cancelled_at: None,
            updated_at: 100,
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            expense_date: Some("2026-11-01".into()),
            receipt_reference: None,
            business_purpose: "Team lunch".into(),
            category_account_id: Some("acct-exp".into()),
            request_kind: "expense".into(),
            accounting_json: "{}".into(),
        }
    }

    #[tokio::test]
    async fn full_approval_view_decide_self_pool_and_requirements_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::adapters::expense_approval::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut port = PgExpenseApprovalFull::new(NarrowExpenseFlow);
            let granted = actor(&["workflow.people_manager"]);

            // Named step, workflow permission held, active scope
            // holding: decidable exactly as retained approvalView.
            let named = port
                .approval(
                    Some(&mut transaction),
                    &granted,
                    &source_row("exp-named", "in_review", 2),
                )
                .await
                .unwrap();
            assert!(
                named.can_decide,
                "named decidable step must decide: {named:?}"
            );
            assert_eq!(named.blocked_reason, None);
            assert_eq!(named.current_approver_id.as_deref(), Some("approver"));

            // Same actor without the workflow permission: retained
            // canDecide is false (narrow fallback also false only via
            // identity; here permission is the deciding axis).
            let ungranted = actor(&[]);
            let denied_perm = port
                .approval(
                    Some(&mut transaction),
                    &ungranted,
                    &source_row("exp-named", "in_review", 2),
                )
                .await
                .unwrap();
            assert!(!denied_perm.can_decide);

            // Self-approval step (approver == assignee, any phase):
            // stepBlock refuses with the retained message.
            let self_row = port
                .approval(
                    Some(&mut transaction),
                    &granted,
                    &source_row("exp-self", "in_review", 2),
                )
                .await
                .unwrap();
            assert!(!self_row.can_decide);
            assert_eq!(self_row.blocked_reason.as_deref(), Some(MSG_SELF));

            // Pool step: approver is in the saved pool and holds the
            // step's workflow.finance_approver permission; pool
            // revalidation runs through the landed expense pool
            // candidates port and the step decides.
            let finance = actor(&["workflow.finance_approver"]);
            let pooled = port
                .approval(
                    Some(&mut transaction),
                    &finance,
                    &source_row("exp-pool", "in_review", 2),
                )
                .await
                .unwrap();
            assert_eq!(pooled.current_approver_id.as_deref(), Some("approver"));
            assert_eq!(pooled.blocked_reason, None);
            assert!(pooled.can_decide, "pool step must decide: {pooled:?}");

            // v2 draft requirements: claimant has two active
            // engagements, so the first missing entry is the retained
            // multiple-engagements message (legacy decorate would
            // have used the department route instead).
            let missing = port
                .requirements(
                    Some(&mut transaction),
                    &source_row("exp-v2draft", "draft", 2),
                )
                .await
                .unwrap();
            assert_eq!(
                missing.first().map(String::as_str),
                Some("Multiple active engagements need correction before this action.")
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn approval_view_value_over_postgres_named_self_pool_and_none() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::adapters::expense_approval::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            sqlx::query(
                "INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) VALUES ('dec-1','inst-named','initialize','claimant','',1,'cmd-1',10)",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();

            let granted: Vec<String> = vec!["workflow.people_manager".into()];
            let named = approval_view_value(
                &mut transaction,
                "approver",
                "assignment-approver",
                "work_role",
                "company",
                &granted,
                "exp-named",
            )
            .await
            .unwrap();
            assert_eq!(named["instance"]["id"], json!("inst-named"));
            assert_eq!(named["instance"]["record_type"], json!("expense"));
            assert_eq!(
                named["currentApprover"]["approver_user_id"],
                json!("approver")
            );
            assert_eq!(
                named["currentApprover"]["approver_name"],
                json!("Approver Person")
            );
            assert_eq!(named["canDecide"], json!(true));
            assert_eq!(named["blockedReason"], Value::Null);
            assert_eq!(named["steps"][0]["route_snapshot_json"], json!("{}"));
            assert!(named["eligibleApproverIds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|id| id == "approver"));
            assert_eq!(named["history"][0]["id"], json!("dec-1"));
            assert_eq!(named["history"][0]["actor_name"], json!("Claimant Person"));

            // Same actor without the workflow permission: the step
            // is still current, but the decision is refused.
            let denied = approval_view_value(
                &mut transaction,
                "approver",
                "assignment-approver",
                "work_role",
                "company",
                &[],
                "exp-named",
            )
            .await
            .unwrap();
            assert_eq!(denied["canDecide"], json!(false));
            assert_eq!(
                denied["currentApprover"]["approver_user_id"],
                json!("approver")
            );

            // Self-approval step: stored step-block reason surfaces
            // and the eligible set folds to empty.
            let self_view = approval_view_value(
                &mut transaction,
                "approver",
                "assignment-approver",
                "work_role",
                "company",
                &granted,
                "exp-self",
            )
            .await
            .unwrap();
            assert_eq!(self_view["blockedReason"], json!(MSG_SELF));
            assert_eq!(self_view["canDecide"], json!(false));
            assert_eq!(self_view["eligibleApproverIds"], json!([]));

            // Pool step decides for a pool member holding the
            // step's workflow permission.
            let finance: Vec<String> = vec!["workflow.finance_approver".into()];
            let pooled = approval_view_value(
                &mut transaction,
                "approver",
                "assignment-approver",
                "work_role",
                "company",
                &finance,
                "exp-pool",
            )
            .await
            .unwrap();
            assert_eq!(pooled["canDecide"], json!(true), "pool view: {pooled}");
            assert_eq!(
                pooled["currentApprover"]["approver_user_id"],
                json!("approver")
            );

            // No instance for the record: the retained empty view.
            let none = approval_view_value(
                &mut transaction,
                "approver",
                "assignment-approver",
                "work_role",
                "company",
                &granted,
                "exp-v2draft",
            )
            .await
            .unwrap();
            assert_eq!(
                none,
                json!({
                    "instance": null,
                    "steps": [],
                    "history": [],
                    "currentApprover": null,
                    "blockedReason": null,
                    "eligibleApproverIds": [],
                    "canOverride": false,
                    "canDecide": false,
                })
            );

            // Another company's instance is invisible (isolation).
            let isolated = approval_view_value(
                &mut transaction,
                "approver",
                "assignment-approver",
                "work_role",
                "other-company",
                &granted,
                "exp-named",
            )
            .await
            .unwrap();
            assert_eq!(isolated["instance"], Value::Null);
            assert_eq!(isolated["steps"], json!([]));

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn view_on_over_postgres_named_denied_self_and_none() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::adapters::expense_approval::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let view = PgExpenseApprovalView;
            let granted = actor(&["workflow.people_manager"]);

            let named = view
                .view_on(Some(&mut transaction), &granted, "exp-named")
                .await
                .unwrap();
            assert_eq!(named["instance"]["id"], json!("inst-named"));
            assert_eq!(named["instance"]["record_type"], json!("expense"));
            assert_eq!(
                named["currentApprover"]["approver_user_id"],
                json!("approver")
            );
            assert_eq!(
                named["currentApprover"]["approver_name"],
                json!("Approver Person")
            );
            assert_eq!(named["canDecide"], json!(true));
            assert_eq!(named["blockedReason"], Value::Null);
            assert_eq!(named["steps"][0]["route_snapshot_json"], json!("{}"));
            assert!(named["steps"][0]["route_snapshot_json"].is_string());
            assert!(
                named["eligibleApproverIds"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|id| id == "approver")
            );

            let denied = view
                .view_on(Some(&mut transaction), &actor(&[]), "exp-named")
                .await
                .unwrap();
            assert_eq!(denied["canDecide"], json!(false));
            assert_eq!(
                denied["currentApprover"]["approver_user_id"],
                json!("approver")
            );

            let self_view = view
                .view_on(Some(&mut transaction), &granted, "exp-self")
                .await
                .unwrap();
            assert_eq!(self_view["blockedReason"], json!(MSG_SELF));
            assert_eq!(self_view["canDecide"], json!(false));
            assert_eq!(self_view["eligibleApproverIds"], json!([]));

            let none = view
                .view_on(Some(&mut transaction), &granted, "exp-v2draft")
                .await
                .unwrap();
            assert_eq!(
                none,
                json!({
                    "instance": null,
                    "steps": [],
                    "history": [],
                    "currentApprover": null,
                    "blockedReason": null,
                    "eligibleApproverIds": [],
                    "canOverride": false,
                    "canDecide": false,
                })
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
