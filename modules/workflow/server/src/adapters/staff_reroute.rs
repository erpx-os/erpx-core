//! Native retained Staff approval reroute (`{record_type}.approval.reroute`)
//! over the command ledger: the owner-local successor of TS
//! `rerouteApproval` for every non-task approval kind (task kind stays
//! with `task.approval.reroute`; the planner refuses it here).
//!
//! Order mirrors TS exactly: beta gate and instance/legal refusals run
//! before the ledger unit, so replay precedes the pending check inside
//! `prepare` (`PgCommandLedger::execute` reads the receipt first).
//! Cross-owner facts (step-block eligibility, the replacement's active
//! staff person/position, the legacy expense route, the expense
//! authority snapshot and the company-authority guard condition) arrive
//! through [`StaffRerouteFactsPort`], bound by composition; the default
//! `()` port fails loud and never fabricates a fact. Staff/role guard
//! conditions stay with [`ApprovalOpenGuardPort`], also composition-bound.
//! Decision/notification identifiers are key-derived
//! (`reroute-{key}` / `notification-{key}-reroute`, the
//! `task.approval.reroute` precedent) instead of TS `identifiers.next()`.
use crate::adapters::approval_open_guards::{
    ApprovalOpenGuardPort, execute_approval_open_guards,
};
use crate::adapters::postgres_commands::{
    CommandOutcome, PgCommandAuthority, PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput,
    WorkflowRequest,
};
use crate::adapters::staff_approval::{
    ApprovalInstance, ApprovalStepInfo, StepBlockFacts, approval_step_block,
};
use crate::adapters::staff_approvals_postgres::{
    REROUTE_DECISION_SQL, REROUTE_FLOW_SQL, REROUTE_INSTANCE_SQL, REROUTE_NOTIFICATION_SQL,
    REROUTE_STEP_SQL, expense_preparer_is, record_revision_sql, staff_beta_approval_exists,
    staff_reroute_instance_full, staff_reroute_steps_full,
};
use crate::application::commands::CommandActor;
use crate::domain::command_json::CommandJson;
use crate::domain::staff_approvals::{
    StaffRerouteFacts, StaffRerouteInput, StaffRerouteInstanceRow, StaffReroutePlan,
    StaffRerouteStepFullRow, StaffRerouteStepRow, plan_staff_reroute,
    rewrite_department_policy_snapshot,
};
use crate::domain::workflow_wave3::{
    WF_NATIVE_COMMAND_ASSERTIONS_3, WF_NATIVE_GUARD_ROUTE_VERSION, WorkflowWave3Statement,
    plan as wave_plan,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, IdentifierSource,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// Facts-resolution future (composition-bound port).
pub type StaffRerouteFactsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<StaffRerouteResolvedFacts, Error>> + Send + 'a>>;

/// Expense authority-snapshot guard captured by composition through the
/// people-payroll owner read on the caller's connection (TS
/// `expenseAuthoritySnapshot`): condition SQL, positional text args and
/// the snapshot text appended as the final arg.
#[derive(Clone, Debug)]
pub struct StaffExpenseSnapshotGuard {
    pub condition: String,
    pub args: Vec<String>,
    pub snapshot: String,
}

/// Every cross-owner fact the reroute planner needs, resolved by
/// composition on the caller's connection. Contract:
///
/// - `step_block` is fully resolved (department eligibility, appointed
///   HR eligibility, expense-pool candidates non-empty, approver and
///   assignee active-staff, eligible role user, principal ids). A port
///   that cannot resolve a deciding branch must fail loud, never
///   substitute `false`.
/// - `selected_person_id`/`selected_position_id` are the replacement's
///   single active-staff person/position. When the department-policy
///   branch applies they MUST be present: the port errors
///   `STAFF_LINK_REQUIRED` itself when the active-staff read is not
///   exactly one row (the executor's `None` fallback uses the
///   zero-row message only as a safety net).
/// - `legacy_authority`/`legacy_snapshot_json` are `Some` only when the
///   TS legacy branch fully applies (pool step, `department_approval`
///   stage, no `spendingPolicy`, a claim, and a route step 0); they win
///   over the department-policy rewrite.
/// - `expense_snapshot` must be `Some` whenever the replacement step
///   carries an approver pool (the executor fails loud otherwise).
/// - `company_authority_condition` is the identity-registry
///   company-authority guard condition for this company.
#[derive(Clone, Debug)]
pub struct StaffRerouteResolvedFacts {
    pub step_block: StepBlockFacts,
    pub company_authority_condition: String,
    pub expense_snapshot: Option<StaffExpenseSnapshotGuard>,
    pub selected_person_id: Option<String>,
    pub selected_position_id: Option<String>,
    pub legacy_authority: Option<String>,
    pub legacy_snapshot_json: Option<String>,
}

pub trait StaffRerouteFactsPort: Send {
    fn resolve<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        instance: &'a ApprovalInstance,
        steps: &'a [StaffRerouteStepFullRow],
        replacement_user_id: &'a str,
    ) -> StaffRerouteFactsFuture<'a>;
}

/// Unbound default: fails loud, never fabricates facts.
impl StaffRerouteFactsPort for () {
    fn resolve<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _instance: &'a ApprovalInstance,
        _steps: &'a [StaffRerouteStepFullRow],
        _replacement_user_id: &'a str,
    ) -> StaffRerouteFactsFuture<'a> {
        Box::pin(async move { Err(unavailable().into()) })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_APPROVAL_REROUTE_UNAVAILABLE",
        "The native Staff approval reroute is unavailable.",
    )
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn route_configuration_required() -> BusinessError {
    conflict(
        "ROUTE_CONFIGURATION_REQUIRED",
        "Configure the request route before rerouting an active step.",
    )
}
fn legal_required() -> BusinessError {
    conflict(
        "LEGAL_OWNER_REQUIRED",
        "Use Legal to replace approvers and review document scope.",
    )
}

/// Map a `approval_step_block` verdict text to the planner's closed
/// `&'static str` set. An unmapped text fails loud, never panics.
pub fn block_reason(text: &str) -> Result<&'static str, BusinessError> {
    Ok(match text {
        "The selected department approver no longer occupies the saved position. Reroute with a reason." => {
            "The selected department approver no longer occupies the saved position. Reroute with a reason."
        }
        "The appointed HR reviewer is unavailable. Reroute with a reason." => {
            "The appointed HR reviewer is unavailable. Reroute with a reason."
        }
        "No eligible independent reviewer remains. Resolve this approval in Administration." => {
            "No eligible independent reviewer remains. Resolve this approval in Administration."
        }
        "The assigned approver is unavailable. An administrator must reroute with a reason." => {
            "The assigned approver is unavailable. An administrator must reroute with a reason."
        }
        "This approval would be a self-approval." => "This approval would be a self-approval.",
        "The assigned approver no longer has the required company or HR authority." => {
            "The assigned approver no longer has the required company or HR authority."
        }
        "The HR decision must be independent of the department decision." => {
            "The HR decision must be independent of the department decision."
        }
        _ => return Err(unavailable()),
    })
}

fn narrow_instance(instance: &ApprovalInstance) -> StaffRerouteInstanceRow {
    StaffRerouteInstanceRow {
        id: instance.id.clone(),
        company_id: instance.company_id.clone(),
        record_type: instance.record_type.clone(),
        record_id: instance.record_id.clone(),
        phase: instance.phase.clone(),
        state: instance.state.clone(),
        current_step: instance.current_step,
        version: instance.version,
    }
}

fn narrow_steps(steps: &[StaffRerouteStepFullRow]) -> Vec<StaffRerouteStepRow> {
    steps
        .iter()
        .map(|step| StaffRerouteStepRow {
            id: step.id.clone(),
            ordinal: step.ordinal,
            approver_user_id: step.approver_user_id.clone(),
            authority: step.authority.clone(),
            approver_pool_json: step.approver_pool_json.clone(),
            stage: step.stage.clone(),
            route_snapshot_json: step.route_snapshot_json.clone(),
        })
        .collect()
}

fn step_info(step: &StaffRerouteStepFullRow) -> ApprovalStepInfo {
    ApprovalStepInfo {
        ordinal: step.ordinal,
        approver_user_id: step.approver_user_id.clone(),
        authority: step.authority.clone(),
        approver_pool_json: step.approver_pool_json.clone(),
        stage: step.stage.clone(),
        route_snapshot_json: step.route_snapshot_json.clone(),
    }
}

/// Pure planning half: assemble [`StaffRerouteFacts`] from the resolved
/// port facts and run the domain planner. Order mirrors TS
/// `rerouteApproval`: expense preparer, department-policy snapshot
/// rewrite, legacy-route override, step-block verdict, then the
/// planner's legal/pending/step/independence/self-approval checks.
pub fn plan_from_resolved(
    input: &StaffRerouteInput,
    instance: &ApprovalInstance,
    steps: &[StaffRerouteStepFullRow],
    expense_preparer_is_replacement: bool,
    resolved: &StaffRerouteResolvedFacts,
) -> Result<StaffReroutePlan, BusinessError> {
    let narrow = narrow_steps(steps);
    let current = narrow
        .iter()
        .find(|step| step.ordinal == instance.current_step)
        .ok_or_else(|| {
            conflict(
                "APPROVAL_STEP_MISSING",
                "The current approval step is missing.",
            )
        })?;
    let approver = &input.approver_user_id;
    let mut facts = StaffRerouteFacts {
        expense_preparer_is_replacement,
        ..StaffRerouteFacts::default()
    };
    let snapshot: Value =
        serde_json::from_str(current.route_snapshot_json.as_deref().unwrap_or("{}"))
            .unwrap_or(Value::Null);
    if current.stage.as_deref() == Some("department_approval")
        && snapshot.get("departmentPolicyVersion").is_some()
    {
        let person = resolved.selected_person_id.as_deref().ok_or_else(|| {
            conflict(
                "STAFF_LINK_REQUIRED",
                "An active employee or contractor engagement and account are required in this company.",
            )
        })?;
        facts.replacement_route_snapshot_json = rewrite_department_policy_snapshot(
            current.route_snapshot_json.as_deref(),
            person,
            resolved.selected_position_id.as_deref(),
        );
    }
    if let Some(authority) = &resolved.legacy_authority {
        facts.replacement_authority = Some(authority.clone());
        facts.replacement_route_snapshot_json = resolved.legacy_snapshot_json.clone();
    }
    let replacement = ApprovalStepInfo {
        ordinal: current.ordinal,
        approver_user_id: approver.clone(),
        authority: facts
            .replacement_authority
            .clone()
            .unwrap_or_else(|| current.authority.clone()),
        approver_pool_json: current
            .approver_pool_json
            .as_ref()
            .map(|_| serde_json::json!([approver.as_str()]).to_string()),
        stage: current.stage.clone(),
        route_snapshot_json: facts
            .replacement_route_snapshot_json
            .clone()
            .or_else(|| current.route_snapshot_json.clone()),
    };
    let all_infos: Vec<ApprovalStepInfo> = steps.iter().map(step_info).collect();
    if let Some(text) = approval_step_block(instance, &replacement, &all_infos, &resolved.step_block)
    {
        facts.replacement_blocked_reason = Some(block_reason(&text)?);
    }
    plan_staff_reroute(input, &narrow_instance(instance), &narrow, &facts)
}

/// One `command_assertions` statement through the native planner,
/// identical to `approval_open_guards::assertion`.
fn assertion(
    key: &str,
    step: String,
    condition: &str,
    args: Vec<Value>,
) -> Result<WorkflowWave3Statement, BusinessError> {
    let mut values = Vec::with_capacity(args.len() + 3);
    values.push(Value::String(key.to_owned()));
    values.push(Value::String(step));
    values.extend(args);
    values.push(Value::String(condition.to_owned()));
    wave_plan(WF_NATIVE_COMMAND_ASSERTIONS_3, values)
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}
fn number(value: i64) -> Value {
    Value::Number(value.into())
}
fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, |text| Value::String(text.to_owned()))
}

struct Prepared {
    plan: StaffReroutePlan,
    instance_version: i64,
    expected_version: i64,
    approver_user_id: String,
    current_step: i64,
    branch_id: Option<String>,
    department_id: Option<String>,
    now: i64,
    company_authority_condition: String,
    expense_snapshot: Option<StaffExpenseSnapshotGuard>,
}

pub struct StaffRerouteEffects<'a, C: Clock, F: StaffRerouteFactsPort, G: ApprovalOpenGuardPort> {
    instance_id: String,
    company: CompanyId,
    input: StaffRerouteInput,
    clock: &'a C,
    facts: &'a mut F,
    guards: &'a G,
    prepared: Option<Prepared>,
}

impl<C: Clock + Sync, F: StaffRerouteFactsPort, G: ApprovalOpenGuardPort> PgOwnerCommandEffects
    for StaffRerouteEffects<'_, C, F, G>
{
    fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _command: &WorkflowRequest,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        async move {
            sqlx::query(
                "SELECT id FROM approval_instances WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(&self.instance_id)
            .bind(self.company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
            sqlx::query(
                "SELECT id FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal FOR UPDATE",
            )
            .bind(&self.instance_id)
            .fetch_all(&mut *connection)
            .await?;
            if let Some(instance) = staff_reroute_instance_full(
                connection,
                &self.instance_id,
                self.company.as_str(),
            )
            .await?
            {
                let kind = if instance.record_type == "task" {
                    "staff_task"
                } else {
                    instance.record_type.as_str()
                };
                sqlx::query(
                    "SELECT record_id FROM flow_routes WHERE company_id=$1 AND kind=$2 AND record_id=$3 FOR UPDATE",
                )
                .bind(self.company.as_str())
                .bind(kind)
                .bind(&instance.record_id)
                .fetch_optional(&mut *connection)
                .await?;
            }
            Ok(())
        }
    }

    fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _actor: &CommandActor,
        _command: &WorkflowRequest,
    ) -> impl Future<Output = Result<WorkflowOutput, Error>> + Send {
        async move {
            let instance = staff_reroute_instance_full(
                connection,
                &self.instance_id,
                self.company.as_str(),
            )
            .await?
            .ok_or_else(route_configuration_required)?;
            let steps = staff_reroute_steps_full(connection, &self.instance_id).await?;
            let expense_preparer = if instance.record_type == "expense" {
                expense_preparer_is(
                    connection,
                    &instance.record_id,
                    &self.input.approver_user_id,
                )
                .await?
            } else {
                false
            };
            let resolved = self
                .facts
                .resolve(
                    connection,
                    &instance,
                    &steps,
                    &self.input.approver_user_id,
                )
                .await?;
            let plan = plan_from_resolved(
                &self.input,
                &instance,
                &steps,
                expense_preparer,
                &resolved,
            )?;
            let result = CommandJson::parse(&plan.result.to_string())?;
            self.prepared = Some(Prepared {
                plan: plan.clone(),
                instance_version: self.input.instance_version,
                expected_version: self.input.expected_version,
                approver_user_id: self.input.approver_user_id.clone(),
                current_step: instance.current_step,
                branch_id: instance.branch_id.clone(),
                department_id: instance.department_id.clone(),
                now: self.clock.now().get(),
                company_authority_condition: resolved.company_authority_condition,
                expense_snapshot: resolved.expense_snapshot,
            });
            Ok(WorkflowOutput {
                version: self.input.expected_version + 1,
                result,
                event_scope: None,
            })
        }
    }

    fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        async move {
            let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
            let plan = &prepared.plan;
            let now = prepared.now;
            let company = self.company.as_str();
            let key = command.key.as_str();
            // G1 company-authority guard (TS authorityGuard).
            execute_approval_open_guards(
                connection,
                &[assertion(
                    key,
                    "company-authority".to_owned(),
                    &prepared.company_authority_condition,
                    vec![
                        text(actor.assignment_id.as_str()),
                        text(company),
                        text("organization.manage"),
                        number(now),
                        number(now),
                    ],
                )?],
            )
            .await?;
            // E1 flow effect.
            sqlx::query(REROUTE_FLOW_SQL)
                .bind(&plan.flow_stage_key)
                .bind(&plan.approver_user_id)
                .bind(&plan.company_id)
                .bind(&plan.flow_kind)
                .bind(&plan.record_id)
                .execute(&mut *connection)
                .await?;
            // G2 expense authority-snapshot guard, pool steps only.
            if plan.approver_pool_json.is_some() {
                let snapshot = prepared.expense_snapshot.as_ref().ok_or_else(unavailable)?;
                let mut args: Vec<Value> =
                    snapshot.args.iter().map(|arg| text(arg)).collect();
                args.push(text(&snapshot.snapshot));
                execute_approval_open_guards(
                    connection,
                    &[assertion(
                        key,
                        "expense-authority-snapshot".to_owned(),
                        &snapshot.condition,
                        args,
                    )?],
                )
                .await?;
            }
            // G3 staff guard + G4 role guard (conditions via port).
            let conditions = self.guards.guard_conditions(connection, company).await?;
            execute_approval_open_guards(
                connection,
                &[assertion(
                    key,
                    format!("staff-{}", plan.approver_user_id),
                    &conditions.staff,
                    vec![
                        text(&plan.approver_user_id),
                        text(company),
                        text(&plan.approver_user_id),
                        text(company),
                        number(now),
                        number(now),
                    ],
                )?],
            )
            .await?;
            if plan.approver_pool_json.is_none()
                && (plan.authority == "hr_admin" || plan.authority == "holding_owner")
            {
                execute_approval_open_guards(
                    connection,
                    &[assertion(
                        key,
                        "approval-authority".to_owned(),
                        &conditions.role,
                        vec![
                            text(&plan.approver_user_id),
                            text(company),
                            text(&plan.authority),
                            number(now),
                            number(now),
                            text(&plan.authority),
                            optional(prepared.branch_id.as_deref()),
                            optional(prepared.department_id.as_deref()),
                        ],
                    )?],
                )
                .await?;
            }
            // G5 route-version guard.
            execute_approval_open_guards(
                connection,
                &[wave_plan(
                    WF_NATIVE_GUARD_ROUTE_VERSION,
                    vec![
                        text(key),
                        text("route-version"),
                        text(&plan.record_type),
                        text(&plan.instance_id),
                        number(plan.instance_version),
                        number(prepared.current_step),
                        text(&plan.record_id),
                        text(company),
                        number(plan.expected_version),
                        text(plan.record_state),
                    ],
                )?],
            )
            .await?;
            // E2 step effect.
            sqlx::query(REROUTE_STEP_SQL)
                .bind(&plan.approver_user_id)
                .bind(&plan.approver_pool_json)
                .bind(&plan.authority)
                .bind(&plan.route_snapshot_json)
                .bind(&plan.step_id)
                .execute(&mut *connection)
                .await?;
            // E3 instance effect.
            sqlx::query(REROUTE_INSTANCE_SQL)
                .bind(now)
                .bind(&plan.instance_id)
                .execute(&mut *connection)
                .await?;
            // E4 decision effect.
            sqlx::query(REROUTE_DECISION_SQL)
                .bind(format!("reroute-{key}"))
                .bind(&plan.instance_id)
                .bind(&plan.step_id)
                .bind(actor.user_id.as_str())
                .bind(&plan.previous_approver_user_id)
                .bind(&plan.approver_user_id)
                .bind(&plan.reason)
                .bind(plan.expected_version)
                .bind(key)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            // E5 record revision.
            if let Some(sql) = record_revision_sql(&plan.record_type) {
                sqlx::query(sql)
                    .bind(now)
                    .bind(&plan.record_id)
                    .execute(&mut *connection)
                    .await?;
            }
            // E6 notification.
            sqlx::query(REROUTE_NOTIFICATION_SQL)
                .bind(format!("notification-{key}-reroute"))
                .bind(&plan.company_id)
                .bind(&plan.approver_user_id)
                .bind(&plan.record_type)
                .bind(&plan.record_id)
                .bind(plan.expected_version + 1)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            Ok(())
        }
    }

    fn retain(
        &mut self,
        connection: &mut PgConnection,
        _actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        async move {
            let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
            let approver: String =
                sqlx::query_scalar("SELECT approver_user_id FROM approval_steps WHERE id=$1")
                    .bind(&prepared.plan.step_id)
                    .fetch_one(&mut *connection)
                    .await?;
            let instance_version: i64 =
                sqlx::query_scalar("SELECT version FROM approval_instances WHERE id=$1")
                    .bind(&prepared.plan.instance_id)
                    .fetch_one(&mut *connection)
                    .await?;
            let decision: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM approval_decisions WHERE command_id=$1 AND action='reroute'",
            )
            .bind(&command.key)
            .fetch_one(&mut *connection)
            .await?;
            let notification: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM staff_notifications WHERE record_type=$1 AND record_id=$2 AND record_version=$3 AND message='Approval rerouted to you'",
            )
            .bind(&prepared.plan.record_type)
            .bind(&prepared.plan.record_id)
            .bind(prepared.expected_version + 1)
            .fetch_one(&mut *connection)
            .await?;
            if approver != prepared.approver_user_id
                || instance_version != prepared.instance_version + 1
                || decision != 1
                || notification != 1
            {
                return Err(unavailable().into());
            }
            Ok(())
        }
    }
}

/// Execute the retained reroute on the caller's open unit: beta gate,
/// full instance read (missing => 409, legal => 409), then the ledger
/// unit (`{record_type}.approval.reroute`, replay before pending).
/// Returns the `{id, instanceId, version}` result value.
#[allow(clippy::too_many_arguments)]
pub async fn execute_staff_reroute<A, C, I, F, G>(
    company: CompanyId,
    connection: &mut PgConnection,
    authority: &mut A,
    clock: &C,
    identifiers: &mut I,
    facts: &mut F,
    guards: &G,
    beta: bool,
    instance_id: &str,
    input: &StaffRerouteInput,
    key: &str,
) -> Result<Value, Error>
where
    A: PgCommandAuthority,
    C: Clock + Sync,
    I: IdentifierSource,
    F: StaffRerouteFactsPort,
    G: ApprovalOpenGuardPort,
{
    if beta && !staff_beta_approval_exists(connection, instance_id, company.as_str()).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Approval not found.",
        )
        .into());
    }
    let instance =
        staff_reroute_instance_full(connection, instance_id, company.as_str()).await?;
    let instance = instance.ok_or_else(route_configuration_required)?;
    if instance.record_type == "legal" {
        return Err(legal_required().into());
    }
    let request = WorkflowRequest {
        key: key.to_owned(),
        operation: format!("{}.approval.reroute", instance.record_type),
        record_id: instance.record_id.clone(),
        input: CommandJson::from_serializable(&serde_json::json!({
            "expectedVersion": input.expected_version,
            "instanceVersion": input.instance_version,
            "approverUserId": input.approver_user_id,
            "reason": input.reason,
        }))?,
    };
    let mut effects = StaffRerouteEffects {
        instance_id: instance_id.to_owned(),
        company: company.clone(),
        input: input.clone(),
        clock,
        facts,
        guards,
        prepared: None,
    };
    let outcome: CommandOutcome = PgCommandLedger::new(
        company,
        connection,
        authority,
        clock,
        identifiers,
    )
    .execute(&request, &mut effects)
    .await?;
    serde_json::from_str::<Value>(outcome.result.as_str())
        .map_err(|_| Error::from(unavailable()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved() -> StaffRerouteResolvedFacts {
        StaffRerouteResolvedFacts {
            step_block: StepBlockFacts {
                approver_active: true,
                assignee_active: true,
                ..StepBlockFacts::default()
            },
            company_authority_condition: "TRUE".into(),
            expense_snapshot: None,
            selected_person_id: Some("person-2".into()),
            selected_position_id: Some("pos-2".into()),
            legacy_authority: None,
            legacy_snapshot_json: None,
        }
    }

    fn instance(record_type: &str) -> ApprovalInstance {
        ApprovalInstance {
            id: "inst-1".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            record_type: record_type.into(),
            record_id: "rec-1".into(),
            phase: "request".into(),
            cycle: 1,
            requester_user_id: "req-1".into(),
            assignee_user_id: None,
            state: "pending".into(),
            current_step: 0,
            blocked_reason: None,
            version: 3,
            created_at: 10,
        }
    }

    fn step(
        ordinal: i64,
        approver: &str,
        authority: &str,
        stage: Option<&str>,
        snapshot: Option<&str>,
    ) -> StaffRerouteStepFullRow {
        StaffRerouteStepFullRow {
            id: format!("step-{ordinal}"),
            ordinal,
            approver_user_id: approver.into(),
            authority: authority.into(),
            approver_pool_json: None,
            stage: stage.map(str::to_owned),
            route_snapshot_json: snapshot.map(str::to_owned),
            state: "pending".into(),
            required_role: None,
        }
    }

    fn input() -> StaffRerouteInput {
        StaffRerouteInput {
            expected_version: 4,
            instance_version: 3,
            approver_user_id: "new-approver".into(),
            reason: "Approver unavailable".into(),
        }
    }

    #[test]
    fn block_reason_maps_every_closed_verdict_and_fails_loud() {
        for text in [
            "The selected department approver no longer occupies the saved position. Reroute with a reason.",
            "The appointed HR reviewer is unavailable. Reroute with a reason.",
            "No eligible independent reviewer remains. Resolve this approval in Administration.",
            "The assigned approver is unavailable. An administrator must reroute with a reason.",
            "This approval would be a self-approval.",
            "The assigned approver no longer has the required company or HR authority.",
            "The HR decision must be independent of the department decision.",
        ] {
            assert_eq!(block_reason(text).unwrap(), text);
        }
        let error = block_reason("something else").unwrap_err();
        assert_eq!(error.code, "STAFF_APPROVAL_REROUTE_UNAVAILABLE");
    }

    #[test]
    fn plan_happy_path_and_record_state_mapping() {
        let steps = vec![step(0, "old-approver", "named", None, None)];
        let plan = plan_from_resolved(&input(), &instance("leave"), &steps, false, &resolved())
            .unwrap();
        assert_eq!(plan.record_state, "pending_approval");
        assert_eq!(plan.result["version"], 5);
        let plan = plan_from_resolved(&input(), &instance("expense"), &steps, false, &resolved())
            .unwrap();
        assert_eq!(plan.record_state, "in_review");
    }

    #[test]
    fn plan_refusals_keep_planner_order_and_codes() {
        let steps = vec![step(0, "old-approver", "named", None, None)];
        let error = plan_from_resolved(&input(), &instance("legal"), &steps, false, &resolved())
            .unwrap_err();
        assert_eq!(error.code, "LEGAL_OWNER_REQUIRED");
        let error = plan_from_resolved(&input(), &instance("task"), &steps, false, &resolved())
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_APPROVAL_REVISION_REQUIRED");
        let error = plan_from_resolved(&input(), &instance("expense"), &steps, true, &resolved())
            .unwrap_err();
        assert_eq!(error.code, "SELF_APPROVAL");
        let mut not_pending = instance("leave");
        not_pending.state = "approved".into();
        let error =
            plan_from_resolved(&input(), &not_pending, &steps, false, &resolved()).unwrap_err();
        assert_eq!(error.code, "APPROVAL_NOT_PENDING");
    }

    #[test]
    fn department_snapshot_rewrite_and_legacy_precedence() {
        let snapshot = "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-1\"}";
        let steps = vec![step(
            0,
            "old-approver",
            "named",
            Some("department_approval"),
            Some(snapshot),
        )];
        let mut eligible = resolved();
        eligible.step_block.department_step_eligible = true;
        let plan = plan_from_resolved(&input(), &instance("leave"), &steps, false, &eligible)
            .unwrap();
        let rewritten: Value =
            serde_json::from_str(plan.route_snapshot_json.as_deref().unwrap()).unwrap();
        assert_eq!(rewritten["selectedPersonId"], "person-2");
        assert_eq!(rewritten["reroutedFromPersonId"], "person-1");
        assert_eq!(rewritten["rerouted"], true);
        let mut legacy = resolved();
        legacy.step_block.department_step_eligible = true;
        legacy.step_block.eligible_role_user = true;
        legacy.legacy_authority = Some("hr_admin".into());
        legacy.legacy_snapshot_json = Some("{\"legacy\":true}".into());
        let plan = plan_from_resolved(&input(), &instance("leave"), &steps, false, &legacy).unwrap();
        assert_eq!(plan.authority, "hr_admin");
        assert_eq!(plan.route_snapshot_json.as_deref(), Some("{\"legacy\":true}"));
        let mut no_person = resolved();
        no_person.selected_person_id = None;
        let error =
            plan_from_resolved(&input(), &instance("leave"), &steps, false, &no_person).unwrap_err();
        assert_eq!(error.code, "STAFF_LINK_REQUIRED");
    }

    #[test]
    fn step_block_verdict_maps_to_approver_ineligible() {
        let steps = vec![step(0, "old-approver", "named", None, None)];
        let mut blocked = resolved();
        blocked.step_block.approver_active = false;
        let error =
            plan_from_resolved(&input(), &instance("leave"), &steps, false, &blocked).unwrap_err();
        assert_eq!(error.code, "APPROVER_INELIGIBLE");
        assert_eq!(
            error.message,
            "The assigned approver is unavailable. An administrator must reroute with a reason."
        );
    }
}

