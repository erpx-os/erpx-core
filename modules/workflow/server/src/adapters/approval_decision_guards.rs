//! Workflow-owned guard/notification staging for approval
//! decisions: exact Rust port of the statement staging inside
//! retained TS `prepareDecision`
//! (`application/approvals.ts:436-523`), mirroring
//! `approval_open_guards` (open path) precedent.
//!
//! Retained staging order (composition executes in this order
//! around the landed `prepare_owner_decision`/`prepare_staff_decision`
//! writes, all in one unit):
//! 1. override only: organization snapshot guard;
//! 2. expense authority snapshot guard (caller pre-rendered);
//! 3. `approval-version` (workflow-local SQL, guard31 seam);
//! 4. override ? `override-authority` : policy/appointed step ?
//!    `appointed-approval-current` : `active-decision-role`;
//! 5. override only: `override-reporting-chain`;
//! 6. `decision-staff` (actor), then override-only
//!    `override-independent` (+ `override-expense-preparer` for
//!    expense), then `decision-assignee` when an assignee exists;
//! 7. role guard (`approval-authority`) for pool-less
//!    hr_admin (non-appointed) / holding_owner steps, approver
//!    rebound to the actor;
//! 8. expense pool steps (non-override): `expense-separation`
//!    (+ `expense-role` when required_role is set).
//!
//! Decision writes themselves stay in the landed ports; this
//! module stages only guards and the requester/next-step
//! notifications (recipients for an expense pool next step are
//! precomputed by the caller, exactly as TS recomputes pool
//! candidates at decide time). Owner condition texts arrive via
//! [`ApprovalDecisionGuardPort`] (fail-loud default); staff/role
//! conditions reuse the open-path port. The workflow-local
//! conditions (approval-version seam, override-independent) are
//! composed from the landed read fragments / assertion-condition
//! contract verbatim.
use crate::adapters::approval_open_guards::ApprovalOpenGuardPort;
use crate::adapters::native_workflow_assertion_conditions::assertion_condition;
use crate::adapters::staff_approval::StaffApprovalStep;
use crate::domain::read_fragments::fragment;
use crate::domain::workflow_wave3::{WorkflowWave3Statement, assertion_statement};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Owner-registry decision guard conditions (binds in retained
/// order documented per field).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalDecisionGuardConditions {
    /// guard32 override-authority: assignment, company, user, branch, department.
    pub override_authority: String,
    /// guard33 policy arm: selectedPersonId, company, user, selector position, selector position.
    pub appointed_policy: String,
    /// guard33 appointed arm: company, appointedPersonId, user.
    pub appointed_hr: String,
    /// guard34 active-decision-role: assignment, role.
    pub active_role: String,
    /// guard35 override-reporting-chain: company, approver, company, company, user.
    pub reporting_chain: String,
    /// guard37 override-expense-preparer: record, company, user, user.
    pub expense_preparer: String,
    /// guard38 expense-separation: record, user, user, instance, ordinal, user.
    pub expense_separation: String,
    /// guard39 expense-role: company, assignment, required_role, now, now, branch, department.
    pub expense_role: String,
    /// Organization snapshot guard condition (org registry):
    /// company ×5, then the snapshot image.
    pub organization_condition: String,
}

/// Owner condition port bound by composition. Defaults fail loud.
pub trait ApprovalDecisionGuardPort: Sync {
    fn decision_conditions<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalDecisionGuardConditions, BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "APPROVAL_DECISION_GUARD_UNAVAILABLE",
                "The approval decision guard conditions are unavailable.",
            )
            .into())
        })
    }

    /// Organization graph snapshot image for the override guard
    /// (org-owned read, fetched at guard-build time like TS).
    fn organization_snapshot<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "APPROVAL_DECISION_GUARD_UNAVAILABLE",
                "The organization snapshot is unavailable.",
            )
            .into())
        })
    }
}

impl ApprovalDecisionGuardPort for () {}

/// The current step's decision facts (landed step shape plus the
/// instance scope fields the guards bind).
#[derive(Clone, Debug)]
pub struct ApprovalDecisionGuardFacts<'a> {
    pub key: &'a str,
    pub company_id: &'a str,
    pub kind: &'a str,
    pub record_id: &'a str,
    pub actor_user_id: &'a str,
    pub actor_assignment_id: &'a str,
    pub actor_role: &'a str,
    pub approve: bool,
    pub is_override: bool,
    pub instance_id: &'a str,
    pub instance_version: i64,
    pub instance_requester_user_id: &'a str,
    pub instance_assignee_user_id: Option<&'a str>,
    pub instance_branch_id: Option<&'a str>,
    pub instance_department_id: Option<&'a str>,
    pub step: &'a StaffApprovalStep,
    /// Persisted current-step row id (guard31/36 binds).
    pub step_id: &'a str,
    /// Current step ordinal (guard31/36/38 binds).
    pub step_ordinal: i64,
    /// Whether the persisted step carries an approver pool
    /// (`approver_pool_json` truthy) — drives the pool arms.
    pub step_pool_present: bool,
    /// Expected record version (notification binds version+1 outward).
    pub record_version: i64,
    pub now: i64,
    /// Caller pre-rendered expense authority snapshot guard
    /// (position 2 in retained order), expense only.
    pub authority_snapshot_guard: Option<WorkflowWave3Statement>,
    /// A next step exists (drives finality + notifications).
    pub has_next: bool,
    /// Next-step notification recipients, precomputed by the
    /// caller (expense pool candidates recomputed there, as TS).
    pub next_recipients: &'a [String],
}

fn input_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("APPROVAL_DECISION_GUARD_INPUT_INVALID", message)
}

fn number(value: i64) -> Value {
    Value::Number(value.into())
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn optional(value: Option<&str>) -> Value {
    match value {
        Some(text) => Value::String(text.to_owned()),
        None => Value::Null,
    }
}

fn assertion(
    key: &str,
    step: &str,
    condition: &str,
    args: Vec<Value>,
) -> Result<WorkflowWave3Statement, BusinessError> {
    assertion_statement(key, step, condition, args)
}

/// Retained `roleGuard` permission mapping.
fn guard_permission(authority: &str) -> &str {
    if authority == "department" || authority == "named" {
        "people_manager"
    } else {
        authority
    }
}

/// guard31 condition (workflow-local): pending instance+step seam
/// composed from the landed read fragments, with the retained
/// approver-union tail (plain variant) or the override tail.
fn approval_version_condition(is_override: bool) -> Result<String, BusinessError> {
    let pending = fragment("pendingInstanceAndStep")
        .ok_or_else(|| input_invalid("The pending instance fragment is unavailable."))?;
    if is_override {
        return Ok(format!("{pending}state='pending' AND approver_user_id<>?)"));
    }
    let select_head = fragment("selectHead")
        .ok_or_else(|| input_invalid("The select head fragment is unavailable."))?;
    let json_each = fragment("jsonEach")
        .ok_or_else(|| input_invalid("The JSON-each fragment is unavailable."))?;
    let pool = json_each.replace("{expr}", "COALESCE(approver_pool_json,'[]')");
    Ok(format!(
        "{pending}? IN ({select_head}approver_user_id UNION {pool}) AND state='pending')"
    ))
}

struct StepSnapshot {
    policy: bool,
    appointed_hr: bool,
    selected_person_id: Option<String>,
    appointed_person_id: Option<String>,
    selector_position_id: Option<String>,
}

fn step_snapshot(step: &StaffApprovalStep) -> Result<StepSnapshot, BusinessError> {
    let empty = StepSnapshot {
        policy: false,
        appointed_hr: false,
        selected_person_id: None,
        appointed_person_id: None,
        selector_position_id: None,
    };
    let Some(text) = step.snapshot_json.as_deref() else {
        return Ok(empty);
    };
    if text.trim().is_empty() {
        return Ok(empty);
    }
    let value: Value = serde_json::from_str(text)
        .map_err(|_| input_invalid("The approval step snapshot is malformed."))?;
    if value.is_null() {
        return Ok(empty);
    }
    let Some(object) = value.as_object() else {
        return Err(input_invalid("The approval step snapshot is malformed."));
    };
    let string_at = |key: &str| -> Result<Option<String>, BusinessError> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.to_owned())),
            Some(_) => Err(input_invalid("The approval step snapshot is malformed.")),
        }
    };
    let selector_position_id = match object.get("selector") {
        None | Some(Value::Null) => None,
        Some(Value::Object(selector)) => match selector.get("positionId") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.to_owned()),
            Some(_) => return Err(input_invalid("The approval step snapshot is malformed.")),
        },
        Some(_) => return Err(input_invalid("The approval step snapshot is malformed.")),
    };
    let appointed_person_id = string_at("appointedPersonId")?;
    Ok(StepSnapshot {
        policy: step.stage.as_deref() == Some("department_approval")
            && object.contains_key("departmentPolicyVersion"),
        appointed_hr: step.stage.as_deref() == Some("hr_approval") && appointed_person_id.is_some(),
        selected_person_id: string_at("selectedPersonId")?,
        appointed_person_id,
        selector_position_id,
    })
}

fn pool_present(facts: &ApprovalDecisionGuardFacts<'_>) -> bool {
    facts.step_pool_present
}

fn pool_text_present(pool_json: Option<&str>) -> bool {
    pool_json.is_some_and(|value| !value.is_empty())
}

fn staff_guard(
    facts: &ApprovalDecisionGuardFacts<'_>,
    condition: &str,
    label: &str,
    user_id: &str,
) -> Result<WorkflowWave3Statement, BusinessError> {
    assertion(
        facts.key,
        label,
        condition,
        vec![
            text(user_id),
            text(facts.company_id),
            text(user_id),
            text(facts.company_id),
            number(facts.now),
            number(facts.now),
        ],
    )
}

/// Retained `roleGuard` binds with the approver rebound (decide
/// time the actor stands in for the step approver).
fn role_guard_binds(
    facts: &ApprovalDecisionGuardFacts<'_>,
    conditions: &str,
    step: &StaffApprovalStep,
) -> Result<WorkflowWave3Statement, BusinessError> {
    assertion(
        facts.key,
        "approval-authority",
        conditions,
        vec![
            text(facts.actor_user_id),
            text(facts.company_id),
            text(guard_permission(&step.authority)),
            number(facts.now),
            number(facts.now),
            text(&step.authority),
            optional(facts.instance_branch_id),
            optional(facts.instance_department_id),
        ],
    )
}

/// Pure planner: decision guards in retained order. The caller
/// supplies the (already rendered) expense authority snapshot
/// guard and both condition sets; no reads, no execution.
pub fn plan_decision_guards(
    facts: &ApprovalDecisionGuardFacts<'_>,
    open_conditions: &crate::adapters::approval_open_guards::ApprovalGuardConditions,
    conditions: &ApprovalDecisionGuardConditions,
    organization_snapshot: Option<&str>,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let step = facts.step;
    let snapshot = step_snapshot(step)?;
    let pool = pool_present(facts);
    let mut statements = Vec::new();
    if facts.is_override {
        let snapshot = organization_snapshot.ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "APPROVAL_DECISION_GUARD_UNAVAILABLE",
                "The organization snapshot is unavailable.",
            )
        })?;
        let mut binds: Vec<Value> = (0..5).map(|_| text(facts.company_id)).collect();
        binds.push(text(snapshot));
        statements.push(assertion(
            facts.key,
            "organization-snapshot",
            &conditions.organization_condition,
            binds,
        )?);
    }
    if let Some(guard) = &facts.authority_snapshot_guard {
        statements.push(guard.clone());
    }
    statements.push(assertion(
        facts.key,
        "approval-version",
        &approval_version_condition(facts.is_override)?,
        vec![
            text(facts.instance_id),
            number(facts.instance_version),
            number(facts.step_ordinal),
            text(facts.step_id),
            text(facts.actor_user_id),
        ],
    )?);
    if facts.is_override {
        statements.push(assertion(
            facts.key,
            "override-authority",
            &conditions.override_authority,
            vec![
                text(facts.actor_assignment_id),
                text(facts.company_id),
                text(facts.actor_user_id),
                optional(facts.instance_branch_id),
                optional(facts.instance_department_id),
            ],
        )?);
    } else if snapshot.policy || snapshot.appointed_hr {
        if snapshot.policy {
            statements.push(assertion(
                facts.key,
                "appointed-approval-current",
                &conditions.appointed_policy,
                vec![
                    optional(snapshot.selected_person_id.as_deref()),
                    text(facts.company_id),
                    text(facts.actor_user_id),
                    optional(snapshot.selector_position_id.as_deref()),
                    optional(snapshot.selector_position_id.as_deref()),
                ],
            )?);
        } else {
            statements.push(assertion(
                facts.key,
                "appointed-approval-current",
                &conditions.appointed_hr,
                vec![
                    text(facts.company_id),
                    optional(snapshot.appointed_person_id.as_deref()),
                    text(facts.actor_user_id),
                ],
            )?);
        }
    } else {
        let role = match &step.required_role {
            Some(required) => required.clone(),
            None if facts.kind == "task" && step.authority == "named" => {
                facts.actor_role.to_owned()
            }
            None => guard_permission(&step.authority).to_owned(),
        };
        statements.push(assertion(
            facts.key,
            "active-decision-role",
            &conditions.active_role,
            vec![text(facts.actor_assignment_id), text(&role)],
        )?);
    }
    if facts.is_override {
        statements.push(assertion(
            facts.key,
            "override-reporting-chain",
            &conditions.reporting_chain,
            vec![
                text(facts.company_id),
                text(&step.user_id),
                text(facts.company_id),
                text(facts.company_id),
                text(facts.actor_user_id),
            ],
        )?);
    }
    statements.push(staff_guard(
        facts,
        &open_conditions.staff,
        "decision-staff",
        facts.actor_user_id,
    )?);
    if facts.is_override {
        let condition = assertion_condition("overrideIndependent")
            .ok_or_else(|| input_invalid("The override-independent condition is unavailable."))?;
        statements.push(assertion(
            facts.key,
            "override-independent",
            condition,
            vec![
                text(facts.actor_user_id),
                text(facts.instance_requester_user_id),
                text(facts.company_id),
                optional(facts.instance_assignee_user_id),
                text(facts.actor_user_id),
                optional(facts.instance_assignee_user_id),
                text(facts.company_id),
                text(facts.instance_id),
                number(facts.step_ordinal),
                text(facts.actor_user_id),
                text(facts.company_id),
            ],
        )?);
        if facts.kind == "expense" {
            statements.push(assertion(
                facts.key,
                "override-expense-preparer",
                &conditions.expense_preparer,
                vec![
                    text(facts.record_id),
                    text(facts.company_id),
                    text(facts.actor_user_id),
                    text(facts.actor_user_id),
                ],
            )?);
        }
    }
    if let Some(assignee) = facts
        .instance_assignee_user_id
        .filter(|assignee| !assignee.is_empty())
    {
        statements.push(staff_guard(
            facts,
            &open_conditions.staff,
            "decision-assignee",
            assignee,
        )?);
    }
    if !pool
        && ((step.authority == "hr_admin" && !snapshot.appointed_hr)
            || step.authority == "holding_owner")
    {
        statements.push(role_guard_binds(facts, &open_conditions.role, step)?);
    }
    if facts.kind == "expense" && pool && !facts.is_override {
        statements.push(assertion(
            facts.key,
            "expense-separation",
            &conditions.expense_separation,
            vec![
                text(facts.record_id),
                text(facts.actor_user_id),
                text(facts.actor_user_id),
                text(facts.instance_id),
                number(facts.step_ordinal),
                text(facts.actor_user_id),
            ],
        )?);
        if let Some(required) = &step.required_role {
            statements.push(assertion(
                facts.key,
                "expense-role",
                &conditions.expense_role,
                vec![
                    text(facts.company_id),
                    text(facts.actor_assignment_id),
                    text(required),
                    number(facts.now),
                    number(facts.now),
                    optional(facts.instance_branch_id),
                    optional(facts.instance_department_id),
                ],
            )?);
        }
    }
    Ok(statements)
}

/// Fetch conditions (+ organization snapshot on override) through
/// the bound ports and plan the decision guards.
pub async fn stage_decision_guards<P: ApprovalOpenGuardPort, D: ApprovalDecisionGuardPort>(
    connection: &mut PgConnection,
    open_port: &P,
    decision_port: &D,
    facts: &ApprovalDecisionGuardFacts<'_>,
) -> TxResult<Vec<WorkflowWave3Statement>> {
    let unavailable = || {
        BusinessError::new(
            FailureKind::Unavailable,
            "APPROVAL_DECISION_GUARD_UNAVAILABLE",
            "The approval decision guard conditions are unavailable.",
        )
    };
    let current_instance: Option<(
        String,
        i64,
        i64,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT state,current_step,version,requester_user_id,assignee_user_id,\
         branch_id,department_id FROM approval_instances WHERE id=$1 AND company_id=$2",
    )
    .bind(facts.instance_id)
    .bind(facts.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let current_step: Option<(
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    )> = sqlx::query_as(
        "SELECT approver_user_id,authority,approver_pool_json,required_role,stage,\
             route_snapshot_json,state FROM approval_steps WHERE id=$1 AND instance_id=$2",
    )
    .bind(facts.step_id)
    .bind(facts.instance_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let (Some(instance), Some(step_row)) = (current_instance, current_step) else {
        return Err(PgTransactionError::Business(
            crate::adapters::approval_open_guards::guard_denied(),
        ));
    };
    if instance.0 != "pending"
        || step_row.6 != "pending"
        || instance.2 != facts.instance_version
        || instance.1 != facts.step_ordinal
    {
        return Err(PgTransactionError::Business(
            crate::adapters::approval_open_guards::guard_denied(),
        ));
    }
    let current_step = StaffApprovalStep {
        user_id: step_row.0,
        authority: step_row.1,
        candidate_user_ids: step_row
            .2
            .as_deref()
            .and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
            .unwrap_or_default(),
        required_role: step_row.3,
        stage: step_row.4,
        snapshot_json: step_row.5.clone(),
    };
    let refreshed = ApprovalDecisionGuardFacts {
        key: facts.key,
        company_id: facts.company_id,
        kind: facts.kind,
        record_id: facts.record_id,
        actor_user_id: facts.actor_user_id,
        actor_assignment_id: facts.actor_assignment_id,
        actor_role: facts.actor_role,
        approve: facts.approve,
        is_override: facts.is_override,
        instance_id: facts.instance_id,
        instance_version: facts.instance_version,
        instance_requester_user_id: &instance.3,
        instance_assignee_user_id: instance.4.as_deref(),
        instance_branch_id: instance.5.as_deref(),
        instance_department_id: instance.6.as_deref(),
        step: &current_step,
        step_id: facts.step_id,
        step_ordinal: facts.step_ordinal,
        step_pool_present: pool_text_present(step_row.2.as_deref()),
        record_version: facts.record_version,
        now: facts.now,
        authority_snapshot_guard: facts.authority_snapshot_guard.clone(),
        has_next: facts.has_next,
        next_recipients: facts.next_recipients,
    };
    let open_conditions = open_port
        .guard_conditions(connection, facts.company_id)
        .await?;
    let conditions = decision_port
        .decision_conditions(connection, facts.company_id)
        .await?;
    let organization_snapshot = if facts.is_override {
        Some(
            decision_port
                .organization_snapshot(connection, facts.company_id)
                .await?,
        )
    } else {
        None
    };
    Ok(plan_decision_guards(
        &refreshed,
        &open_conditions,
        &conditions,
        organization_snapshot.as_deref(),
    )?)
}

/// Stage (fetch conditions + plan) and execute decision guards
/// in one call, with the retained denial taxonomy
/// (`WORK_CONTEXT_CHANGED` on any staged denial).
pub async fn stage_and_execute_decision_guards<
    P: crate::adapters::approval_open_guards::ApprovalOpenGuardPort,
    D: ApprovalDecisionGuardPort,
>(
    connection: &mut PgConnection,
    open_port: &P,
    decision_port: &D,
    facts: &ApprovalDecisionGuardFacts<'_>,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let statements = stage_decision_guards(connection, open_port, decision_port, facts)
        .await
        .map_err(crate::adapters::approval_open_guards::map_guard_error)?;
    crate::adapters::approval_open_guards::execute_approval_open_guards(connection, &statements)
        .await?;
    Ok(statements)
}

/// Decision notifications in retained order: requester outcome
/// first (approve+final / approve+pending / reject), then the
/// precomputed next-step recipients when advancing. Ids are
/// caller-supplied and must align `[requester, ...next]`.
pub fn plan_decision_notifications(
    facts: &ApprovalDecisionGuardFacts<'_>,
    notification_ids: &[String],
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let is_final = !facts.approve || !facts.has_next;
    let requester_message = if !facts.approve {
        "Rejected: correction required"
    } else if is_final {
        "Approval complete"
    } else {
        "Step approved; awaiting the next decision"
    };
    let advancing = facts.approve && facts.has_next;
    let expected = 1 + if advancing {
        facts.next_recipients.len()
    } else {
        0
    };
    if notification_ids.len() != expected {
        return Err(input_invalid(
            "Notification identifiers must align with the requester and next-step recipients.",
        ));
    }
    let mut recipients: Vec<(&str, &str)> =
        vec![(facts.instance_requester_user_id, requester_message)];
    if advancing {
        for recipient in facts.next_recipients {
            recipients.push((recipient.as_str(), "Approval needs your decision"));
        }
    }
    Ok(recipients
        .into_iter()
        .zip(notification_ids)
        .map(|((user_id, message), id)| WorkflowWave3Statement {
            sql: "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
            values: vec![
                text(id),
                text(facts.company_id),
                text(user_id),
                text(facts.kind),
                text(facts.record_id),
                number(facts.record_version + 1),
                text(message),
                number(facts.now),
            ],
        })
        .collect())
}

/// Execute planned decision notifications on the caller's
/// connection in retained order (requester outcome first, then
/// next-step recipients), reusing the open-path statement
/// executor shape. An empty slice is a no-op.
pub async fn execute_decision_notifications(
    connection: &mut PgConnection,
    statements: &[WorkflowWave3Statement],
) -> TxResult<()> {
    crate::adapters::approval_open_guards::execute_approval_open_statements(connection, statements)
        .await
}

/// Plan decision notifications (alignment-checked) and execute
/// them on the caller's connection in one call, returning the
/// planned statements. A denied persistence failure surfaces
/// through the retained guard taxonomy.
pub async fn plan_and_execute_decision_notifications(
    connection: &mut PgConnection,
    facts: &ApprovalDecisionGuardFacts<'_>,
    notification_ids: &[String],
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let statements = plan_decision_notifications(facts, notification_ids)?;
    execute_decision_notifications(connection, &statements)
        .await
        .map_err(crate::adapters::approval_open_guards::map_guard_error)?;
    Ok(statements)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::approval_open_guards::ApprovalGuardConditions as OpenConditions;

    fn open_conditions() -> OpenConditions {
        OpenConditions {
            staff: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=? AND company_id=?) AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL".into(),
            role: "?::text IS NOT NULL AND ?::text IS NOT NULL AND ? IN ('people_manager','hr_admin','holding_owner') AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL AND ?::text IS NOT NULL AND (?::text IS NULL OR TRUE) AND (?::text IS NULL OR TRUE)".into(),
            appointed: Some(
                "?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL".into(),
            ),
        }
    }

    fn decision_conditions() -> ApprovalDecisionGuardConditions {
        let texts = |n: usize| vec!["?::text IS NOT NULL"; n].join(" AND ");
        ApprovalDecisionGuardConditions {
            override_authority: texts(5),
            appointed_policy: texts(5),
            appointed_hr: texts(3),
            active_role: "?::text IS NOT NULL AND ?::text IS NOT NULL".into(),
            reporting_chain: texts(5),
            expense_preparer: texts(4),
            expense_separation: format!(
                "{} AND ?::bigint IS NOT NULL AND ?::text IS NOT NULL",
                texts(4)
            ),
            expense_role: "?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL AND (?::text IS NULL OR TRUE) AND (?::text IS NULL OR TRUE)".to_string(),
            organization_condition: texts(6),
        }
    }

    fn step(authority: &str, approver: &str, snapshot: Option<&str>) -> StaffApprovalStep {
        StaffApprovalStep {
            user_id: approver.into(),
            authority: authority.into(),
            candidate_user_ids: vec![approver.into()],
            required_role: None,
            stage: None,
            snapshot_json: snapshot.map(str::to_owned),
        }
    }

    fn facts<'a>(
        step: &'a StaffApprovalStep,
        is_override: bool,
        kind: &'a str,
    ) -> ApprovalDecisionGuardFacts<'a> {
        ApprovalDecisionGuardFacts {
            key: "key-1",
            company_id: "company",
            kind,
            record_id: "rec-1",
            actor_user_id: "actor-1",
            actor_assignment_id: "assign-1",
            actor_role: "manager",
            approve: true,
            is_override,
            instance_id: "inst-1",
            instance_version: 3,
            instance_requester_user_id: "requester-1",
            instance_assignee_user_id: Some("assignee-1"),
            instance_branch_id: None,
            instance_department_id: None,
            step,
            step_id: "inst-1-0",
            step_ordinal: 0,
            step_pool_present: false,
            record_version: 3,
            now: 100,
            authority_snapshot_guard: None,
            has_next: false,
            next_recipients: &[],
        }
    }

    fn labels(statements: &[WorkflowWave3Statement]) -> Vec<&str> {
        statements
            .iter()
            .map(|s| s.values[1].as_str().unwrap())
            .collect()
    }

    #[test]
    fn plain_decide_stages_version_active_role_and_staff() {
        let step = step("department", "alice", None);
        let statements = plan_decision_guards(
            &facts(&step, false, "expense"),
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap();
        assert_eq!(
            labels(&statements),
            [
                "approval-version",
                "active-decision-role",
                "decision-staff",
                "decision-assignee",
            ]
        );
        // named/department authority maps to people_manager in guard34.
        assert_eq!(
            statements[1].values[3],
            Value::String("people_manager".into())
        );
        // approval-version binds: instance, version, ordinal, step id, actor.
        assert_eq!(statements[0].values[2], Value::String("inst-1".into()));
        assert_eq!(statements[0].values[3], number(3));
        assert!(statements[0].sql.contains("approver_user_id UNION"));
    }

    #[test]
    fn override_decide_stages_org_and_override_chain_skipping_pool_checks() {
        let mut step = step("hr_admin", "alice", None);
        step.candidate_user_ids = vec!["alice".into(), "bob".into()];
        let mut guard_facts = facts(&step, true, "expense");
        guard_facts.step_pool_present = true;
        let statements = plan_decision_guards(
            &guard_facts,
            &open_conditions(),
            &decision_conditions(),
            Some("{\"org\":1}"),
        )
        .unwrap();
        assert_eq!(
            labels(&statements),
            [
                "organization-snapshot",
                "approval-version",
                "override-authority",
                "override-reporting-chain",
                "decision-staff",
                "override-independent",
                "override-expense-preparer",
                "decision-assignee",
            ]
        );
        // Pool present + override: no expense-separation/expense-role,
        // and the approval-version condition takes the override tail.
        assert!(statements[1].sql.contains("approver_user_id<>?"));
    }

    #[test]
    fn policy_step_uses_appointed_arm_and_pool_expense_guards() {
        let mut step = step(
            "department",
            "alice",
            Some(
                "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":{\"positionId\":\"pos-1\"}}",
            ),
        );
        step.stage = Some("department_approval".into());
        step.candidate_user_ids = vec!["alice".into(), "bob".into()];
        step.required_role = Some("people_manager".into());
        let mut guard_facts = facts(&step, false, "expense");
        guard_facts.step_pool_present = true;
        let statements = plan_decision_guards(
            &guard_facts,
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap();
        let labels = labels(&statements);
        assert!(labels.contains(&"appointed-approval-current"));
        assert!(labels.contains(&"expense-separation"));
        assert!(labels.contains(&"expense-role"));
        assert!(!labels.contains(&"active-decision-role"));
        let appointed = statements
            .iter()
            .find(|s| s.values[1] == "appointed-approval-current")
            .unwrap();
        assert_eq!(appointed.values[2], Value::String("person-9".into()));
        assert_eq!(appointed.values[5], Value::String("pos-1".into()));
        assert_eq!(appointed.values[6], Value::String("pos-1".into()));
    }

    #[test]
    fn decision_notifications_messages_and_alignment() {
        let step = step("named", "alice", None);
        let mut f = facts(&step, false, "expense");
        f.has_next = true;
        f.next_recipients = &[];
        let statements = plan_decision_notifications(&f, &["n-1".into()]).unwrap();
        assert_eq!(statements.len(), 1);
        assert_eq!(
            statements[0].values[6],
            Value::String("Step approved; awaiting the next decision".into())
        );
        assert_eq!(statements[0].values[5], number(4));
        f.approve = false;
        let statements = plan_decision_notifications(&f, &["n-1".into()]).unwrap();
        assert_eq!(
            statements[0].values[6],
            Value::String("Rejected: correction required".into())
        );
        let error = plan_decision_notifications(&f, &[]).unwrap_err();
        assert_eq!(error.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID");
    }

    #[test]
    fn advancing_notifications_order_messages_and_alignment() {
        let step = step("named", "alice", None);
        let mut f = facts(&step, false, "expense");
        f.has_next = true;
        let recipients = vec!["bob".to_string(), "carol".to_string()];
        f.next_recipients = &recipients;
        let statements =
            plan_decision_notifications(&f, &["n-1".into(), "n-2".into(), "n-3".into()]).unwrap();
        assert_eq!(statements.len(), 3);
        // Retained order: requester outcome, then next recipients.
        let users: Vec<&str> = statements
            .iter()
            .map(|s| s.values[2].as_str().unwrap())
            .collect();
        assert_eq!(users, ["requester-1", "bob", "carol"]);
        let ids: Vec<&str> = statements
            .iter()
            .map(|s| s.values[0].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["n-1", "n-2", "n-3"]);
        assert_eq!(
            statements[0].values[6],
            Value::String("Step approved; awaiting the next decision".into())
        );
        for next in &statements[1..] {
            assert_eq!(
                next.values[6],
                Value::String("Approval needs your decision".into())
            );
            assert_eq!(next.values[5], number(4));
        }
        // Too few or too many ids refuse.
        for bad in [
            vec!["n-1".into(), "n-2".into()],
            vec!["n-1".into(), "n-2".into(), "n-3".into(), "n-4".into()],
        ] {
            let error = plan_decision_notifications(&f, &bad).unwrap_err();
            assert_eq!(error.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID");
        }
    }

    #[test]
    fn final_and_reject_notifications_ignore_next_recipients() {
        let step = step("named", "alice", None);
        let mut f = facts(&step, false, "expense");
        let recipients = vec!["bob".to_string()];
        f.next_recipients = &recipients;
        // Final approval: requester only, next ignored.
        let statements = plan_decision_notifications(&f, &["n-1".into()]).unwrap();
        assert_eq!(statements.len(), 1);
        assert_eq!(
            statements[0].values[6],
            Value::String("Approval complete".into())
        );
        // Reject with a next step present: still requester only.
        f.approve = false;
        f.has_next = true;
        let statements = plan_decision_notifications(&f, &["n-1".into()]).unwrap();
        assert_eq!(statements.len(), 1);
        assert_eq!(statements[0].values[2], Value::String("requester-1".into()));
        assert_eq!(
            statements[0].values[6],
            Value::String("Rejected: correction required".into())
        );
        let error = plan_decision_notifications(&f, &["n-1".into(), "n-2".into()]).unwrap_err();
        assert_eq!(error.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID");
    }

    #[test]
    fn pool_less_hr_and_holding_owner_stage_actor_rebound_role_guard() {
        for authority in ["hr_admin", "holding_owner"] {
            let step = step(authority, "alice", None);
            let statements = plan_decision_guards(
                &facts(&step, false, "leave"),
                &open_conditions(),
                &decision_conditions(),
                None,
            )
            .unwrap();
            assert_eq!(
                labels(&statements),
                [
                    "approval-version",
                    "active-decision-role",
                    "decision-staff",
                    "decision-assignee",
                    "approval-authority",
                ]
            );
            let role_guard = statements.last().unwrap();
            assert_eq!(role_guard.values[2], Value::String("actor-1".into()));
            assert_eq!(role_guard.values[4], Value::String(authority.into()));
            assert_eq!(role_guard.values[7], Value::String(authority.into()));
        }
    }

    #[test]
    fn appointed_hr_step_uses_appointed_arm_without_role_guard() {
        let mut step = step(
            "hr_admin",
            "alice",
            Some("{\"appointedPersonId\":\"person-7\"}"),
        );
        step.stage = Some("hr_approval".into());
        let statements = plan_decision_guards(
            &facts(&step, false, "leave"),
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap();
        assert_eq!(
            labels(&statements),
            [
                "approval-version",
                "appointed-approval-current",
                "decision-staff",
                "decision-assignee",
            ]
        );
        let appointed = statements
            .iter()
            .find(|s| s.values[1] == "appointed-approval-current")
            .unwrap();
        assert_eq!(appointed.values[2], Value::String("company".into()));
        assert_eq!(appointed.values[3], Value::String("person-7".into()));
        assert_eq!(appointed.values[4], Value::String("actor-1".into()));
    }

    #[test]
    fn retained_empty_snapshots_stage_plain_decision() {
        for snapshot in [
            None,
            Some(""),
            Some("{}"),
            Some("null"),
            Some("{\"spendingPolicy\":1}"),
        ] {
            let step = step("department", "alice", snapshot);
            let statements = plan_decision_guards(
                &facts(&step, false, "expense"),
                &open_conditions(),
                &decision_conditions(),
                None,
            )
            .unwrap();
            assert!(labels(&statements).contains(&"active-decision-role"));
            assert!(!labels(&statements).contains(&"appointed-approval-current"));
        }
    }

    #[test]
    fn malformed_snapshots_fail_closed() {
        for snapshot in ["not-json", "{", "[1,2]", "\"pos\"", "123", "true"] {
            let step = step("department", "alice", Some(snapshot));
            let error = plan_decision_guards(
                &facts(&step, false, "expense"),
                &open_conditions(),
                &decision_conditions(),
                None,
            )
            .unwrap_err();
            assert_eq!(
                error.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID",
                "{snapshot}"
            );
        }
    }

    #[test]
    fn malformed_snapshot_fields_fail_closed() {
        for snapshot in [
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":\"pos-1\"}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":7}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":{\"positionId\":7}}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":7}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":{}}",
        ] {
            let mut step = step("department", "alice", Some(snapshot));
            step.stage = Some("department_approval".into());
            let error = plan_decision_guards(
                &facts(&step, false, "expense"),
                &open_conditions(),
                &decision_conditions(),
                None,
            )
            .unwrap_err();
            assert_eq!(
                error.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID",
                "{snapshot}"
            );
        }
        let mut step = step("hr_admin", "alice", Some("{\"appointedPersonId\":7}"));
        step.stage = Some("hr_approval".into());
        let error = plan_decision_guards(
            &facts(&step, false, "leave"),
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID");
    }

    #[test]
    fn absent_or_null_units_keep_their_retained_arms() {
        for snapshot in [
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":null,\"selector\":null}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\"}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":null}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":{}}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":{\"positionId\":null}}",
            "{\"departmentPolicyVersion\":2,\"selectedPersonId\":\"person-9\",\"selector\":{\"kind\":\"person\",\"personId\":\"person-9\"}}",
        ] {
            let mut step = step("department", "alice", Some(snapshot));
            step.stage = Some("department_approval".into());
            let statements = plan_decision_guards(
                &facts(&step, false, "expense"),
                &open_conditions(),
                &decision_conditions(),
                None,
            )
            .unwrap();
            let appointed = statements
                .iter()
                .find(|s| s.values[1] == "appointed-approval-current")
                .unwrap();
            assert_eq!(appointed.values[5], Value::Null, "{snapshot}");
            assert_eq!(appointed.values[6], Value::Null, "{snapshot}");
        }
        let mut step = step("hr_admin", "alice", Some("{\"appointedPersonId\":null}"));
        step.stage = Some("hr_approval".into());
        let statements = plan_decision_guards(
            &facts(&step, false, "leave"),
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap();
        assert!(labels(&statements).contains(&"active-decision-role"));
        assert!(labels(&statements).contains(&"approval-authority"));
        assert!(!labels(&statements).contains(&"appointed-approval-current"));
    }

    #[test]
    fn current_pool_text_reevaluates_expense_arms() {
        assert!(pool_text_present(Some("[]")));
        assert!(!pool_text_present(Some("")));
        assert!(!pool_text_present(None));
        let step = step("hr_admin", "alice", None);
        let mut pooled_facts = facts(&step, false, "expense");
        pooled_facts.step_pool_present = pool_text_present(Some("[]"));
        let statements = plan_decision_guards(
            &pooled_facts,
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap();
        assert!(labels(&statements).contains(&"expense-separation"));
        assert!(!labels(&statements).contains(&"approval-authority"));
        let mut bare_facts = facts(&step, false, "expense");
        bare_facts.step_pool_present = pool_text_present(Some(""));
        let statements = plan_decision_guards(
            &bare_facts,
            &open_conditions(),
            &decision_conditions(),
            None,
        )
        .unwrap();
        assert!(labels(&statements).contains(&"approval-authority"));
        assert!(!labels(&statements).contains(&"expense-separation"));
    }
}
