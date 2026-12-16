//! Native Organization department-override work-rows port for Work
//! Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript
//! `departmentOverrideWork` read (`application/department-decisions.ts`
//! `work()` over the `pending()` / `pendingRequests()` ports, reached
//! through `adapters/department-decisions.ts`):
//!
//! 1. approval branch: the retained Workflow department-approval queue
//!    read executes unchanged on the caller's connection (Company-keyed,
//!    pending department steps of expense/leave/overtime, queue LIMIT),
//!    then each candidate's current instance and steps are re-read under
//!    the same snapshot exactly as the retained `approvalView` does;
//! 2. request branch: the caller supplies the Records-owned pending
//!    department-override requests (the native Records read on its
//!    frozen `employee_requests` projection — that owner plan has no
//!    Organization-reachable PG port, so its typed rows arrive from the
//!    caller, exactly as [`super::department_step_eligible`] receives
//!    the People roster) and this port re-gates state, stage and
//!    Company before presenting them;
//! 3. visibility is the retained per-row `canOverride` filter, never a
//!    list-level gate: only a higher-level active manager in the
//!    assigned approver's reporting chain, independent of the
//!    requester/preparer, holding appointed CEO/HR authority or the
//!    `workflow.people_manager` assignment role inside the
//!    instance/request branch-or-department scope window, may override
//!    a pending department step. Every other candidate is skipped
//!    (deny-to-empty per row), never an error;
//! 4. [`department_override_work_item`] is the byte-exact presentation
//!    mapper of the retained work projection (id/type/title/detail/
//!    href/status/updatedAt/queue/canAct/actionKind/responsibleQueue/
//!    nextAction/relationships). Emitted rows are always `todo`,
//!    actionable, `override` actions with the `approval` relationship.
//!
//! Plan reuse (no SQL is retyped here): the queue, current-instance and
//! steps reads are the landed Workflow wave3 plans
//! `wf_native_department_approval_queue`,
//! `wf_native_approval_instance_current` and
//! `wf_native_approval_steps_approver` resolved through the Workflow
//! planner; the appointed-authority read is the registered Organization
//! plan `org_read_appointed_authority`. Only the `?` placeholder
//! translation and row mapping live here. The assignment-role fact and
//! the People roster are caller-projected owner facts (see the binding
//! contract on [`read_department_override_work_rows`]); the retained
//! TypeScript reads them through the Identity and People owners, whose
//! plans are not Organization-reachable PG ports.
//!
//! Beta/module applicability is a Work Projection job-construction
//! concern: the retained job is pushed unconditionally (no beta skip)
//! and the production module gate currently maps no module to the
//! "Department overrides" label, so the caller decides applicability
//! and this port re-decides neither — unlike the retained
//! `companyBusinessAcceptanceWork` read, the retained override `work()`
//! denied no beta or scoped actor at the owner layer.
use crate::adapters::native_acceptance_read::valid_id;
use crate::adapters::organization_owner_write::{ORG_READ_APPOINTED_AUTHORITY, owner_statement};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Arguments, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Workflow wave3 plan kind for the retained department approval queue.
pub const DEPARTMENT_APPROVAL_QUEUE_KIND: &str =
    erpx_workflow_server::public::workflow_wave3::WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE;
/// Workflow wave3 plan kind for the current approval instance.
pub const APPROVAL_INSTANCE_CURRENT_KIND: &str =
    erpx_workflow_server::public::workflow_wave3::WF_NATIVE_APPROVAL_INSTANCE_CURRENT;
/// Workflow wave3 plan kind for an instance's steps with approver names.
pub const APPROVAL_STEPS_APPROVER_KIND: &str =
    erpx_workflow_server::public::workflow_wave3::WF_NATIVE_APPROVAL_STEPS_APPROVER;
/// The registered Organization appointed-authority plan kind.
pub const APPOINTED_AUTHORITY_KIND: &str = ORG_READ_APPOINTED_AUTHORITY;

/// The actor facts the retained owner read reads, projected by the
/// binding from its authorized work context. `has_people_manager_role`
/// is the Identity assignment-role fact for `assignment_id` (the
/// `workflow.people_manager` role on an active, unrevoked assignment)
/// *without* the branch/department scope window, which this port
/// applies per row from `scope_kind`/`scope_node_id` exactly as the
/// retained role read binds the instance branch/department.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverrideWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub has_people_manager_role: bool,
}

/// One caller-supplied active roster row: the People-owned
/// `staff_people` projection (`user_id`, `person_id`, `level_number`,
/// `manager_person_id`) mapped by the binding. A person with several
/// current engagements yields several rows; resolution below rejects
/// duplicates exactly as the retained `activeStaff` catch does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverridePersonFact {
    pub user_id: String,
    pub person_id: String,
    pub level_number: Option<i64>,
    pub manager_person_id: Option<String>,
}

/// One caller-supplied pending department-override request: the
/// Records-owned pending-request projection mapped by the binding.
/// Only the fields the retained override read consumes are carried.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverrideRequestFact {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub kind: String,
    pub state: String,
    pub requester_user_id: String,
    pub created_by: String,
    pub approval_json: String,
    pub updated_at: i64,
}

/// One typed approval-branch candidate: a queue row plus the
/// current-step and `canOverride` facts the retained `approvalView`
/// computes for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverrideApprovalWorkRow {
    pub kind: String,
    pub id: String,
    pub updated_at: i64,
    pub can_override: bool,
    pub current_ordinal: Option<i64>,
    pub approver_name: Option<String>,
}

/// One typed request-branch candidate: a pending request plus the
/// saved-route current step and its `canOverride` fact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverrideRequestWorkRow {
    pub id: String,
    pub kind: String,
    pub updated_at: i64,
    pub can_override: bool,
    pub current_step: Option<i64>,
    pub assigned_user_id: Option<String>,
}

/// One typed department-override work candidate, in retained order:
/// approval-branch rows (queue order) before request-branch rows
/// (pending order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DepartmentOverrideWorkRow {
    Approval(DepartmentOverrideApprovalWorkRow),
    Request(DepartmentOverrideRequestWorkRow),
}

/// The exact presentation row of the retained work mapper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverrideWorkItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: &'static str,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub action_kind: &'static str,
    pub responsible_queue: String,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_DEPARTMENT_OVERRIDE_WORK_ACTOR_INVALID",
        "Use one bounded Organization department override work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_DEPARTMENT_OVERRIDE_WORK_UNAVAILABLE",
        "The Organization department override work rows are unavailable.",
    )
}

/// Retained `activeStaff` resolution over the caller roster: exactly
/// one active row for the user, or none. Missing and ambiguous users
/// both resolve to no person (the retained catch-to-null).
fn resolve_active<'a>(
    people: &'a [DepartmentOverridePersonFact],
    user_id: &str,
) -> Option<&'a DepartmentOverridePersonFact> {
    let mut rows = people.iter().filter(|person| person.user_id == user_id);
    let first = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    Some(first)
}

/// JavaScript-truthy level number: missing and zero levels are falsy
/// in the retained core and deny the override.
fn level(person: &DepartmentOverridePersonFact) -> Option<i64> {
    person.level_number.filter(|level| *level != 0)
}

/// Retained reporting-chain membership over the caller roster: walk
/// the assigned person's managers (the assigned person themself is not
/// in their own chain), requiring exactly one roster row per manager;
/// a cycle, a missing/ambiguous manager or a chain over the retained
/// depth bound denies instead of throwing.
fn in_reporting_chain(
    people: &[DepartmentOverridePersonFact],
    assigned_person_id: &str,
    reviewer_person_id: &str,
) -> bool {
    let assigned = people
        .iter()
        .find(|person| person.person_id == assigned_person_id);
    let mut seen = vec![assigned_person_id.to_owned()];
    let mut next = assigned.and_then(|person| person.manager_person_id.clone());
    let mut depth = 0usize;
    while let Some(person_id) = next {
        if seen.contains(&person_id) || depth > 100 {
            return false;
        }
        seen.push(person_id.clone());
        let mut matches = people.iter().filter(|person| person.person_id == person_id);
        let Some(manager) = matches.next() else {
            return false;
        };
        if matches.next().is_some() {
            return false;
        }
        if person_id == reviewer_person_id {
            return true;
        }
        depth += 1;
        next = manager.manager_person_id.clone();
    }
    false
}

/// The retained staff-step base checks (assigned/reviewer resolution,
/// strictly higher reviewer level, requester/preparer independence,
/// reporting-chain membership), returning the reviewer person id the
/// appointed/role facts bind. `None` is the retained `false` before
/// the appointed-or-role read.
fn staff_step_base(
    people: &[DepartmentOverridePersonFact],
    actor_user_id: &str,
    assigned_user_id: &str,
    requester_user_id: &str,
    preparer_user_id: Option<&str>,
) -> Option<String> {
    let assigned = resolve_active(people, assigned_user_id)?;
    let reviewer = resolve_active(people, actor_user_id)?;
    let (assigned_level, reviewer_level) = (level(assigned)?, level(reviewer)?);
    if reviewer_level >= assigned_level {
        return None;
    }
    let dependent = [Some(requester_user_id), preparer_user_id]
        .into_iter()
        .flatten()
        .any(|user| {
            people
                .iter()
                .any(|person| person.user_id == user && person.person_id == reviewer.person_id)
        });
    if dependent {
        return None;
    }
    if !in_reporting_chain(people, &assigned.person_id, &reviewer.person_id) {
        return None;
    }
    Some(reviewer.person_id.clone())
}

/// Retained `canOverrideStaffStep` over caller-supplied facts: the
/// base checks plus appointed CEO/HR authority or the assignment role
/// (already window-checked by [`department_override_role_allows`]).
pub fn can_override_staff_step(
    people: &[DepartmentOverridePersonFact],
    actor_user_id: &str,
    assigned_user_id: &str,
    requester_user_id: &str,
    preparer_user_id: Option<&str>,
    appointed: bool,
    role_allows: bool,
) -> bool {
    staff_step_base(
        people,
        actor_user_id,
        assigned_user_id,
        requester_user_id,
        preparer_user_id,
    )
    .is_some()
        && (appointed || role_allows)
}

/// The retained assignment-role scope window: a Holding assignment
/// matches any instance, a branch assignment only its own branch, a
/// department assignment only its own department.
pub fn department_override_role_allows(
    actor: &DepartmentOverrideWorkActor,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> bool {
    if !actor.has_people_manager_role {
        return false;
    }
    match actor.scope_kind.as_str() {
        "holding" => true,
        "branch" => actor.scope_node_id.as_deref() == branch_id && branch_id.is_some(),
        "department" => {
            actor.scope_node_id.as_deref() == department_id && department_id.is_some()
        }
        _ => false,
    }
}

/// Byte-exact Rust port of the retained work-row presentation.
/// Returns `None` for every candidate the retained `work()` skips:
/// a non-overridable approval row, an approval row without a current
/// approver, or a non-overridable request row.
pub fn department_override_work_item(
    row: &DepartmentOverrideWorkRow,
) -> Option<DepartmentOverrideWorkItem> {
    match row {
        DepartmentOverrideWorkRow::Approval(row) => {
            if !row.can_override {
                return None;
            }
            let ordinal = row.current_ordinal?;
            let approver_name = row.approver_name.clone()?;
            let mut chars = row.kind.chars();
            let title = match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            };
            Some(DepartmentOverrideWorkItem {
                id: row.id.clone(),
                kind: row.kind.clone(),
                title: format!("{title} · department override"),
                detail: format!("Current step {}: {approver_name}", ordinal + 1),
                href: format!(
                    "/work/department-approvals/{}/{}",
                    row.kind,
                    encode_component(&row.id)
                ),
                status: "pending",
                updated_at: row.updated_at,
                queue: "todo",
                can_act: true,
                action_kind: "override",
                responsible_queue: approver_name,
                next_action: "Review department override",
                relationships: vec!["approval"],
            })
        }
        DepartmentOverrideWorkRow::Request(row) => {
            if !row.can_override {
                return None;
            }
            let assigned = row
                .assigned_user_id
                .clone()
                .unwrap_or_else(|| "Assigned approver".to_owned());
            Some(DepartmentOverrideWorkItem {
                id: row.id.clone(),
                kind: if row.kind == "purchase" {
                    "purchase_request".to_owned()
                } else {
                    "equipment_request".to_owned()
                },
                title: "Department request override".to_owned(),
                detail: format!(
                    "Current step {}: {assigned}",
                    row.current_step.unwrap_or(0) + 1
                ),
                href: format!(
                    "/work/department-approvals/request/{}",
                    encode_component(&row.id)
                ),
                status: "pending",
                updated_at: row.updated_at,
                queue: "todo",
                can_act: true,
                action_kind: "override",
                responsible_queue: assigned,
                next_action: "Review department override",
                relationships: vec!["approval"],
            })
        }
    }
}

/// JavaScript `encodeURIComponent`: every byte outside the unreserved
/// set is percent-encoded as uppercase hex over the UTF-8 bytes.
fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Convert a registered plan's `?` markers to Postgres `$n` binds, in
/// placeholder order (the same conversion the department-step port
/// uses; neither landed plan carries a literal `?`).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Resolve a Workflow wave3 plan to positional PostgreSQL and its
/// string binds. The SQL text comes from the Workflow planner; only
/// the placeholder translation lives here.
fn workflow_plan_sql(
    kind: &str,
    values: &[Value],
) -> Result<(String, Vec<String>), BusinessError> {
    let statement =
        erpx_workflow_server::public::workflow_wave3::plan(kind, values.to_vec())
            .map_err(|_| unavailable())?;
    let mut binds = Vec::with_capacity(statement.values.len());
    for value in &statement.values {
        binds.push(value.as_str().ok_or_else(unavailable)?.to_owned());
    }
    Ok((numbered(&statement.sql), binds))
}

/// String binds for a resolved plan, in `PgArguments` form.
fn string_args(binds: &[String]) -> Result<sqlx::postgres::PgArguments, BusinessError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for bind in binds {
        args.add(bind.clone()).map_err(|_| unavailable())?;
    }
    Ok(args)
}

async fn workflow_plan_rows(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
    let (sql, binds) =
        workflow_plan_sql(kind, values).map_err(PgTransactionError::Business)?;
    sqlx::query_with(sqlx::AssertSqlSafe(sql), string_args(&binds).map_err(Error::from)?)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| Error::from(unavailable()))
}

/// The retained appointed-authority read over the registered
/// Organization plan `org_read_appointed_authority` (Company, reviewer
/// person, now): an effective CEO/HR seat row.
async fn appointed_authority(
    connection: &mut PgConnection,
    company_id: &str,
    person_id: &str,
    now: i64,
) -> Result<bool, Error> {
    let (sql, bound) = owner_statement(
        ORG_READ_APPOINTED_AUTHORITY,
        &[json!(company_id), json!(person_id), json!(now)],
    )
    .map_err(|_| Error::from(unavailable()))?;
    let mut args = sqlx::postgres::PgArguments::default();
    for value in &bound {
        match value {
            Value::String(text) => args
                .add(text.clone())
                .map_err(|_| Error::from(unavailable()))?,
            Value::Number(number) => args
                .add(number.as_i64().ok_or_else(|| Error::from(unavailable()))?)
                .map_err(|_| Error::from(unavailable()))?,
            _ => return Err(Error::from(unavailable())),
        };
    }
    let row = sqlx::query_with(sqlx::AssertSqlSafe(numbered(&sql)), args)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| Error::from(unavailable()))?;
    Ok(row.is_some())
}

/// Whether the actor may override for one candidate whose base checks
/// already passed: the role window first (pure), then the appointed
/// read — the retained `appointed || role` answer, with the pure read
/// short-circuiting the SQL read.
async fn override_authorized(
    connection: &mut PgConnection,
    actor: &DepartmentOverrideWorkActor,
    reviewer_person_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    now: i64,
) -> Result<bool, Error> {
    if department_override_role_allows(actor, branch_id, department_id) {
        return Ok(true);
    }
    appointed_authority(connection, &actor.company_id, reviewer_person_id, now).await
}

struct InstanceFact {
    id: String,
    state: String,
    current_step: i64,
    branch_id: Option<String>,
    department_id: Option<String>,
    requester_user_id: String,
    assignee_user_id: Option<String>,
}

fn map_instance(row: &sqlx::postgres::PgRow) -> Result<InstanceFact, Error> {
    let err = || Error::from(unavailable());
    Ok(InstanceFact {
        id: row.try_get("id").map_err(|_| err())?,
        state: row.try_get("state").map_err(|_| err())?,
        current_step: row.try_get("current_step").map_err(|_| err())?,
        branch_id: row.try_get("branch_id").map_err(|_| err())?,
        department_id: row.try_get("department_id").map_err(|_| err())?,
        requester_user_id: row.try_get("requester_user_id").map_err(|_| err())?,
        assignee_user_id: row.try_get("assignee_user_id").map_err(|_| err())?,
    })
}

struct StepFact {
    ordinal: i64,
    approver_user_id: String,
    authority: String,
    stage: Option<String>,
    approver_name: String,
}

fn map_step(row: &sqlx::postgres::PgRow) -> Result<StepFact, Error> {
    let err = || Error::from(unavailable());
    Ok(StepFact {
        ordinal: row.try_get("ordinal").map_err(|_| err())?,
        approver_user_id: row.try_get("approver_user_id").map_err(|_| err())?,
        authority: row.try_get("authority").map_err(|_| err())?,
        stage: row.try_get("stage").map_err(|_| err())?,
        approver_name: row.try_get("approver_name").map_err(|_| err())?,
    })
}

/// The saved-route step of one pending request: its index and assigned
/// user when the saved approval parses, names the current step and
/// sits at a department-approval stage; `None` otherwise (the same
/// native predicate the retained override read applies).
fn request_step(approval_json: &str) -> Option<(i64, String)> {
    let approval: Value = serde_json::from_str(approval_json).ok()?;
    let index = approval
        .get("currentStep")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let step = approval
        .get("route")?
        .get("steps")?
        .as_array()?
        .get(index as usize)?;
    if step.get("stage").and_then(Value::as_str) != Some("department_approval") {
        return None;
    }
    let assigned = step.get("userId")?.as_str()?;
    Some((i64::try_from(index).ok()?, assigned.to_owned()))
}

/// Read the typed department-override work candidates for one actor
/// on the caller's connection (the caller owns the Holding
/// transaction; no transaction is opened, locked or committed here),
/// in retained order: approval-branch candidates in queue order, then
/// request-branch candidates in caller-supplied order. Candidates the
/// actor may not override are returned with `can_override: false` for
/// the mapper to skip; map each row through
/// [`department_override_work_item`].
///
/// Binding contract for Work Projection: project the authorized work
/// context onto [`DepartmentOverrideWorkActor`] (`user_id`,
/// `company_id`, `assignment_id` from the current assignment,
/// `scope_kind`/`scope_node_id` from that assignment, and
/// `has_people_manager_role` resolved on this same connection from
/// the Identity assignment-role read for that assignment — active,
/// unrevoked, `workflow.people_manager` — before the scope window),
/// map the People `staff_people` roster onto
/// [`DepartmentOverridePersonFact`] rows, map the Records pending
/// department-override requests (Company-scoped, awaiting approval at
/// a department step) onto [`DepartmentOverrideRequestFact`] rows,
/// and pass the snapshot time as `now` (epoch milliseconds, bound to
/// the appointed-seat validity window). A candidate failing any
/// retained visibility check yields no item, never an error; a failed
/// owner read returns `Unavailable`/persistence so the snapshot
/// degrades this source by its label. Beta/module applicability is
/// decided by the caller before invoking this port (the retained job
/// carries no beta skip, and the owner read denied no beta/scoped
/// actor).
pub async fn read_department_override_work_rows(
    connection: &mut PgConnection,
    actor: &DepartmentOverrideWorkActor,
    people: &[DepartmentOverridePersonFact],
    pending_requests: &[DepartmentOverrideRequestFact],
    now: i64,
) -> Result<Vec<DepartmentOverrideWorkRow>, Error> {
    if !valid_id(&actor.company_id)
        || !valid_id(&actor.user_id)
        || !valid_id(&actor.assignment_id)
        || actor
            .scope_node_id
            .as_deref()
            .is_some_and(|node| !valid_id(node))
    {
        return Err(invalid_actor().into());
    }

    let mut rows = Vec::new();
    let queue = workflow_plan_rows(
        connection,
        DEPARTMENT_APPROVAL_QUEUE_KIND,
        &[json!(actor.company_id)],
    )
    .await?;
    for candidate in &queue {
        let err = || Error::from(unavailable());
        let kind: String = candidate.try_get("kind").map_err(|_| err())?;
        let id: String = candidate.try_get("id").map_err(|_| err())?;
        let updated_at: i64 = candidate.try_get("updated_at").map_err(|_| err())?;
        let instances = workflow_plan_rows(
            connection,
            APPROVAL_INSTANCE_CURRENT_KIND,
            &[json!(kind), json!(id), json!(actor.company_id)],
        )
        .await?;
        let Some(instance) = instances.first().map(map_instance).transpose()? else {
            rows.push(DepartmentOverrideWorkRow::Approval(
                DepartmentOverrideApprovalWorkRow {
                    kind,
                    id,
                    updated_at,
                    can_override: false,
                    current_ordinal: None,
                    approver_name: None,
                },
            ));
            continue;
        };
        let steps = workflow_plan_rows(
            connection,
            APPROVAL_STEPS_APPROVER_KIND,
            &[json!(actor.company_id), json!(instance.id)],
        )
        .await?;
        let current = if instance.state == "pending" {
            steps
                .iter()
                .map(map_step)
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .find(|step| step.ordinal == instance.current_step)
        } else {
            None
        };
        let can_override = match &current {
            Some(step)
                if instance.state == "pending"
                    && (step.stage.as_deref() == Some("department_approval")
                        || step.authority == "department") =>
            {
                match staff_step_base(
                    people,
                    &actor.user_id,
                    &step.approver_user_id,
                    &instance.requester_user_id,
                    instance.assignee_user_id.as_deref(),
                ) {
                    Some(reviewer_person_id) => {
                        override_authorized(
                            connection,
                            actor,
                            &reviewer_person_id,
                            instance.branch_id.as_deref(),
                            instance.department_id.as_deref(),
                            now,
                        )
                        .await?
                    }
                    None => false,
                }
            }
            _ => false,
        };
        rows.push(DepartmentOverrideWorkRow::Approval(
            DepartmentOverrideApprovalWorkRow {
                kind,
                id,
                updated_at,
                can_override,
                current_ordinal: current.as_ref().map(|step| step.ordinal),
                approver_name: current.map(|step| step.approver_name),
            },
        ));
    }

    for fact in pending_requests {
        let step = request_step(&fact.approval_json);
        let can_override = match &step {
            Some((_, assigned))
                if fact.company_id == actor.company_id
                    && fact.state == "awaiting_approval" =>
            {
                match staff_step_base(
                    people,
                    &actor.user_id,
                    assigned,
                    &fact.requester_user_id,
                    Some(fact.created_by.as_str()),
                ) {
                    Some(reviewer_person_id) => {
                        override_authorized(
                            connection,
                            actor,
                            &reviewer_person_id,
                            fact.branch_id.as_deref(),
                            fact.department_id.as_deref(),
                            now,
                        )
                        .await?
                    }
                    None => false,
                }
            }
            _ => false,
        };
        rows.push(DepartmentOverrideWorkRow::Request(
            DepartmentOverrideRequestWorkRow {
                id: fact.id.clone(),
                kind: fact.kind.clone(),
                updated_at: fact.updated_at,
                can_override,
                current_step: step.as_ref().map(|(index, _)| *index),
                assigned_user_id: step.map(|(_, assigned)| assigned),
            },
        ));
    }
    Ok(rows)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;

    const NOW: i64 = 5_000;

    fn actor() -> DepartmentOverrideWorkActor {
        DepartmentOverrideWorkActor {
            user_id: "owner-user".into(),
            company_id: "company".into(),
            assignment_id: "assignment-owner".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
            has_people_manager_role: true,
        }
    }

    fn person(user: &str, id: &str, level: Option<i64>, manager: Option<&str>) -> DepartmentOverridePersonFact {
        DepartmentOverridePersonFact {
            user_id: user.into(),
            person_id: id.into(),
            level_number: level,
            manager_person_id: manager.map(str::to_owned),
        }
    }

    /// Owner (level 1) manages the head (level 3), who manages the
    /// claimant (level 5); the tie peer shares the head's level.
    fn people() -> Vec<DepartmentOverridePersonFact> {
        vec![
            person("owner-user", "p-owner", Some(1), None),
            person("head-user", "p-head", Some(3), Some("p-owner")),
            person("tie-user", "p-tie", Some(3), Some("p-owner")),
            person("claimant-user", "p-claimant", Some(5), Some("p-head")),
            person("outsider-user", "p-outsider", Some(1), None),
        ]
    }

    fn request_fact(kind: &str, approval_json: &str) -> DepartmentOverrideRequestFact {
        DepartmentOverrideRequestFact {
            id: "req-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            kind: kind.into(),
            state: "awaiting_approval".into(),
            requester_user_id: "claimant-user".into(),
            created_by: "claimant-user".into(),
            approval_json: approval_json.into(),
            updated_at: 700,
        }
    }

    fn saved_request(step_user: &str, current_step: usize) -> String {
        json!({
            "route": {"steps": [
                {"stage": "department_approval", "userId": step_user},
                {"stage": "accounts_approval", "userId": "reviewer-user"}
            ]},
            "currentStep": current_step,
            "decisions": []
        })
        .to_string()
    }

    #[test]
    fn presentation_is_exact_for_an_overridable_approval_row() {
        let row = DepartmentOverrideWorkRow::Approval(DepartmentOverrideApprovalWorkRow {
            kind: "expense".into(),
            id: "expense-1".into(),
            updated_at: 900,
            can_override: true,
            current_ordinal: Some(0),
            approver_name: Some("Head Person".into()),
        });
        let item = department_override_work_item(&row).unwrap();
        assert_eq!(item.id, "expense-1");
        assert_eq!(item.kind, "expense");
        assert_eq!(item.title, "Expense · department override");
        assert_eq!(item.detail, "Current step 1: Head Person");
        assert_eq!(item.href, "/work/department-approvals/expense/expense-1");
        assert_eq!(item.status, "pending");
        assert_eq!(item.updated_at, 900);
        assert_eq!(item.queue, "todo");
        assert!(item.can_act);
        assert_eq!(item.action_kind, "override");
        assert_eq!(item.responsible_queue, "Head Person");
        assert_eq!(item.next_action, "Review department override");
        assert_eq!(item.relationships, ["approval"]);
    }

    #[test]
    fn presentation_is_exact_for_purchase_and_equipment_requests() {
        for (kind, expected_type) in [
            ("purchase", "purchase_request"),
            ("equipment", "equipment_request"),
            ("service", "equipment_request"),
        ] {
            let row = DepartmentOverrideWorkRow::Request(DepartmentOverrideRequestWorkRow {
                id: "req-1".into(),
                kind: kind.into(),
                updated_at: 700,
                can_override: true,
                current_step: Some(0),
                assigned_user_id: Some("head-user".into()),
            });
            let item = department_override_work_item(&row).unwrap();
            assert_eq!(item.kind, expected_type, "{kind}");
            assert_eq!(item.title, "Department request override");
            assert_eq!(item.detail, "Current step 1: head-user");
            assert_eq!(item.href, "/work/department-approvals/request/req-1");
            assert_eq!(item.responsible_queue, "head-user");
            assert_eq!(item.queue, "todo");
            assert_eq!(item.action_kind, "override");
            assert_eq!(item.relationships, ["approval"]);
        }
    }

    #[test]
    fn non_overridable_and_current_less_rows_project_no_item() {
        let denied = DepartmentOverrideWorkRow::Approval(DepartmentOverrideApprovalWorkRow {
            kind: "leave".into(),
            id: "leave-1".into(),
            updated_at: 1,
            can_override: false,
            current_ordinal: Some(0),
            approver_name: Some("Head Person".into()),
        });
        assert!(department_override_work_item(&denied).is_none());

        let current_less = DepartmentOverrideWorkRow::Approval(DepartmentOverrideApprovalWorkRow {
            can_override: true,
            current_ordinal: None,
            ..DepartmentOverrideApprovalWorkRow {
                kind: "leave".into(),
                id: "leave-1".into(),
                updated_at: 1,
                can_override: true,
                current_ordinal: None,
                approver_name: None,
            }
        });
        assert!(department_override_work_item(&current_less).is_none());

        let denied_request = DepartmentOverrideWorkRow::Request(DepartmentOverrideRequestWorkRow {
            id: "req-1".into(),
            kind: "purchase".into(),
            updated_at: 1,
            can_override: false,
            current_step: Some(0),
            assigned_user_id: Some("head-user".into()),
        });
        assert!(department_override_work_item(&denied_request).is_none());
    }

    #[test]
    fn hrefs_use_encode_uri_component() {
        assert_eq!(encode_component("a b/c?d=e&f"), "a%20b%2Fc%3Fd%3De%26f");
        assert_eq!(encode_component("AZaz09-_.!~*'()"), "AZaz09-_.!~*'()");
        assert_eq!(encode_component("café"), "caf%C3%A9");
        let row = DepartmentOverrideWorkRow::Request(DepartmentOverrideRequestWorkRow {
            id: "req 1/x".into(),
            kind: "purchase".into(),
            updated_at: 1,
            can_override: true,
            current_step: Some(1),
            assigned_user_id: None,
        });
        let item = department_override_work_item(&row).unwrap();
        assert_eq!(item.href, "/work/department-approvals/request/req%201%2Fx");
        assert_eq!(item.detail, "Current step 2: Assigned approver");
    }

    #[test]
    fn staff_step_core_requires_level_chain_and_independence() {
        let roster = people();
        // Higher manager in the chain: allowed with either authority.
        assert!(can_override_staff_step(
            &roster, "owner-user", "head-user", "claimant-user", None, false, true
        ));
        assert!(can_override_staff_step(
            &roster, "owner-user", "head-user", "claimant-user", None, true, false
        ));
        // Neither authority: denied.
        assert!(!can_override_staff_step(
            &roster, "owner-user", "head-user", "claimant-user", None, false, false
        ));
        // Same level as the assigned approver: denied.
        assert!(!can_override_staff_step(
            &roster, "tie-user", "head-user", "claimant-user", None, true, true
        ));
        // Outside the reporting chain: denied.
        assert!(!can_override_staff_step(
            &roster, "outsider-user", "head-user", "claimant-user", None, true, true
        ));
        // The requester and the preparer can never override.
        assert!(!can_override_staff_step(
            &roster, "owner-user", "head-user", "owner-user", None, true, true
        ));
        assert!(!can_override_staff_step(
            &roster,
            "owner-user",
            "head-user",
            "claimant-user",
            Some("owner-user"),
            true,
            true
        ));
        // Missing assigned/reviewer and zero/missing levels deny.
        assert!(!can_override_staff_step(
            &roster, "owner-user", "ghost-user", "claimant-user", None, true, true
        ));
        let mut level_less = people();
        level_less[1].level_number = Some(0);
        assert!(!can_override_staff_step(
            &level_less, "owner-user", "head-user", "claimant-user", None, true, true
        ));
        level_less[1].level_number = None;
        assert!(!can_override_staff_step(
            &level_less, "owner-user", "head-user", "claimant-user", None, true, true
        ));
        // An ambiguous user (two roster rows) resolves to nobody.
        let mut duplicated = people();
        duplicated.push(person("head-user", "p-head-2", Some(3), Some("p-owner")));
        assert!(!can_override_staff_step(
            &duplicated, "owner-user", "head-user", "claimant-user", None, true, true
        ));
        // A reporting cycle denies instead of looping: the head's
        // chain cycles head -> tie -> head without reaching the owner.
        let cyclic = vec![
            person("owner-user", "p-owner", Some(1), None),
            person("head-user", "p-head", Some(3), Some("p-tie")),
            person("tie-user", "p-tie", Some(3), Some("p-head")),
            person("claimant-user", "p-claimant", Some(5), Some("p-head")),
        ];
        assert!(!can_override_staff_step(
            &cyclic, "owner-user", "head-user", "claimant-user", None, true, true
        ));
    }

    #[test]
    fn role_window_matches_holding_branch_and_department_scopes() {
        let holding = actor();
        assert!(department_override_role_allows(&holding, Some("branch-1"), Some("dept-1")));
        assert!(department_override_role_allows(&holding, None, None));

        let branch = DepartmentOverrideWorkActor {
            scope_kind: "branch".into(),
            scope_node_id: Some("branch-1".into()),
            ..actor()
        };
        assert!(department_override_role_allows(&branch, Some("branch-1"), None));
        assert!(!department_override_role_allows(&branch, Some("branch-2"), None));
        assert!(!department_override_role_allows(&branch, None, Some("dept-1")));

        let department = DepartmentOverrideWorkActor {
            scope_kind: "department".into(),
            scope_node_id: Some("dept-1".into()),
            ..actor()
        };
        assert!(department_override_role_allows(&department, None, Some("dept-1")));
        assert!(!department_override_role_allows(&department, Some("branch-1"), Some("dept-2")));
        assert!(!department_override_role_allows(&department, None, None));

        let scoped = DepartmentOverrideWorkActor {
            has_people_manager_role: false,
            ..actor()
        };
        assert!(!department_override_role_allows(&scoped, Some("branch-1"), Some("dept-1")));
        let unknown = DepartmentOverrideWorkActor {
            scope_kind: "company".into(),
            ..actor()
        };
        assert!(!department_override_role_allows(&unknown, None, None));
    }

    #[test]
    fn request_step_parses_only_department_steps() {
        assert_eq!(
            request_step(&saved_request("head-user", 0)),
            Some((0, "head-user".to_owned()))
        );
        // The accounts step at index 1 is not overridable.
        assert_eq!(request_step(&saved_request("head-user", 1)), None);
        // Missing/malformed saved approvals name no step.
        assert_eq!(request_step("not json"), None);
        assert_eq!(request_step("{}"), None);
        assert_eq!(request_step("[]"), None);
        // A missing currentStep defaults to step 0, as retained.
        let defaulted = json!({"route": {"steps": [{"stage": "department_approval", "userId": "head-user"}]}}).to_string();
        assert_eq!(request_step(&defaulted), Some((0, "head-user".to_owned())));
    }

    #[test]
    fn statements_reuse_the_landed_workflow_and_org_plans() {
        let (queue_sql, queue_binds) =
            workflow_plan_sql(DEPARTMENT_APPROVAL_QUEUE_KIND, &[json!("company")]).unwrap();
        assert!(queue_sql.contains("approval_instances"), "{queue_sql}");
        assert!(queue_sql.contains("stage='department_approval'"), "{queue_sql}");
        assert!(queue_sql.contains("LIMIT 150"), "{queue_sql}");
        assert_eq!(queue_binds, ["company"]);
        assert_eq!(queue_sql.matches('$').count(), 1);
        assert!(!queue_sql.contains('?'));

        let (instance_sql, instance_binds) = workflow_plan_sql(
            APPROVAL_INSTANCE_CURRENT_KIND,
            &[json!("expense"), json!("expense-1"), json!("company")],
        )
        .unwrap();
        assert!(instance_sql.contains("FROM approval_instances"), "{instance_sql}");
        assert_eq!(instance_binds, ["expense", "expense-1", "company"]);

        let (steps_sql, steps_binds) = workflow_plan_sql(
            APPROVAL_STEPS_APPROVER_KIND,
            &[json!("company"), json!("instance-1")],
        )
        .unwrap();
        assert!(steps_sql.contains("approver_name"), "{steps_sql}");
        assert!(steps_sql.contains("COALESCE(p.legal_name,s.approver_user_id)"), "{steps_sql}");
        assert_eq!(steps_binds, ["company", "instance-1"]);

        let (appointed_sql, bound) = owner_statement(
            APPOINTED_AUTHORITY_KIND,
            &[json!("company"), json!("p-owner"), json!(NOW)],
        )
        .unwrap();
        assert_eq!(
            appointed_sql,
            "SELECT 1 FROM authority_seats WHERE company_id=? AND person_id=? AND kind IN ('ceo','hr') AND effective_at<=? LIMIT 1"
        );
        assert_eq!(bound.len(), 3);
        // Arity is fail-closed through the Workflow planner.
        assert!(workflow_plan_sql(DEPARTMENT_APPROVAL_QUEUE_KIND, &[]).is_err());
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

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
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-owner','owner-user','company','Owner Person','TH','active',1,'fixture',0,0),\
             ('p-head','head-user','company','Head Person','TH','active',1,'fixture',0,0),\
             ('p-claimant','claimant-user','company','Claimant Person','TH','active',1,'fixture',0,0),\
             ('p-tie','tie-user','company','Tie Person','TH','active',1,'fixture',0,0),\
             ('p-outsider','outsider-user','company','Outsider Person','TH','active',1,'fixture',0,0);\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,version,created_at,updated_at) VALUES \
             ('instance-1','company','branch-1','dept-1','expense','expense-1','request',1,'claimant-user',NULL,'pending',0,1,100,900),\
             ('instance-2','company','branch-1','dept-1','leave','leave-1','request',1,'claimant-user',NULL,'pending',0,1,100,800),\
             ('instance-foreign','foreign','branch-1','dept-1','expense','expense-foreign','request',1,'claimant-user',NULL,'pending',0,1,100,950);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage) VALUES \
             ('instance-1-0','instance-1',0,'head-user','department','pending','department_approval'),\
             ('instance-2-0','instance-2',0,'head-user','department','pending','department_approval'),\
             ('instance-foreign-0','instance-foreign',0,'head-user','department','pending','department_approval')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn override_work_rows_allow_deny_scope_and_empty_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let roster = people();
            let purchase = request_fact("purchase", &saved_request("head-user", 0));

            // Allow: the Holding owner overrides the head's pending
            // department steps and the purchase request.
            let rows = read_department_override_work_rows(
                &mut transaction,
                &actor(),
                &roster,
                &[purchase.clone()],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(rows.len(), 3);
            let items: Vec<_> = rows
                .iter()
                .filter_map(department_override_work_item)
                .collect();
            assert_eq!(items.len(), 3);
            assert_eq!(items[0].id, "expense-1");
            assert_eq!(items[0].kind, "expense");
            assert_eq!(items[0].title, "Expense · department override");
            assert_eq!(items[0].detail, "Current step 1: Head Person");
            assert_eq!(items[0].responsible_queue, "Head Person");
            assert_eq!(items[0].updated_at, 900);
            assert_eq!(items[1].id, "leave-1");
            assert_eq!(items[1].title, "Leave · department override");
            assert_eq!(items[2].id, "req-1");
            assert_eq!(items[2].kind, "purchase_request");
            assert_eq!(items[2].detail, "Current step 1: head-user");

            // Deny by level: the tie peer cannot override the head.
            let tie = DepartmentOverrideWorkActor {
                user_id: "tie-user".into(),
                assignment_id: "assignment-tie".into(),
                ..actor()
            };
            let rows = read_department_override_work_rows(
                &mut transaction,
                &tie,
                &roster,
                &[purchase.clone()],
                NOW,
            )
            .await
            .unwrap();
            assert!(rows.iter().all(|row| department_override_work_item(row).is_none()));

            // Deny outside the reporting chain.
            let outsider = DepartmentOverrideWorkActor {
                user_id: "outsider-user".into(),
                assignment_id: "assignment-outsider".into(),
                ..actor()
            };
            let rows = read_department_override_work_rows(
                &mut transaction,
                &outsider,
                &roster,
                &[purchase.clone()],
                NOW,
            )
            .await
            .unwrap();
            assert!(rows.iter().all(|row| department_override_work_item(row).is_none()));

            // Scope window: a branch-2 assignment cannot override a
            // branch-1 instance; a branch-1 (or dept-1) one can.
            let wrong_branch = DepartmentOverrideWorkActor {
                scope_kind: "branch".into(),
                scope_node_id: Some("branch-2".into()),
                ..actor()
            };
            let rows = read_department_override_work_rows(
                &mut transaction,
                &wrong_branch,
                &roster,
                &[purchase.clone()],
                NOW,
            )
            .await
            .unwrap();
            assert!(rows.iter().all(|row| department_override_work_item(row).is_none()));

            let right_branch = DepartmentOverrideWorkActor {
                scope_kind: "branch".into(),
                scope_node_id: Some("branch-1".into()),
                ..actor()
            };
            let rows = read_department_override_work_rows(
                &mut transaction,
                &right_branch,
                &roster,
                &[purchase.clone()],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                rows.iter()
                    .filter_map(department_override_work_item)
                    .count(),
                3
            );

            let department = DepartmentOverrideWorkActor {
                scope_kind: "department".into(),
                scope_node_id: Some("dept-1".into()),
                ..actor()
            };
            let rows = read_department_override_work_rows(
                &mut transaction,
                &department,
                &roster,
                &[purchase],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                rows.iter()
                    .filter_map(department_override_work_item)
                    .count(),
                3
            );

            // Appointed authority substitutes for the role: without
            // the people-manager role the owner still overrides once
            // an effective HR seat names them; a future seat does not.
            let role_less = DepartmentOverrideWorkActor {
                has_people_manager_role: false,
                ..actor()
            };
            let rows = read_department_override_work_rows(
                &mut transaction,
                &role_less,
                &roster,
                &[],
                NOW,
            )
            .await
            .unwrap();
            assert!(rows.iter().all(|row| department_override_work_item(row).is_none()));

            sqlx::raw_sql(
                "INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES \
                 ('company','hr','company',1,NULL,'p-owner',999999)",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let rows = read_department_override_work_rows(
                &mut transaction,
                &role_less,
                &roster,
                &[],
                NOW,
            )
            .await
            .unwrap();
            assert!(rows.iter().all(|row| department_override_work_item(row).is_none()));

            sqlx::query("UPDATE authority_seats SET effective_at=0 WHERE company_id='company' AND kind='hr'")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let rows = read_department_override_work_rows(
                &mut transaction,
                &role_less,
                &roster,
                &[],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                rows.iter()
                    .filter_map(department_override_work_item)
                    .count(),
                2
            );

            // Empty Company: the Company-keyed queue yields nothing
            // and caller-supplied foreign requests are gated out.
            let foreign_actor = DepartmentOverrideWorkActor {
                company_id: "foreign".into(),
                ..actor()
            };
            let foreign_request = request_fact("purchase", &saved_request("head-user", 0));
            let rows = read_department_override_work_rows(
                &mut transaction,
                &foreign_actor,
                &roster,
                &[foreign_request],
                NOW,
            )
            .await
            .unwrap();
            // The Company-keyed queue returned only the foreign
            // candidate, and the Company-'company' request fact is
            // gated out for a foreign actor.
            assert_eq!(rows.len(), 2);
            assert!(matches!(
                &rows[0],
                DepartmentOverrideWorkRow::Approval(row) if row.id == "expense-foreign"
            ));
            assert!(matches!(
                &rows[1],
                DepartmentOverrideWorkRow::Request(row) if !row.can_override
            ));

            // Request gates: wrong stage, wrong state, malformed
            // saved approval and a self-assigned step all deny to
            // empty without an error.
            let mut wrong_stage = request_fact("equipment", &saved_request("head-user", 1));
            wrong_stage.id = "req-stage".into();
            let mut wrong_state = request_fact("equipment", &saved_request("head-user", 0));
            wrong_state.id = "req-state".into();
            wrong_state.state = "draft".into();
            let mut malformed = request_fact("equipment", "not json");
            malformed.id = "req-malformed".into();
            let mut self_assigned = request_fact("equipment", &saved_request("owner-user", 0));
            self_assigned.id = "req-self".into();
            let rows = read_department_override_work_rows(
                &mut transaction,
                &actor(),
                &roster,
                &[wrong_stage, wrong_state, malformed, self_assigned],
                NOW,
            )
            .await
            .unwrap();
            let request_rows = &rows[2..];
            assert_eq!(request_rows.len(), 4);
            assert!(request_rows
                .iter()
                .all(|row| department_override_work_item(row).is_none()));

            // A malformed Company fails closed instead of reaching SQL.
            let mut bad = actor();
            bad.company_id = "bad company".into();
            match read_department_override_work_rows(&mut transaction, &bad, &roster, &[], NOW)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(
                        error.code,
                        "ORGANIZATION_DEPARTMENT_OVERRIDE_WORK_ACTOR_INVALID"
                    );
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
