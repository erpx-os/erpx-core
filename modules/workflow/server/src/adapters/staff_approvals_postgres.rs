//! PostgreSQL reads and reroute effects for the browser `/approvals` path.
//!
//! The queue SELECT is the TS-identical statement behind
//! `wf_native_work_ui_approval_queue` (`workflow_wave3.rs` registers the
//! `?`-placeholder form for the TS bridge; `$n` here is the same statement
//! for sqlx): all `approval_instances` columns plus the current step's
//! approver, company-scoped, beta tenants expense-only, oldest first,
//! `LIMIT 250`, `pending`/`blocked` only. No dedup, kind filter or size
//! rejection is added: TS performs none.
//!
use crate::adapters::staff_approval::ApprovalInstance;
use crate::domain::staff_approvals::{
    StaffApprovalQueueRow, StaffRerouteInstanceRow, StaffReroutePlan, StaffRerouteStepFullRow,
    StaffRerouteStepRow,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub const STAFF_QUEUE_SQL: &str = "SELECT a.id,a.company_id,a.branch_id,a.department_id,\
 a.record_type,a.record_id,a.phase,a.cycle,a.requester_user_id,a.assignee_user_id,a.state,\
 a.current_step,a.blocked_reason,a.version,a.created_at,a.updated_at,a.insertion_order,\
 s.approver_user_id FROM approval_instances a \
 LEFT JOIN approval_steps s ON s.instance_id=a.id AND s.ordinal=a.current_step \
 WHERE a.company_id=$1 AND ($2=0 OR a.record_type='expense') \
 AND a.state IN ('pending','blocked') ORDER BY a.created_at LIMIT 250";

/// One queue read on the caller's open unit. `beta_expense_only` binds the
/// TS `actor.beta ? 1 : 0` argument verbatim.
pub async fn staff_approval_queue_rows(
    connection: &mut PgConnection,
    company_id: &str,
    beta_expense_only: bool,
) -> Result<Vec<StaffApprovalQueueRow>, Error> {
    let rows = sqlx::query(STAFF_QUEUE_SQL)
        .bind(company_id)
        .bind(if beta_expense_only { 1_i64 } else { 0_i64 })
        .fetch_all(&mut *connection)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(StaffApprovalQueueRow {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                branch_id: row.try_get("branch_id")?,
                department_id: row.try_get("department_id")?,
                record_type: row.try_get("record_type")?,
                record_id: row.try_get("record_id")?,
                phase: row.try_get("phase")?,
                cycle: row.try_get("cycle")?,
                requester_user_id: row.try_get("requester_user_id")?,
                assignee_user_id: row.try_get("assignee_user_id")?,
                state: row.try_get("state")?,
                current_step: row.try_get("current_step")?,
                blocked_reason: row.try_get("blocked_reason")?,
                version: row.try_get("version")?,
                created_at: row.try_get("created_at")?,
                updated_at: row.try_get("updated_at")?,
                insertion_order: row.try_get("insertion_order")?,
                approver_user_id: row.try_get("approver_user_id")?,
            })
        })
        .collect()
}

pub const STAFF_REROUTE_INSTANCE_SQL: &str = "SELECT id,company_id,record_type,record_id,\
 phase,state,current_step,version FROM approval_instances WHERE id=$1 AND company_id=$2";

pub async fn staff_reroute_instance(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<StaffRerouteInstanceRow>, Error> {
    let row = sqlx::query(STAFF_REROUTE_INSTANCE_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok(StaffRerouteInstanceRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            record_type: row.try_get("record_type")?,
            record_id: row.try_get("record_id")?,
            phase: row.try_get("phase")?,
            state: row.try_get("state")?,
            current_step: row.try_get("current_step")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

pub const STAFF_REROUTE_STEPS_SQL: &str = "SELECT s.id,s.ordinal,s.approver_user_id,s.authority,\
 s.approver_pool_json,s.stage,s.route_snapshot_json FROM approval_steps s \
 JOIN approval_instances i ON i.id=s.instance_id \
 WHERE s.instance_id=$1 ORDER BY s.ordinal";

pub async fn staff_reroute_steps(
    connection: &mut PgConnection,
    instance_id: &str,
) -> Result<Vec<StaffRerouteStepRow>, Error> {
    let rows = sqlx::query(STAFF_REROUTE_STEPS_SQL)
        .bind(instance_id)
        .fetch_all(&mut *connection)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(StaffRerouteStepRow {
                id: row.try_get("id")?,
                ordinal: row.try_get("ordinal")?,
                approver_user_id: row.try_get("approver_user_id")?,
                authority: row.try_get("authority")?,
                approver_pool_json: row.try_get("approver_pool_json")?,
                stage: row.try_get("stage")?,
                route_snapshot_json: row.try_get("route_snapshot_json")?,
            })
        })
        .collect()
}

/// People-payroll statement `people_payroll_rd_expense_reroute_effect`:
/// the replacement created or prepared the expense claim.
pub const EXPENSE_PREPARER_SQL: &str =
    "SELECT 1 FROM finance_expenses WHERE id=$1 AND (created_by=$2 OR prepared_by=$3)";

pub async fn expense_preparer_is(
    connection: &mut PgConnection,
    record_id: &str,
    approver_user_id: &str,
) -> Result<bool, Error> {
    let found: Option<i64> = sqlx::query_scalar(EXPENSE_PREPARER_SQL)
        .bind(record_id)
        .bind(approver_user_id)
        .bind(approver_user_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// `$n` form of `wf_native_work_ui_beta_approval`
/// (`workflow_wave3.rs`): the instance exists for this company as an
/// expense approval (the beta-tenant reroute gate).
pub const STAFF_BETA_APPROVAL_SQL: &str =
    "SELECT 1 FROM approval_instances WHERE id=$1 AND company_id=$2 AND record_type='expense'";

pub async fn staff_beta_approval_exists(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<bool, Error> {
    let found: Option<i64> = sqlx::query_scalar(STAFF_BETA_APPROVAL_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

pub const STAFF_REROUTE_INSTANCE_FULL_SQL: &str = "SELECT id,company_id,branch_id,\
 department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,\
 state,current_step,blocked_reason,version,created_at FROM approval_instances \
 WHERE id=$1 AND company_id=$2";

/// Full instance read (`ApprovalInstance` shape) for role/step-block
/// fact filling. The narrow planner read above is unchanged.
pub async fn staff_reroute_instance_full(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<ApprovalInstance>, Error> {
    let row = sqlx::query(STAFF_REROUTE_INSTANCE_FULL_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok(ApprovalInstance {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            record_type: row.try_get("record_type")?,
            record_id: row.try_get("record_id")?,
            phase: row.try_get("phase")?,
            cycle: row.try_get("cycle")?,
            requester_user_id: row.try_get("requester_user_id")?,
            assignee_user_id: row.try_get("assignee_user_id")?,
            state: row.try_get("state")?,
            current_step: row.try_get("current_step")?,
            blocked_reason: row.try_get("blocked_reason")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
        })
    })
    .transpose()
}

pub const STAFF_REROUTE_STEPS_FULL_SQL: &str = "SELECT s.id,s.ordinal,s.approver_user_id,\
 s.authority,s.approver_pool_json,s.stage,s.route_snapshot_json,s.state,s.required_role \
 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id \
 WHERE s.instance_id=$1 ORDER BY s.ordinal";

/// Full step read: narrow planner fields plus `state`/`required_role`
/// for cross-owner fact resolution.
pub async fn staff_reroute_steps_full(
    connection: &mut PgConnection,
    instance_id: &str,
) -> Result<Vec<StaffRerouteStepFullRow>, Error> {
    let rows = sqlx::query(STAFF_REROUTE_STEPS_FULL_SQL)
        .bind(instance_id)
        .fetch_all(&mut *connection)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(StaffRerouteStepFullRow {
                id: row.try_get("id")?,
                ordinal: row.try_get("ordinal")?,
                approver_user_id: row.try_get("approver_user_id")?,
                authority: row.try_get("authority")?,
                approver_pool_json: row.try_get("approver_pool_json")?,
                stage: row.try_get("stage")?,
                route_snapshot_json: row.try_get("route_snapshot_json")?,
                state: row.try_get("state")?,
                required_role: row.try_get("required_role")?,
            })
        })
        .collect()
}

pub const REROUTE_FLOW_SQL: &str = "UPDATE flow_routes SET \
 steps_json=jsonb_set(steps_json::jsonb,ARRAY[$1::text,'primaryUserId'],to_jsonb($2::text),true)::text,\
 version=version+1 WHERE company_id=$3 AND kind=$4 AND record_id=$5";
pub const REROUTE_STEP_SQL: &str = "UPDATE approval_steps SET approver_user_id=$1,\
 approver_pool_json=$2,authority=$3,route_snapshot_json=$4 WHERE id=$5 AND state='pending' \
 AND EXISTS (SELECT 1 FROM approval_instances i WHERE i.id=approval_steps.instance_id AND i.state='pending')";
pub const REROUTE_INSTANCE_SQL: &str = "UPDATE approval_instances SET blocked_reason=NULL,version=version+1,updated_at=$1 WHERE id=$2 AND state='pending'";
pub const REROUTE_DECISION_SQL: &str = "INSERT INTO approval_decisions(id,instance_id,step_id,\
 action,actor_user_id,previous_approver_user_id,approver_user_id,reason,reviewed_version,\
 command_id,created_at) VALUES($1,$2,$3,'reroute',$4,$5,$6,$7,$8,$9,$10)";
pub const REROUTE_NOTIFICATION_SQL: &str = "INSERT INTO staff_notifications(id,company_id,\
 user_id,record_type,record_id,record_version,message,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,'Approval rerouted to you',$7)";

pub(crate) fn record_revision_sql(record_type: &str) -> Option<&'static str> {
    // People-payroll `pp_approval_revision_*` statements, verbatim.
    Some(match record_type {
        "leave" | "leave_cancellation" => {
            "UPDATE leave_requests SET version=version+1,updated_at=$1 WHERE id=$2"
        }
        "overtime" => "UPDATE overtime_requests SET version=version+1,updated_at=$1 WHERE id=$2",
        "expense" => "UPDATE finance_expenses SET version=version+1,updated_at=$1 WHERE id=$2",
        _ => return None,
    })
}

fn stale_reroute() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "APPROVAL_REROUTE_STALE",
        "The approval changed since it was read.",
    )
    .into()
}

/// TS staged effects in TS order: flow route, step, instance, decision,
/// record revision, notification. `decision_id`/`notification_id` are the
/// caller's generated identifiers (TS `identifiers.next()` / notification
pub async fn apply_staff_reroute(
    connection: &mut PgConnection,
    plan: &StaffReroutePlan,
    actor_user_id: &str,
    command_key: &str,
    decision_id: &str,
    notification_id: &str,
    now: i64,
) -> Result<(), Error> {
    let instance = sqlx::query(
        "SELECT state,version FROM approval_instances WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(&plan.instance_id)
    .bind(&plan.company_id)
    .fetch_optional(&mut *connection)
    .await?;
    let instance_ok = instance
        .as_ref()
        .map(|row| {
            Ok::<bool, Error>(
                row.try_get::<String, _>("state")? == "pending"
                    && row.try_get::<i64, _>("version")? == plan.instance_version,
            )
        })
        .transpose()?
        .unwrap_or(false);
    if !instance_ok {
        return Err(stale_reroute());
    }
    let step = sqlx::query(
        "SELECT approver_user_id,state FROM approval_steps WHERE id=$1 AND instance_id=$2 FOR UPDATE",
    )
    .bind(&plan.step_id)
    .bind(&plan.instance_id)
    .fetch_optional(&mut *connection)
    .await?;
    let step_ok = step
        .as_ref()
        .map(|row| {
            Ok::<bool, Error>(
                row.try_get::<String, _>("state")? == "pending"
                    && row.try_get::<String, _>("approver_user_id")?
                        == plan.previous_approver_user_id,
            )
        })
        .transpose()?
        .unwrap_or(false);
    if !step_ok {
        return Err(stale_reroute());
    }
    sqlx::query(REROUTE_FLOW_SQL)
        .bind(&plan.flow_stage_key)
        .bind(&plan.approver_user_id)
        .bind(&plan.company_id)
        .bind(&plan.flow_kind)
        .bind(&plan.record_id)
        .execute(&mut *connection)
        .await?;
    let step_rows = sqlx::query(REROUTE_STEP_SQL)
        .bind(&plan.approver_user_id)
        .bind(&plan.approver_pool_json)
        .bind(&plan.authority)
        .bind(&plan.route_snapshot_json)
        .bind(&plan.step_id)
        .execute(&mut *connection)
        .await?;
    if step_rows.rows_affected() != 1 {
        return Err(stale_reroute());
    }
    let instance_rows = sqlx::query(REROUTE_INSTANCE_SQL)
        .bind(now)
        .bind(&plan.instance_id)
        .execute(&mut *connection)
        .await?;
    if instance_rows.rows_affected() != 1 {
        return Err(stale_reroute());
    }
    sqlx::query(REROUTE_DECISION_SQL)
        .bind(decision_id)
        .bind(&plan.instance_id)
        .bind(&plan.step_id)
        .bind(actor_user_id)
        .bind(&plan.previous_approver_user_id)
        .bind(&plan.approver_user_id)
        .bind(&plan.reason)
        .bind(plan.expected_version)
        .bind(command_key)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    if let Some(sql) = record_revision_sql(&plan.record_type) {
        sqlx::query(sql)
            .bind(now)
            .bind(&plan.record_id)
            .execute(&mut *connection)
            .await?;
    }
    sqlx::query(REROUTE_NOTIFICATION_SQL)
        .bind(notification_id)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reroute_writes_require_pending_instance() {
        assert!(REROUTE_STEP_SQL.contains("i.state='pending'"));
        assert!(REROUTE_INSTANCE_SQL.contains("state='pending'"));
    }

    #[test]
    fn reroute_step_reads_require_parent_instance() {
        assert!(STAFF_REROUTE_STEPS_SQL.contains("JOIN approval_instances i"));
        assert!(STAFF_REROUTE_STEPS_FULL_SQL.contains("JOIN approval_instances i"));
    }

    #[test]
    fn stale_reroute_is_conflict() {
        match stale_reroute() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "APPROVAL_REROUTE_STALE");
            }
            PgTransactionError::Persistence(_) => panic!("expected business error"),
        }
    }
}
