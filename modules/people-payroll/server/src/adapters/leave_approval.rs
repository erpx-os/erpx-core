//! Full-parity owner-local [`LeaveApprovalPort`] for leave work
//! rows: retained Workflow `approvalView('leave' |
//! 'leave_cancellation', id, actor)` semantics (active assignment
//! scope, workflow permission / policy steps, step-block rules,
//! department superior override), the Organization
//! `peopleRequestRoute` blocked reason for draft/rejected rows, and
//! the retained `getLeave` permitted actions.
//!
//! Provenance of the owner-local reads (this crate deliberately has
//! no workflow/identity-access/organization dependency; small fixed
//! predicates are executed verbatim with their registered-plan
//! provenance, the `expense_approval` precedent):
//!
//! * current instance + steps: Workflow `staff_approval`
//!   `read_latest_instance` CURRENT form + `read_steps` (with the
//!   approver legal name the retained step carries), extended with
//!   the instance `branch_id`/`department_id` columns the retained
//!   `ApprovalInstance` carries for the scope/override binds, and
//!   parameterized by record type (`leave` / `leave_cancellation`);
//! * active scope: Identity Access lane-12
//!   `APPROVAL_ACTIVE_SCOPE_SQL_TS` (`approvalViewActiveScope`,
//!   shared verbatim from `super::expense_approval`), binds
//!   `[assignment, user, company, role, now, now, policyStep,
//!   branch, department]`;
//! * eligible role users: Identity Access `pc_eligible_role_users`
//!   (`SQL_ELIGIBLE_ROLE_USERS`, shared verbatim ibid.), binds
//!   `[company, role, now, now, role, branch, department]`;
//! * person principals: `iam_members.principal_id` (lane-11
//!   `currentPersonPrincipals` mapping, shared via
//!   `super::expense_approval::principals`), falling back to the
//!   user id itself exactly as retained (`map.get(id) ?? id`);
//! * eligible approver identities: the landed owner port
//!   [`PgExpenseIdentityPort`] (`personIdentityIds`); for leave the
//!   retained seed is only `[current.approver_user_id]` — the
//!   saved-pool revalidation (`expensePoolCandidates` / step-block
//!   pool branch) is expense-only in the retained view and is not
//!   applied here;
//! * department/HR policy-step eligibility: the landed owner port
//!   [`PgExpenseDepartmentPort`] (`departmentStepEligible`) and the
//!   Organization `appointedHrEligible` core over the registry plan
//!   `dept_auth_read_seat` (shared verbatim ibid.);
//! * superior override: the Workflow `canOverrideStaffStep`
//!   predicate assembled owner-side exactly as the workflow
//!   `staff_override` adapter does — roster/active rows from this
//!   crate's `staff_people`, level/independence pure gates,
//!   `reporting_chain` from `super::expense_route`, the appointed
//!   CEO/HR seat read (`org_read_appointed_authority`, Organization
//!   `organization_owner_write`) and the lane-12
//!   `APPROVAL_OVERRIDE_SQL` role read, both verbatim below;
//! * draft/rejected route blocked reason: Organization
//!   `peopleRoute` — [`PgExpenseDepartmentPort::department_route`]
//!   (the landed `departmentRoute` port) plus its HR-reviewer tail
//!   (appointed `hr` seat via `dept_auth_read_seat`, else legacy
//!   `eligibleRoleUsers(scope, 'hr_admin')` over
//!   `pc_eligible_role_users` bound with the route scope).
//!
//! Documented non-parity (precise, mirroring the expense port):
//!
//! * `initializeLegacyApproval` is a write-side lazy initialization
//!   (route + notifications + guards) the retained view performs
//!   for blocked, step-less legacy `leave` instances (never for
//!   `leave_cancellation`). This read port never writes: such
//!   instances surface with their stored `blocked_reason`. The
//!   workflow command path retains the initialization; composition
//!   may bind the full workflow view instead if it wants the side
//!   effect inside its unit. `warm_pending` is therefore a
//!   read-only full view whose errors propagate exactly as the
//!   retained warm-up's do.
//! * The retained view also reads approval `history`; the Work
//!   decorate never consumes it, so it is not read here.
//! * `hasWorkflowPermission` evaluates `workflow.<role>` against
//!   the actor's projected effective permissions; the retained
//!   catalogue availability/scope checks are part of the binding's
//!   permission projection, as with every other owner port here.
//!
//! Binding contract (composition, on the caller's Holding
//! transaction): construct [`PgLeaveApprovalFull`] (unit struct —
//! leave work facts carry no requirements selection, unlike the
//! expense attachments-V2 bool) and pass it to
//! `read_leave_work_rows` in place of the narrow
//! [`PgLeaveApproval`](super::leave_work::PgLeaveApproval), e.g.
//! `read_leave_work_rows(conn, actor, purchase,
//! &mut PgLeaveApprovalFull, now)`. `read_leave_work_rows_pg`
//! deliberately keeps binding the narrow fallback, exactly as the
//! expense `_pg` convenience kept [`PgExpenseApproval`]
//! (super::expense_work::PgExpenseApproval); composition switches
//! its call to the full port explicitly. [`NoLeaveApprovalPort`]
//! (super::leave_work::NoLeaveApprovalPort) stays fail-loud for
//! unbound compositions.
use crate::adapters::expense_approval::{
    SQL_ACTIVE_SCOPE, SQL_ELIGIBLE_ROLE_USERS, SQL_HR_SEAT, active_person, clock_now, policy_step,
    principals, workflow_role_for_step,
};
use crate::adapters::expense_ports::{PgExpenseDepartmentPort, PgExpenseIdentityPort};
use crate::adapters::expense_route::{ExpenseDepartmentPort, ExpenseIdentityPort, reporting_chain};
use crate::adapters::leave_work::{
    LeaveApprovalFacts, LeaveApprovalFuture, LeaveApprovalPort, LeaveWorkActor, LeaveWorkSourceRow,
};
use crate::adapters::staff_facts::{StaffPersonFact, staff_people};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this approval port.
pub const CONTRACT_VERSION: &str = "people-payroll.leave-approval.v1";

const MSG_DEPT_STALE: &str = "The selected department approver no longer occupies the saved position. Reroute with a reason.";
const MSG_HR_STALE: &str = "The appointed HR reviewer is unavailable. Reroute with a reason.";
const MSG_SELF: &str = "This approval would be a self-approval.";
const MSG_AUTHORITY: &str =
    "The assigned approver no longer has the required company or HR authority.";
const MSG_HR_INDEPENDENT: &str = "The HR decision must be independent of the department decision.";
const MSG_UNAVAILABLE_STEP: &str =
    "The assigned approver is unavailable. An administrator must reroute with a reason.";
const MSG_HR_REVIEWER_REQUIRED: &str = "Appoint an independent HR reviewer for this request.";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEAVE_APPROVAL_UNAVAILABLE",
        "The leave approval view is unavailable.",
    )
}

/// Retained `hasWorkflowPermission(actor, role)` over the actor's
/// projected effective permissions (the [`LeaveWorkActor`] twin of
/// the expense port helper).
pub fn has_workflow_permission(actor: &LeaveWorkActor, role: &str) -> bool {
    actor.has_permission(&format!("workflow.{role}"))
}

/// Retained level gate of `canOverrideStaffStep`: both levels
/// truthy (present and non-zero, JS truthiness) and the reviewer
/// strictly senior (`reviewer.level_number < assigned.level_number`).
/// Pure core identical to the workflow `staff_override` domain.
pub fn superior_by_level(assigned_level: Option<i64>, reviewer_level: Option<i64>) -> bool {
    match (assigned_level, reviewer_level) {
        (Some(assigned), Some(reviewer)) => assigned != 0 && reviewer != 0 && reviewer < assigned,
        _ => false,
    }
}

/// Retained independence refusal of `canOverrideStaffStep`: neither
/// the requester nor the preparer (truthy ids only) is the reviewer
/// under the roster's user->person mapping.
pub fn independent_of_request(
    people: &[StaffPersonFact],
    reviewer_person_id: &str,
    requester_user_id: &str,
    preparer_user_id: Option<&str>,
) -> bool {
    let same_person = |user_id: &str| {
        people
            .iter()
            .any(|person| person.user_id == user_id && person.person_id == reviewer_person_id)
    };
    !((!requester_user_id.is_empty() && same_person(requester_user_id))
        || preparer_user_id.is_some_and(|preparer| !preparer.is_empty() && same_person(preparer)))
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
    branch_id: Option<String>,
    department_id: Option<String>,
    version: i64,
}

#[derive(Clone, Debug)]
struct StepRow {
    ordinal: i64,
    approver_user_id: String,
    approver_name: Option<String>,
    authority: String,
    required_role: Option<String>,
    stage: Option<String>,
    route_snapshot_json: Option<String>,
    state: String,
}

impl StepRow {
    fn snapshot(&self) -> Value {
        serde_json::from_str(self.route_snapshot_json.as_deref().unwrap_or("{}"))
            .unwrap_or(Value::Null)
    }
}

/// One step of the retained `ApprovalView.steps` projection
/// (owner-local detail reads consume these field-for-field).
#[derive(Clone, Debug, Default)]
pub(crate) struct FullStep {
    pub stage: Option<String>,
    pub authority: String,
    pub approver_name: Option<String>,
    pub state: String,
    pub ordinal: i64,
}

/// The approval-view facts the retained `getLeave` decorate
/// consumes from one `approvalView` call.
#[derive(Clone, Debug, Default)]
pub(crate) struct FullView {
    pub can_decide: bool,
    pub can_override: bool,
    pub blocked_reason: Option<String>,
    pub current_approver_name: Option<String>,
    pub steps: Vec<FullStep>,
    pub current_ordinal: Option<i64>,
}

/// Workflow `read_latest_instance` CURRENT form (provenance:
/// `modules/workflow/server/src/adapters/staff_approval.rs`),
/// extended with the instance branch/department/version columns
/// (version is the decision-preview apply guard, OC92 §5.2) and the
/// record-type bind the retained view reads per kind.
const SQL_CURRENT_INSTANCE: &str = "SELECT id,phase,requester_user_id,assignee_user_id,state,current_step,blocked_reason,branch_id,department_id,version FROM approval_instances WHERE record_type=$3 AND record_id=$1 AND company_id=$2 ORDER BY insertion_order DESC LIMIT 1";

/// Workflow `read_steps` columns (ibid.), including the approver
/// legal name and the step state the decision preview's
/// final-ness read consumes; the expense-only pool column the
/// retained step carries is not read because no leave branch
/// consumes it.
const SQL_STEPS: &str = "SELECT s.ordinal,s.approver_user_id,s.authority,s.required_role,s.stage,s.route_snapshot_json,s.state,p.legal_name approver_name FROM approval_steps s LEFT JOIN hr_people p ON p.user_id=s.approver_user_id AND p.company_id=$2 AND p.merged_into_id IS NULL WHERE s.instance_id=$1 ORDER BY s.ordinal LIMIT 100";

/// Organization `org_read_appointed_authority`
/// (`organization_owner_write.rs`), binds `[company, person, now]`.
const SQL_APPOINTED_AUTHORITY: &str = "SELECT 1 FROM authority_seats WHERE company_id=$1 AND person_id=$2 AND kind IN ('ceo','hr') AND effective_at<=$3 LIMIT 1";

/// Identity lane-12 `APPROVAL_OVERRIDE_SQL`
/// (`readCanOverrideStaffStepRole`), executable `$n` form verbatim.
/// Binds: assignment, company, user, branch, department.
const SQL_OVERRIDE_ROLE: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$4 OR scope_kind='department' AND scope_node_id=$5)";

fn appointed_person(snapshot: &Value) -> Option<&str> {
    snapshot
        .get("appointedPersonId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// JS truthiness of `snapshot.appointedPersonId` (`!!value`).
fn appointed_truthy(snapshot: &Value) -> bool {
    match snapshot.get("appointedPersonId") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(_) => true,
    }
}

/// Organization `appointedHrEligible` core: the `hr` seat for the
/// company must name the appointed person with a truthy
/// `effective_at` not in the future, and that person must be the
/// approver's active staff person. A non-string appointed id reads
/// ineligible exactly as retained (`typeof !== 'string'`).
async fn hr_eligible(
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
        || effective_at.is_none_or(|value| value == 0 || value > now)
    {
        return Ok(false);
    }
    match active_person(connection, company_id, user_id).await {
        Ok(person) => Ok(person.person_id == appointed_person_id),
        Err(Error::Business(error)) if error.code == "STAFF_LINK_REQUIRED" => Ok(false),
        Err(error) => Err(error),
    }
}

async fn eligible_role_users_at(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    role: &str,
    now: i64,
) -> Result<Vec<String>, Error> {
    let rows = sqlx::query(SQL_ELIGIBLE_ROLE_USERS)
        .bind(company_id)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(role)
        .bind(branch_id)
        .bind(department_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        ids.push(row.try_get::<String, _>("user_id")?);
    }
    Ok(ids)
}

/// The retained `stepBlock` for a leave/leave_cancellation step.
/// The expense pool branch is expense-only in the retained view
/// and never runs here; the remaining try-block (principals,
/// active-staff probes, self-approval, HR/holding-owner authority)
/// is executed in retained order, with a staff-link refusal the
/// retained BusinessRuleError catch and anything else propagating.
async fn step_block(
    connection: &mut PgConnection,
    company_id: &str,
    instance: &InstanceRow,
    step: &StepRow,
    steps: &[StepRow],
    now: i64,
) -> Result<Option<String>, Error> {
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
    if step.stage.as_deref() == Some("hr_approval") && appointed_truthy(&snapshot) {
        let eligible = match appointed_person(&snapshot) {
            Some(appointed) => {
                hr_eligible(
                    connection,
                    company_id,
                    &step.approver_user_id,
                    appointed,
                    now,
                )
                .await?
            }
            None => false,
        };
        if !eligible {
            return Ok(Some(MSG_HR_STALE.to_owned()));
        }
    }
    let mut principal_ids: Vec<String> = vec![step.approver_user_id.clone()];
    principal_ids.extend(steps.iter().map(|s| s.approver_user_id.clone()));
    principal_ids.push(instance.requester_user_id.clone());
    if let Some(assignee) = &instance.assignee_user_id {
        principal_ids.push(assignee.clone());
    }
    let map = principals(connection, company_id, &principal_ids).await?;
    let principal = |id: &str| map.get(id).cloned().unwrap_or_else(|| id.to_owned());
    match active_person(connection, company_id, &step.approver_user_id).await {
        Ok(_) => {}
        Err(Error::Business(error)) if error.code == "STAFF_LINK_REQUIRED" => {
            return Ok(Some(MSG_UNAVAILABLE_STEP.to_owned()));
        }
        Err(error) => return Err(error),
    }
    if let Some(assignee) = &instance.assignee_user_id {
        match active_person(connection, company_id, assignee).await {
            Ok(_) => {}
            Err(Error::Business(error)) if error.code == "STAFF_LINK_REQUIRED" => {
                return Ok(Some(MSG_UNAVAILABLE_STEP.to_owned()));
            }
            Err(error) => return Err(error),
        }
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
    if (step.authority == "hr_admin" && !appointed_truthy(&snapshot))
        || step.authority == "holding_owner"
    {
        let eligible_now = eligible_role_users_at(
            connection,
            company_id,
            instance.branch_id.as_deref(),
            instance.department_id.as_deref(),
            &step.authority,
            now,
        )
        .await?;
        if !eligible_now.iter().any(|id| *id == approver_principal) {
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

/// Exactly-one active staff row or `None`; any active-read failure
/// swallows to `None`, exactly the retained `.catch(() => null)`
/// on both `activeStaff` calls inside `canOverrideStaffStep`.
async fn active_person_opt(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Option<StaffPersonFact> {
    active_person(connection, company_id, user_id).await.ok()
}

/// Retained `canOverrideStaffStep(context, actor)` assembled
/// owner-side (see the module provenance): roster + exactly-one
/// active rows, level gate, requester/preparer independence,
/// reporting-chain membership (its cycle/manager conflicts
/// propagate unchanged), then appointed CEO/HR seat or the scoped
/// people-manager role — either admits.
#[allow(clippy::too_many_arguments)]
async fn can_override_staff_step(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    requester_user_id: &str,
    preparer_user_id: Option<&str>,
    assigned_user_id: &str,
    actor: &LeaveWorkActor,
    now: i64,
) -> Result<bool, Error> {
    let people = staff_people(connection, company_id).await?;
    let assigned = active_person_opt(connection, company_id, assigned_user_id).await;
    let reviewer = active_person_opt(connection, company_id, &actor.user_id).await;
    let (Some(assigned), Some(reviewer)) = (assigned, reviewer) else {
        return Ok(false);
    };
    if !superior_by_level(assigned.level_number, reviewer.level_number) {
        return Ok(false);
    }
    if !independent_of_request(
        &people,
        &reviewer.person_id,
        requester_user_id,
        preparer_user_id,
    ) {
        return Ok(false);
    }
    let chain = reporting_chain(&people, &assigned.person_id)?;
    if !chain
        .iter()
        .any(|person| person.person_id == reviewer.person_id)
    {
        return Ok(false);
    }
    let appointed = sqlx::query_scalar::<_, i32>(SQL_APPOINTED_AUTHORITY)
        .bind(company_id)
        .bind(&reviewer.person_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    let role = sqlx::query_scalar::<_, i32>(SQL_OVERRIDE_ROLE)
        .bind(&actor.assignment_id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(branch_id)
        .bind(department_id)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    Ok(appointed || role)
}

/// Retained `canOverrideDepartment`: only a pending instance whose
/// current step is a department step (`stage` or `authority`) can
/// be overridden, by a superior in the assigned approver's chain.
async fn can_override_department(
    connection: &mut PgConnection,
    actor: &LeaveWorkActor,
    instance: &InstanceRow,
    step: &StepRow,
    now: i64,
) -> Result<bool, Error> {
    if instance.state != "pending"
        || !(step.stage.as_deref() == Some("department_approval") || step.authority == "department")
    {
        return Ok(false);
    }
    can_override_staff_step(
        connection,
        &actor.company_id,
        instance.branch_id.as_deref(),
        instance.department_id.as_deref(),
        &instance.requester_user_id,
        instance.assignee_user_id.as_deref(),
        &step.approver_user_id,
        actor,
        now,
    )
    .await
}

/// Organization `peopleRoute` blocked reason for one requester:
/// the landed department route, then the independent-HR tail. A
/// missing/ambiguous requester staff link propagates exactly as
/// the retained `activeStaff` throw inside `departmentRoute`
/// (outside its blocked-reason try); the HR tail reads the
/// appointed `hr` seat first (no effective-at gate, as retained),
/// else the legacy eligible `hr_admin` users on the route scope.
async fn people_request_route_blocked(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> Result<Option<String>, Error> {
    let mut department = PgExpenseDepartmentPort;
    let route = department
        .department_route(connection, company_id, user_id, &[])
        .await?;
    if route.blocked_reason.is_some() {
        return Ok(route.blocked_reason);
    }
    let mut forbidden: HashSet<String> = route
        .steps
        .iter()
        .map(|step| step.user_id.clone())
        .collect();
    forbidden.insert(user_id.to_owned());
    let seat = sqlx::query(SQL_HR_SEAT)
        .bind(company_id)
        .bind("hr")
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let appointed_person: Option<String> = match seat {
        Some(row) => row.try_get::<Option<String>, _>("person_id")?,
        None => None,
    };
    let people = staff_people(connection, company_id).await?;
    let appointed_user = appointed_person
        .and_then(|person_id| {
            people
                .iter()
                .find(|person| person.person_id == person_id)
                .map(|person| person.user_id.clone())
        })
        .filter(|candidate| !forbidden.contains(candidate));
    let legacy = eligible_role_users_at(
        connection,
        company_id,
        route.scope.branch_id.as_deref(),
        route.scope.department_id.as_deref(),
        "hr_admin",
        now,
    )
    .await?;
    let reviewer = appointed_user.or_else(|| {
        legacy
            .into_iter()
            .find(|candidate| !forbidden.contains(candidate))
    });
    Ok(if reviewer.is_none() {
        Some(MSG_HR_REVIEWER_REQUIRED.to_owned())
    } else {
        None
    })
}

pub(crate) async fn approval_view(
    connection: &mut PgConnection,
    actor: &LeaveWorkActor,
    kind: &str,
    record_id: &str,
) -> Result<FullView, Error> {
    let now = clock_now(connection).await?;
    let instance_row = sqlx::query(SQL_CURRENT_INSTANCE)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(kind)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(instance_row) = instance_row else {
        return Ok(FullView::default());
    };
    let instance = InstanceRow {
        id: instance_row.try_get("id")?,
        phase: instance_row.try_get("phase")?,
        requester_user_id: instance_row.try_get("requester_user_id")?,
        assignee_user_id: instance_row.try_get("assignee_user_id")?,
        state: instance_row.try_get("state")?,
        current_step: instance_row.try_get("current_step")?,
        blocked_reason: instance_row.try_get("blocked_reason")?,
        branch_id: instance_row.try_get("branch_id")?,
        department_id: instance_row.try_get("department_id")?,
        version: instance_row.try_get("version")?,
    };
    let step_rows = sqlx::query(SQL_STEPS)
        .bind(&instance.id)
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut steps = Vec::with_capacity(step_rows.len());
    for found in step_rows {
        steps.push(StepRow {
            ordinal: found.try_get("ordinal")?,
            approver_user_id: found.try_get("approver_user_id")?,
            approver_name: found.try_get("approver_name")?,
            authority: found.try_get("authority")?,
            required_role: found.try_get("required_role")?,
            stage: found.try_get("stage")?,
            route_snapshot_json: found.try_get("route_snapshot_json")?,
            state: found.try_get("state")?,
        });
    }
    let current = if instance.state == "pending" {
        steps
            .iter()
            .find(|step| step.ordinal == instance.current_step)
    } else {
        None
    };
    let blocked_reason = match &instance.blocked_reason {
        Some(reason) => Some(reason.clone()),
        None => match current {
            Some(step) => {
                step_block(connection, &actor.company_id, &instance, step, &steps, now).await?
            }
            None => None,
        },
    };
    let policy = current.is_some_and(|step| policy_step(step.stage.as_deref(), &step.snapshot()));
    let active_scope = sqlx::query_scalar::<_, Option<i32>>(SQL_ACTIVE_SCOPE)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.company_id)
        .bind(&actor.role)
        .bind(now)
        .bind(now)
        .bind(policy)
        .bind(&instance.branch_id)
        .bind(&instance.department_id)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    let can_override = match current {
        Some(step) => can_override_department(connection, actor, &instance, step, now).await?,
        None => false,
    };
    let can_decide = match (current, &blocked_reason) {
        (Some(step), None) if active_scope => {
            let mut identities = PgExpenseIdentityPort;
            let eligible = identities
                .identity_ids(
                    connection,
                    &actor.company_id,
                    std::slice::from_ref(&step.approver_user_id),
                )
                .await?;
            let permitted = policy
                || has_workflow_permission(
                    actor,
                    &workflow_role_for_step(&step.authority, step.required_role.as_deref()),
                );
            permitted && eligible.iter().any(|id| *id == actor.user_id)
        }
        _ => false,
    };
    let steps = steps
        .iter()
        .map(|step| FullStep {
            stage: step.stage.clone(),
            authority: step.authority.clone(),
            approver_name: step.approver_name.clone(),
            state: step.state.clone(),
            ordinal: step.ordinal,
        })
        .collect();
    Ok(FullView {
        can_decide,
        can_override,
        blocked_reason,
        current_approver_name: current.and_then(|step| step.approver_name.clone()),
        steps,
        current_ordinal: current.map(|step| step.ordinal),
    })
}

/// Read-only decision preview for the application leave command's
/// `prepare_decision` (OC92 §5.2): retained reason gates first, then
/// the latest instance/step state and the TS-`approvalView`-faithful
/// eligibility from [`approval_view`]. Errors carry the Workflow
/// inner codes (`REASON_REQUIRED`, `APPROVAL_INSTANCE_NOT_FOUND`,
/// `APPROVAL_NOT_PENDING`, `APPROVAL_STEP_MISSING`,
/// `CURRENT_APPROVER_REQUIRED`) so the composing Workflow apply
/// surfaces the retained refusal verbatim. `instance_version` is the
/// version the Workflow apply compares its `expected_version`
/// against (the instance version, not the people record version).
pub(crate) struct LeaveDecisionPreview {
    pub instance_id: String,
    pub instance_version: i64,
    pub final_decision: bool,
    pub can_decide: bool,
    pub can_override: bool,
    pub current_approver_user_id: String,
    pub blocked_reason: Option<String>,
}

pub(crate) async fn leave_decision_preview(
    connection: &mut PgConnection,
    actor: &LeaveWorkActor,
    kind: &str,
    row: &LeaveWorkSourceRow,
    approve: bool,
    override_decision: bool,
    note: &str,
) -> Result<LeaveDecisionPreview, Error> {
    if !approve && note.trim().is_empty() {
        return Err(Error::from(BusinessError::invalid(
            "REASON_REQUIRED",
            "Explain why this work is being rejected.",
        )));
    }
    if override_decision && note.trim().chars().count() < 3 {
        return Err(Error::from(BusinessError::invalid(
            "REASON_REQUIRED",
            "Explain why this work is being rejected.",
        )));
    }
    let instance_row = sqlx::query(SQL_CURRENT_INSTANCE)
        .bind(&row.id)
        .bind(&actor.company_id)
        .bind(kind)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(instance_row) = instance_row else {
        return Err(Error::from(BusinessError::new(
            FailureKind::NotFound,
            "APPROVAL_INSTANCE_NOT_FOUND",
            "The approval is not available.",
        )));
    };
    let instance = InstanceRow {
        id: instance_row.try_get("id")?,
        phase: instance_row.try_get("phase")?,
        requester_user_id: instance_row.try_get("requester_user_id")?,
        assignee_user_id: instance_row.try_get("assignee_user_id")?,
        state: instance_row.try_get("state")?,
        current_step: instance_row.try_get("current_step")?,
        blocked_reason: instance_row.try_get("blocked_reason")?,
        branch_id: instance_row.try_get("branch_id")?,
        department_id: instance_row.try_get("department_id")?,
        version: instance_row.try_get("version")?,
    };
    if instance.state != "pending" {
        return Err(Error::from(BusinessError::new(
            FailureKind::Conflict,
            "APPROVAL_NOT_PENDING",
            "Only a pending approval can be decided.",
        )));
    }
    let step_rows = sqlx::query(SQL_STEPS)
        .bind(&instance.id)
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut steps = Vec::with_capacity(step_rows.len());
    for found in step_rows {
        steps.push(StepRow {
            ordinal: found.try_get("ordinal")?,
            approver_user_id: found.try_get("approver_user_id")?,
            approver_name: found.try_get("approver_name")?,
            authority: found.try_get("authority")?,
            required_role: found.try_get("required_role")?,
            stage: found.try_get("stage")?,
            route_snapshot_json: found.try_get("route_snapshot_json")?,
            state: found.try_get("state")?,
        });
    }
    let Some(current) = steps
        .iter()
        .find(|step| step.ordinal == instance.current_step)
    else {
        return Err(Error::from(BusinessError::new(
            FailureKind::Conflict,
            "APPROVAL_STEP_MISSING",
            "The current approval step is missing.",
        )));
    };
    let current_approver_user_id = current.approver_user_id.clone();
    let current_ordinal = current.ordinal;
    let view = approval_view(connection, actor, kind, &row.id).await?;
    let final_decision = !approve
        || !steps
            .iter()
            .any(|step| step.ordinal > current_ordinal && step.state == "pending");
    let eligible = if override_decision {
        view.can_override
    } else {
        view.can_decide
    };
    if !eligible {
        // `BusinessError` messages are `&'static str`, so the view's
        // dynamic `blocked_reason` cannot ride in the message; the
        // Workflow static message stands (code/kind verbatim). The
        // reason itself still surfaces on the eligible preview and
        // in the owner-local view.
        return Err(Error::from(BusinessError::new(
            FailureKind::Forbidden,
            "CURRENT_APPROVER_REQUIRED",
            "Only the named approver of the current step can decide.",
        )));
    }
    Ok(LeaveDecisionPreview {
        instance_id: instance.id,
        instance_version: instance.version,
        final_decision,
        can_decide: view.can_decide,
        can_override: view.can_override,
        current_approver_user_id,
        blocked_reason: view.blocked_reason,
    })
}

/// Retained `getLeave` decorate facts over the two views (after
/// the caller overwrote the leave view's blocked reason with the
/// people-request route for draft/rejected rows): permitted
/// actions in retained order (pre-purchase-filter), and the
/// effective current-approver name / blocked reason from
/// `(cancellationApproval ?? approval)`.
fn full_facts(
    actor: &LeaveWorkActor,
    row: &LeaveWorkSourceRow,
    approval: &FullView,
    cancellation: Option<&FullView>,
) -> LeaveApprovalFacts {
    let own = row.created_by == actor.user_id;
    let mut actions: Vec<String> = Vec::new();
    if let Some(cancellation) = cancellation {
        if cancellation.can_decide {
            actions.push("approve_cancellation".into());
            actions.push("reject_cancellation".into());
        }
    }
    if own && matches!(row.state.as_str(), "draft" | "rejected") {
        actions.push("save".into());
        if approval.blocked_reason.is_none() {
            actions.push("submit".into());
        }
    }
    if own
        && matches!(
            row.state.as_str(),
            "draft" | "rejected" | "pending_approval" | "approved"
        )
        && row.cancellation_state.as_deref() != Some("pending_review")
    {
        actions.push("cancel".into());
    }
    if approval.can_decide && row.state == "pending_approval" {
        actions.push("approve".into());
        actions.push("reject".into());
    }
    if approval.can_override && row.state == "pending_approval" {
        actions.push("override_approve".into());
        actions.push("override_reject".into());
    }
    let (current_approver_name, blocked_reason) = match cancellation {
        Some(cancellation) => (
            cancellation.current_approver_name.clone(),
            cancellation.blocked_reason.clone(),
        ),
        None => (
            approval.current_approver_name.clone(),
            approval.blocked_reason.clone(),
        ),
    };
    LeaveApprovalFacts {
        permitted_actions: actions,
        current_approver_name,
        blocked_reason,
    }
}

/// Full-parity PG leave approval port. See the module docs for
/// provenance, the precise remaining narrowing (write-side legacy
/// initialization), and the composition binding.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgLeaveApprovalFull;

impl PgLeaveApprovalFull {
    pub fn new() -> Self {
        Self
    }
}

impl LeaveApprovalPort for PgLeaveApprovalFull {
    fn warm_pending<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a LeaveWorkActor,
        id: &'a str,
    ) -> LeaveApprovalFuture<'a, ()> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            // Retained pending warm-up: the full `leave` view read.
            // The retained view's legacy-route initialization write
            // is not performed by this read port (module docs).
            approval_view(connection, actor, "leave", id).await?;
            Ok(())
        })
    }

    fn leave_view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a LeaveWorkActor,
        row: &'a LeaveWorkSourceRow,
    ) -> LeaveApprovalFuture<'a, LeaveApprovalFacts> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let mut approval = approval_view(connection, actor, "leave", &row.id).await?;
            if matches!(row.state.as_str(), "draft" | "rejected") {
                let now = clock_now(connection).await?;
                approval.blocked_reason = people_request_route_blocked(
                    connection,
                    &actor.company_id,
                    &row.created_by,
                    now,
                )
                .await?;
            }
            let cancellation = if row.cancellation_state.as_deref() == Some("pending_review") {
                Some(approval_view(connection, actor, "leave_cancellation", &row.id).await?)
            } else {
                None
            };
            Ok(full_facts(actor, row, &approval, cancellation.as_ref()))
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use serde_json::json;

    fn actor(user: &str, permissions: &[&str]) -> LeaveWorkActor {
        LeaveWorkActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            assignment_id: match user {
                "manager-user" => "a-manager".into(),
                "superior-user" => "a-superior".into(),
                "requester-user" => "a-requester".into(),
                "blocked-user" => "a-blocked".into(),
                other => format!("a-{other}"),
            },
            role: "work_role".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn source(
        id: &str,
        state: &str,
        created_by: &str,
        cancellation: Option<&str>,
    ) -> LeaveWorkSourceRow {
        LeaveWorkSourceRow {
            id: id.into(),
            number: "LV-1".into(),
            state: state.into(),
            start_date: "2026-11-10".into(),
            days: 2,
            handover_note: "Note".into(),
            created_by: created_by.into(),
            updated_at: 100,
            cancellation_state: cancellation.map(str::to_owned),
        }
    }

    fn view(can_decide: bool, can_override: bool, blocked: Option<&str>) -> FullView {
        FullView {
            can_decide,
            can_override,
            blocked_reason: blocked.map(str::to_owned),
            current_approver_name: Some("Manager".into()),
            steps: Vec::new(),
            current_ordinal: None,
        }
    }

    #[test]
    fn full_facts_match_retained_get_leave_order() {
        let granted = actor("manager-user", &["workflow.people_manager"]);
        let own = actor("requester-user", &[]);

        // Own unblocked draft: save/submit/cancel, no approver name
        // leak from an empty view.
        let row = source("leave-draft", "draft", "requester-user", None);
        let facts = full_facts(&own, &row, &FullView::default(), None);
        assert_eq!(facts.permitted_actions, ["save", "submit", "cancel"]);
        assert_eq!(facts.current_approver_name, None);
        assert_eq!(facts.blocked_reason, None);

        // Route-blocked draft: submit withheld, blocked surfaced.
        let blocked_view = view(false, false, Some("Appoint a department head"));
        let facts = full_facts(&own, &row, &blocked_view, None);
        assert_eq!(facts.permitted_actions, ["save", "cancel"]);
        assert_eq!(
            facts.blocked_reason.as_deref(),
            Some("Appoint a department head")
        );

        // Pending: decide and override both retained, in order.
        let pending = source("leave-pending", "pending_approval", "requester-user", None);
        let facts = full_facts(&granted, &pending, &view(true, true, None), None);
        assert_eq!(
            facts.permitted_actions,
            ["approve", "reject", "override_approve", "override_reject"]
        );
        assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));

        // Cancellation branch: cancellation view wins name/blocked
        // and suppresses the owner's own cancel action.
        let cancelling = source(
            "leave-cancel",
            "approved",
            "requester-user",
            Some("pending_review"),
        );
        let facts = full_facts(
            &own,
            &cancelling,
            &view(false, false, None),
            Some(&view(true, false, None)),
        );
        assert_eq!(
            facts.permitted_actions,
            ["approve_cancellation", "reject_cancellation"]
        );
        let facts = full_facts(
            &actor("manager-user", &[]),
            &cancelling,
            &view(false, false, None),
            Some(&view(true, false, None)),
        );
        assert_eq!(
            facts.permitted_actions,
            ["approve_cancellation", "reject_cancellation"]
        );
        assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));
    }

    #[test]
    fn override_pure_gates_match_retained_rules() {
        assert!(superior_by_level(Some(3), Some(1)));
        assert!(!superior_by_level(Some(1), Some(3)));
        assert!(!superior_by_level(Some(2), Some(2)));
        assert!(!superior_by_level(Some(0), Some(1)), "zero level is falsy");
        assert!(!superior_by_level(Some(3), None));

        let person = |user: &str, person_id: &str| StaffPersonFact {
            user_id: user.into(),
            person_id: person_id.into(),
            legal_name: "X".into(),
            branch_id: None,
            department_id: None,
            position_id: None,
            level_id: None,
            level_number: None,
            manager_person_id: None,
            engagement_id: "e".into(),
            engagement_version: 1,
        };
        let people = vec![
            person("requester-1", "p-reviewer"),
            person("creator-1", "p-other"),
        ];
        assert!(!independent_of_request(
            &people,
            "p-reviewer",
            "requester-1",
            Some("creator-1")
        ));
        assert!(independent_of_request(
            &people,
            "p-reviewer",
            "someone-else",
            Some("creator-1")
        ));
        assert!(independent_of_request(&people, "p-reviewer", "", None));

        let granted = actor("manager-user", &["workflow.people_manager"]);
        assert!(has_workflow_permission(&granted, "people_manager"));
        assert!(!has_workflow_permission(&granted, "hr_admin"));
        assert_eq!(workflow_role_for_step("named", None), "people_manager");
        assert_eq!(workflow_role_for_step("department", None), "people_manager");
        assert_eq!(
            workflow_role_for_step("named", Some("finance_approver")),
            "finance_approver"
        );
        assert!(policy_step(
            Some("hr_approval"),
            &json!({"appointedPersonId": "person-hr"})
        ));
        assert!(!policy_step(Some("hr_approval"), &json!({})));
    }

    #[tokio::test]
    async fn full_port_without_connection_fails_loud() {
        let mut port = PgLeaveApprovalFull::new();
        let manager = actor("manager-user", &["workflow.people_manager"]);
        let error = port
            .warm_pending(None, &manager, "leave-pending")
            .await
            .unwrap_err();
        match error {
            Error::Business(error) => assert_eq!(error.code, "LEAVE_APPROVAL_UNAVAILABLE"),
            other => panic!("expected business error, got {other:?}"),
        }
        let mut port = PgLeaveApprovalFull::new();
        let row = source("leave-draft", "draft", "requester-user", None);
        let error = port.leave_view(None, &manager, &row).await.unwrap_err();
        match error {
            Error::Business(error) => assert_eq!(error.code, "LEAVE_APPROVAL_UNAVAILABLE"),
            other => panic!("expected business error, got {other:?}"),
        }
    }

    // -- DB-gated full approvalView coverage ------------------------------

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
             ('branch-1','branch','main','Main branch','company','company','branch-1','active',1),\
             ('branch-2','branch','two','Branch Two','company','company','branch-2','active',1),\
             ('dept-1','department','dept-one','Dept One','branch-1','company','branch-1','active',1),\
             ('dept-2','department','dept-two','Dept Two','branch-1','company','branch-1','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-requester','requester-user','company','Requester','TH','active',1,'fixture',0,0),\
             ('p-manager','manager-user','company','Manager','TH','active',1,'fixture',0,0),\
             ('p-superior','superior-user','company','Superior','TH','active',1,'fixture',0,0),\
             ('p-hr','hr-user','company','HR Person','TH','active',1,'fixture',0,0),\
             ('p-blocked','blocked-user','company','Blocked','TH','active',1,'fixture',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','work_role','Leave work role',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','work_role',1,'[\"workflow.people_manager\",\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','requester-user','local:requester-user','p-requester','active','local',1),\
             ('company','manager-user','local:manager-user','p-manager','active','local',1),\
             ('company','superior-user','local:superior-user','p-superior','active','local',1),\
             ('company','hr-user','local:hr-user','p-hr','active','local',1),\
             ('company','blocked-user','local:blocked-user','p-blocked','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('a-requester','requester-user','work_role','[]','company','branch-1',0,9007199254740991,1,'branch','branch-1'),\
             ('a-manager','manager-user','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL),\
             ('a-manager-branch2','manager-user','work_role','[]','company','branch-2',0,9007199254740991,1,'branch','branch-2'),\
             ('a-superior','superior-user','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL),\
             ('a-hr','hr-user','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL),\
             ('a-blocked','blocked-user','work_role','[]','company','branch-1',0,9007199254740991,1,'branch','branch-1');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('lvl-1','company','L1','Level 1',1,1,1,0,0,1),\
             ('lvl-3','company','L3','Level 3',3,1,1,0,0,3),\
             ('lvl-5','company','L5','Level 5',5,1,1,0,0,5);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-requester','p-requester','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','p-manager','lvl-5','Worker','THB',1,'fixture',0,0),\
             ('e-manager','p-manager','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','p-superior','lvl-3','Worker','THB',1,'fixture',0,0),\
             ('e-superior','p-superior','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31',NULL,'lvl-1','Worker','THB',1,'fixture',0,0),\
             ('e-hr','p-hr','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','p-superior','lvl-3','Worker','THB',1,'fixture',0,0),\
             ('e-blocked','p-blocked','company','branch-1','dept-2','employee','salaried','active','2000-01-01','2999-12-31','p-manager','lvl-5','Worker','THB',1,'fixture',0,0);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-1','p-manager',1),\
             ('company','hr','company','p-hr',1) \
             ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-pending','company','branch-1','dept-1','leave','leave-pending','request',1,'requester-user',NULL,'pending',0,NULL,1,1,1),\
             ('inst-override','company','branch-1','dept-1','leave','leave-override','request',1,'requester-user',NULL,'pending',0,NULL,1,1,1),\
             ('inst-cancel','company','branch-1','dept-1','leave_cancellation','leave-cancel','request',1,'requester-user',NULL,'pending',0,NULL,1,1,1),\
             ('inst-self','company','branch-1','dept-1','leave','leave-self','request',1,'manager-user',NULL,'pending',0,NULL,1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-pending','inst-pending',0,'manager-user','named','pending',NULL,NULL,'supervisor','{}'),\
             ('step-override','inst-override',0,'manager-user','department','pending',NULL,NULL,'department_approval','{}'),\
             ('step-cancel','inst-cancel',0,'manager-user','named','pending',NULL,NULL,'supervisor','{}'),\
             ('step-self','inst-self',0,'manager-user','named','pending',NULL,NULL,'supervisor','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn full_leave_view_decide_scope_override_route_and_cancellation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut port = PgLeaveApprovalFull::new();
            let requester = actor("requester-user", &[]);
            let manager = actor("manager-user", &["workflow.people_manager"]);

            // Own draft with a resolvable people route (dept head +
            // appointed HR): save/submit/cancel, no blocked reason.
            let draft = source("leave-draft", "draft", "requester-user", None);
            let facts = port
                .leave_view(Some(&mut transaction), &requester, &draft)
                .await
                .unwrap();
            assert_eq!(facts.permitted_actions, ["save", "submit", "cancel"]);
            assert_eq!(facts.blocked_reason, None);
            assert_eq!(facts.current_approver_name, None);

            // Route-blocked draft (dept-2 has no head/policy): the
            // organization people-request route overwrites the
            // blocked reason and withholds submit.
            let blocked_actor = actor("blocked-user", &[]);
            let blocked_draft = source("leave-blocked", "draft", "blocked-user", None);
            let facts = port
                .leave_view(Some(&mut transaction), &blocked_actor, &blocked_draft)
                .await
                .unwrap();
            assert_eq!(facts.permitted_actions, ["save", "cancel"]);
            assert_eq!(
                facts.blocked_reason.as_deref(),
                Some("Appoint a department head or publish an acting flow.")
            );

            // Approver pending decidable: named step + people_manager
            // permission + holding active scope.
            port.warm_pending(Some(&mut transaction), &manager, "leave-pending")
                .await
                .unwrap();
            let pending = source("leave-pending", "pending_approval", "requester-user", None);
            let facts = port
                .leave_view(Some(&mut transaction), &manager, &pending)
                .await
                .unwrap();
            assert_eq!(facts.permitted_actions, ["approve", "reject"]);
            assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));
            assert_eq!(facts.blocked_reason, None);

            // Same approver without the workflow permission: retained
            // canDecide is false.
            let ungranted = actor("manager-user", &[]);
            let facts = port
                .leave_view(Some(&mut transaction), &ungranted, &pending)
                .await
                .unwrap();
            assert!(facts.permitted_actions.is_empty(), "{facts:?}");

            // Scope denial: the branch-2-scoped assignment does not
            // cover the instance branch/department scope.
            let mut scoped = manager.clone();
            scoped.assignment_id = "a-manager-branch2".into();
            let facts = port
                .leave_view(Some(&mut transaction), &scoped, &pending)
                .await
                .unwrap();
            assert!(facts.permitted_actions.is_empty(), "{facts:?}");
            assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));

            // Department-step override: the superior (level 1, in the
            // assigned manager's reporting chain, scoped
            // people-manager role) overrides without deciding.
            let superior = actor("superior-user", &["workflow.people_manager"]);
            let override_row = source("leave-override", "pending_approval", "requester-user", None);
            let facts = port
                .leave_view(Some(&mut transaction), &superior, &override_row)
                .await
                .unwrap();
            assert_eq!(
                facts.permitted_actions,
                ["override_approve", "override_reject"],
                "{facts:?}"
            );
            assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));

            // Self-approval step: stepBlock refuses loudly.
            let self_row = source("leave-self", "pending_approval", "manager-user", None);
            let facts = port
                .leave_view(Some(&mut transaction), &manager, &self_row)
                .await
                .unwrap();
            // The manager created this request, so the retained own
            // cancel action still applies; approve/reject do not.
            assert_eq!(facts.permitted_actions, ["cancel"], "{facts:?}");
            assert_eq!(facts.blocked_reason.as_deref(), Some(MSG_SELF));

            // Cancellation branch: the cancellation view decides and
            // supplies the effective name/blocked; the requester
            // loses the own cancel action while review is pending.
            let cancelling = source(
                "leave-cancel",
                "approved",
                "requester-user",
                Some("pending_review"),
            );
            let facts = port
                .leave_view(Some(&mut transaction), &manager, &cancelling)
                .await
                .unwrap();
            assert_eq!(
                facts.permitted_actions,
                ["approve_cancellation", "reject_cancellation"]
            );
            assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));
            assert_eq!(facts.blocked_reason, None);
            let facts = port
                .leave_view(Some(&mut transaction), &requester, &cancelling)
                .await
                .unwrap();
            assert!(facts.permitted_actions.is_empty(), "{facts:?}");
            assert_eq!(facts.current_approver_name.as_deref(), Some("Manager"));

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
