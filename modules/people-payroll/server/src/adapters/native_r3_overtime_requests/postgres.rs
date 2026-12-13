//! sqlx execution of the People-owned overtime reads behind
//! `GET .../overtime-requests[/{id}]`.
//!
//! The list and row statements are the retained native read plans
//! `people_payroll_rd_overtime_list` / `people_payroll_rd_overtime_row`
//! (`adapters/native_read_sql.rs`) with `?` renumbered to `$n`; the row
//! projection spells the columns out and casts the JSONB snapshots `::text`
//! to keep the retained `string|null` shape. The handoff and the narrow
//! approval facts are new owner SQL over `overtime_payroll_handoffs` and
//! the latest `overtime` approval instance (the same narrowing the
//! retained overtime-work PG approval port documents). The full Workflow
//! approval view stays a composition port; composition injects it through
//! `OvertimeApprovalPort` instead of using [`PgOvertimeApproval`].

use super::application::{ApprovalFact, OvertimeApprovalPort, OvertimeRead, OwnerFuture};
use super::domain::{OvertimeActor, OvertimeRow, invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::json;
use sqlx::Row;

/// Retained `rd_overtime_list` plan (binds: company, user, user, assignment).
pub const SQL_OVERTIME_LIST: &str = "SELECT o.id FROM overtime_requests o WHERE o.company_id=$1 AND (o.created_by=$2 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='overtime' AND ai.record_id=o.id AND ai.company_id=o.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,$3,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) aa WHERE aa.id=$4 AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))) ORDER BY o.updated_at DESC LIMIT 100";

/// Retained `rd_overtime_row` plan (binds: id, company, user, user,
/// assignment), with the `o.*` projection spelled out.
pub const SQL_OVERTIME_ROW: &str = "SELECT o.id,o.company_id,o.engagement_id,o.person_id,o.branch_id,o.department_id,o.created_by,o.mode,o.state,o.timezone,o.start_local,o.end_local,o.starts_at,o.ends_at,o.break_minutes,o.minutes,o.reason,o.late_explanation,o.roster_shift_id,o.planned_snapshot::text planned_snapshot,o.actuals_snapshot::text actuals_snapshot,o.decision_note,o.version,o.created_at,o.updated_at FROM overtime_requests o WHERE o.id=$1 AND o.company_id=$2 AND (o.created_by=$3 OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='overtime' AND ai.record_id=o.id AND ai.company_id=o.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,$4,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) aa WHERE aa.id=$5 AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id)))))";

/// Retained `rd_overtime_handoff` plan (binds: id, company), projected as
/// one JSONB row so the raw handoff object is returned unchanged.
pub const SQL_OVERTIME_HANDOFF: &str = "SELECT to_jsonb(h) row_json FROM overtime_payroll_handoffs h WHERE h.request_id=$1 AND h.company_id=$2";

/// Narrow approval facts behind [`PgOvertimeApproval`]: the latest
/// `overtime` instance, its current step and the step approver's People
/// legal name (binds: record, company, actor user).
pub const SQL_OVERTIME_APPROVAL: &str = "SELECT i.state instance_state,i.phase,i.blocked_reason,s.state step_state,p.legal_name approver_name,COALESCE(iam_same_person(s.approver_user_id,$3,i.company_id),false) is_approver,COALESCE(iam_same_person(i.requester_user_id,$3,i.company_id),false) is_requester,COALESCE(iam_same_person(i.assignee_user_id,$3,i.company_id),false) is_assignee,EXISTS(SELECT 1 FROM erpx_json_each(COALESCE(s.approver_pool_json,'[]')) pool_member WHERE COALESCE(iam_same_person(pool_member.value,$3,i.company_id),false)) in_pool FROM approval_instances i LEFT JOIN approval_steps s ON s.instance_id=i.id AND s.ordinal=i.current_step LEFT JOIN hr_people p ON p.user_id=s.approver_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type='overtime' AND i.record_id=$1 AND i.company_id=$2 ORDER BY i.insertion_order DESC LIMIT 1";

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<Option<i64>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i32>, _>(column)
                .ok()
                .flatten()
                .map(i64::from)
        })
        .ok_or_else(unavailable)
}

fn pack(row: &sqlx::postgres::PgRow) -> Result<OvertimeRow, BusinessError> {
    Ok(OvertimeRow {
        id: text(row, "id")?,
        company_id: text(row, "company_id")?,
        engagement_id: text(row, "engagement_id")?,
        person_id: text(row, "person_id")?,
        branch_id: opt_text(row, "branch_id")?,
        department_id: opt_text(row, "department_id")?,
        created_by: text(row, "created_by")?,
        mode: text(row, "mode")?,
        state: text(row, "state")?,
        timezone: text(row, "timezone")?,
        start_local: text(row, "start_local")?,
        end_local: text(row, "end_local")?,
        starts_at: integer(row, "starts_at")?,
        ends_at: integer(row, "ends_at")?,
        break_minutes: integer(row, "break_minutes")?,
        minutes: integer(row, "minutes")?,
        reason: text(row, "reason")?,
        late_explanation: text(row, "late_explanation")?,
        roster_shift_id: opt_text(row, "roster_shift_id")?,
        planned_snapshot: opt_text(row, "planned_snapshot")?,
        actuals_snapshot: opt_text(row, "actuals_snapshot")?,
        decision_note: text(row, "decision_note")?,
        version: integer(row, "version")?,
        created_at: integer(row, "created_at")?,
        updated_at: integer(row, "updated_at")?,
    })
}

fn actor_ok(actor: &OvertimeActor) -> bool {
    valid_id(&actor.company_id) && valid_id(&actor.user_id) && valid_id(&actor.assignment_id)
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgOvertimeRead {
    pool: DatabasePool,
}

impl PgOvertimeRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OvertimeRead for PgOvertimeRead {
    fn list_ids<'a>(&'a self, actor: &'a OvertimeActor) -> OwnerFuture<'a, Vec<String>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !actor_ok(actor);
        let (company, user, assignment) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            actor.assignment_id.clone(),
        );
        Box::pin(async move {
            if bad {
                return Err(invalid());
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, assignment) =
                    (company.clone(), user.clone(), assignment.clone());
                Box::pin(async move {
                    let rows = sqlx::query(SQL_OVERTIME_LIST)
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(user.as_str())
                        .bind(assignment.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter()
                        .map(|row| text(row, "id").map_err(PgTransactionError::Business))
                        .collect()
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn row<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        id: &'a str,
    ) -> OwnerFuture<'a, Option<OvertimeRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !actor_ok(actor) || !valid_id(id);
        let (company, user, assignment, id) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            actor.assignment_id.clone(),
            id.to_owned(),
        );
        Box::pin(async move {
            if bad {
                return Err(invalid());
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, assignment, id) = (
                    company.clone(),
                    user.clone(),
                    assignment.clone(),
                    id.clone(),
                );
                Box::pin(async move {
                    let row = sqlx::query(SQL_OVERTIME_ROW)
                        .bind(id.as_str())
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(user.as_str())
                        .bind(assignment.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.as_ref()
                        .map(pack)
                        .transpose()
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn handoff<'a>(
        &'a self,
        company_id: &'a str,
        id: &'a str,
    ) -> OwnerFuture<'a, Option<serde_json::Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !valid_id(company_id) || !valid_id(id);
        let (company, id) = (company_id.to_owned(), id.to_owned());
        Box::pin(async move {
            if bad {
                return Err(invalid());
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, id) = (company.clone(), id.clone());
                Box::pin(async move {
                    let row = sqlx::query(SQL_OVERTIME_HANDOFF)
                        .bind(id.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let result = match row {
                        Some(row) => row
                            .try_get::<Option<serde_json::Value>, _>("row_json")
                            .map_err(|_| unavailable()),
                        None => Ok(None),
                    };
                    result.map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

/// Owner-local narrow approval fallback: proves only the named-step facts
/// (pending instance and step, no blocked reason, actor is approver or in
/// pool, not assignee, not requester outside completion). The full
/// retained Workflow view requires assignment scope and step-block rules;
/// composition supplies that through [`OvertimeApprovalPort`].
pub struct PgOvertimeApproval {
    pool: DatabasePool,
}

impl PgOvertimeApproval {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OvertimeApprovalPort for PgOvertimeApproval {
    fn view<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        record_id: &'a str,
    ) -> OwnerFuture<'a, ApprovalFact> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !actor_ok(actor) || !valid_id(record_id);
        let (company, user, record_id) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            record_id.to_owned(),
        );
        Box::pin(async move {
            if bad {
                return Err(invalid());
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, record_id) = (company.clone(), user.clone(), record_id.clone());
                Box::pin(async move {
                    let row = sqlx::query(SQL_OVERTIME_APPROVAL)
                        .bind(record_id.as_str())
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let Some(row) = row else {
                        return Ok(ApprovalFact {
                            can_decide: false,
                            view: json!({"canDecide":false,"currentApprover":null,"blockedReason":null}),
                        });
                    };
                    let blocked: Option<String> =
                        row.try_get("blocked_reason").map_err(|_| unavailable())?;
                    let approver: Option<String> =
                        row.try_get("approver_name").map_err(|_| unavailable())?;
                    let flag = |column: &str| row.try_get::<bool, _>(column).map_err(|_| unavailable());
                    let pending: bool = row.try_get::<String, _>("instance_state").map_err(|_| unavailable())? == "pending";
                    let can_decide = pending
                        && blocked.is_none()
                        && row.try_get::<Option<String>, _>("step_state").map_err(|_| unavailable())?.as_deref() == Some("pending")
                        && (flag("is_approver")? || flag("in_pool")?)
                        && !flag("is_assignee")?
                        && (row.try_get::<String, _>("phase").map_err(|_| unavailable())? == "completion" || !flag("is_requester")?);
                    Ok(ApprovalFact {
                        can_decide,
                        view: json!({
                            "canDecide": can_decide,
                            "currentApprover": if pending { approver.map(|name| json!({"approver_name": name})) } else { None },
                            "blockedReason": blocked,
                        }),
                    })
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_the_retained_shapes() {
        assert!(SQL_OVERTIME_LIST.contains("o.company_id=$1"));
        assert!(SQL_OVERTIME_LIST.contains("ORDER BY o.updated_at DESC LIMIT 100"));
        assert!(SQL_OVERTIME_ROW.contains("o.id=$1"));
        assert!(SQL_OVERTIME_ROW.contains("planned_snapshot::text"));
        assert!(SQL_OVERTIME_HANDOFF.contains("overtime_payroll_handoffs"));
        assert!(SQL_OVERTIME_APPROVAL.contains("i.record_type='overtime'"));
        for sql in [
            SQL_OVERTIME_LIST,
            SQL_OVERTIME_ROW,
            SQL_OVERTIME_HANDOFF,
            SQL_OVERTIME_APPROVAL,
        ] {
            assert!(!sql.contains('?'));
        }
    }
}
