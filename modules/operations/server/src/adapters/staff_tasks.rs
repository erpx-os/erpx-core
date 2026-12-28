//! PostgreSQL adapter for native Staff Work tasks and deadlines.
//!
//! The caller owns one serializable Holding transaction and current Account/IAM
//! authority. This adapter reads/writes `staff_tasks` and
//! `staff_task_delegations` only, with the standard command receipt/audit/outbox
//! ledger. Cross-owner People/Projects/Collaboration/Files/Workflow facts stay
//! behind [`StaffTaskSources`].
use crate::application::staff_tasks::{
    AlertPlan, DelegateTaskPlan, DelegationFact, ReassignTaskPlan, ReopenTaskPlan,
    RescheduleTaskPlan,
    RevokeDelegationPlan, SaveTaskPlan, SetProjectTaskPlan, StaffTaskFuture,
    StaffTaskRepository, TransitionTaskPlan, UnblockTaskPlan,
};
use crate::domain::staff_tasks::{
    AlertTask, DelegationHistoryRow, MAX_ALERTS, MAX_DETAIL, MAX_LIST, MAX_TIMELINE,
    StaffTaskActor, StoredTaskReceipt, TaskReceipt, TaskRow, TaskTimelineRow,
    idempotency_conflict, missing_delegation, timeline_note, timeline_state,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn changed() -> Error {
    conflict(
        "TASK_STATE_CHANGED",
        "The task changed. Reload it and review again.",
    )
    .into()
}
fn write_error(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(|value| value.code())
        .as_deref()
        == Some("23505")
    {
        conflict(
            "CONFLICT",
            "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
        )
        .into()
    } else {
        error.into()
    }
}

async fn require_serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("STAFF_TASK_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub async fn lock_staff_task_sources(connection: &mut PgConnection) -> Result<(), Error> {
    require_serializable(connection).await?;
    sqlx::query(
        "LOCK TABLE staff_tasks,staff_task_delegations,staff_notifications IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(&mut *connection)
    .await?;
    Ok(())
}

const TASK_SELECT: &str = "SELECT (to_jsonb(t) || jsonb_build_object(\
 'source_post_id',o.post_id,\
 'active_delegation_id',d.id,\
 'active_delegate_user_id',d.delegate_user_id,\
 'active_delegate_name',d.delegate_user_id,\
 'active_delegate_expires_at',d.expires_at,\
 'active_delegate_reason',d.reason,\
 'active_delegate_version',d.version))::text image \
 FROM staff_tasks t \
 LEFT JOIN social_task_origins o ON o.task_id=t.id \
 LEFT JOIN LATERAL (SELECT sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version \
   FROM staff_task_delegations sd \
   WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' \
     AND sd.starts_at<=$3 AND sd.expires_at>$3 \
   ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) d ON TRUE";

fn scope_predicate() -> &'static str {
    "($4::text IS NULL OR t.branch_id IS NULL OR t.branch_id=$4) \
     AND ($5::text IS NULL OR t.department_id IS NULL OR t.department_id=$5)"
}

fn decode_task(image: &str) -> Result<TaskRow, Error> {
    serde_json::from_str(image).map_err(|_| {
        unavailable(
            "TASK_READ_INVALID",
            "The Staff Work task could not be read.",
        )
        .into()
    })
}

async fn read_task(
    connection: &mut PgConnection,
    actor: &StaffTaskActor,
    id: &str,
    now: i64,
) -> Result<Option<TaskRow>, Error> {
    let sql = format!(
        "{TASK_SELECT} WHERE t.id=$1 AND t.company_id=$2 AND {} \
         AND octet_length((to_jsonb(t)||jsonb_build_object('source_post_id',o.post_id,'active_delegation_id',d.id,\
          'active_delegate_user_id',d.delegate_user_id,'active_delegate_name',d.delegate_user_id,\
          'active_delegate_expires_at',d.expires_at,'active_delegate_reason',d.reason,\
          'active_delegate_version',d.version))::text)<={MAX_DETAIL}",
        scope_predicate()
    );
    let image: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.company_id)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
    image.map(|image| decode_task(&image)).transpose()
}

fn list_query(project_history: bool) -> String {
    let gate = if project_history {
        ""
    } else {
        " AND t.project_id IS NULL"
    };
    format!(
        "{TASK_SELECT} WHERE t.company_id=$1 AND {} \
         AND ($2::text IS NULL OR t.project_id=$2){} ORDER BY t.updated_at DESC,t.id LIMIT {}",
        scope_predicate(),
        gate,
        MAX_LIST + 1
    )
}

fn inbox_query(project_history: bool) -> String {
    let gate = if project_history {
        ""
    } else {
        " AND t.project_id IS NULL"
    };
    format!(
        "{TASK_SELECT} WHERE t.company_id=$1 AND {} \
         AND (iam_same_person($6,t.assignee_user_id,t.company_id) \
         OR EXISTS(SELECT 1 FROM staff_task_delegations sd \
           WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' \
             AND sd.starts_at<=$3 AND sd.expires_at>$3 \
             AND iam_same_person($6,sd.delegate_user_id,sd.company_id))) \
         AND ($2::text IS NULL OR t.project_id=$2){} ORDER BY t.updated_at DESC,t.id LIMIT {}",
        scope_predicate(),
        gate,
        MAX_LIST + 1
    )
}

async fn list_tasks(
    connection: &mut PgConnection,
    actor: &StaffTaskActor,
    project_id: Option<&str>,
    now: i64,
    project_history: bool,
) -> Result<Vec<TaskRow>, Error> {
    let sql = list_query(project_history);
    let images: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(&actor.company_id)
        .bind(project_id)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_all(&mut *connection)
        .await?;
    let mut rows = Vec::with_capacity(images.len());
    for image in images {
        rows.push(decode_task(&image)?);
    }
    if rows.len() > MAX_LIST {
        return Err(unavailable(
            "TASK_LIST_LIMIT",
            "The Staff Work task list exceeds its bounded read.",
        )
        .into());
    }
    Ok(rows)
}

async fn inbox_tasks(
    connection: &mut PgConnection,
    actor: &StaffTaskActor,
    project_id: Option<&str>,
    now: i64,
    project_history: bool,
) -> Result<Vec<TaskRow>, Error> {
    let sql = inbox_query(project_history);
    let images: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(&actor.company_id)
        .bind(project_id)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(&actor.user_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut rows = Vec::with_capacity(images.len());
    for image in images {
        rows.push(decode_task(&image)?);
    }
    if rows.len() > MAX_LIST {
        return Err(unavailable(
            "TASK_INBOX_LIMIT",
            "The Staff Work assigned inbox exceeds its bounded read.",
        )
        .into());
    }
    Ok(rows)
}

async fn read_receipt(
    connection: &mut PgConnection,
    key: &str,
) -> Result<Option<StoredTaskReceipt>, Error> {
    let row = sqlx::query(
        "SELECT operation,actor_id,record_id,request_hash,result_json,authority_json \
         FROM command_receipts WHERE command_id=$1 FOR SHARE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let authority: Option<Value> = row
        .try_get::<Option<String>, _>("authority_json")?
        .and_then(|raw| serde_json::from_str(&raw).ok());
    let value = authority.unwrap_or(Value::Null);
    Ok(Some(StoredTaskReceipt {
        operation: row.try_get("operation")?,
        record_id: row.try_get("record_id")?,
        request_fingerprint: row.try_get("request_hash")?,
        result_json: row.try_get("result_json")?,
        company_id: value
            .get("companyId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        branch_id: value
            .get("branchId")
            .and_then(Value::as_str)
            .map(Into::into),
        department_id: value
            .get("departmentId")
            .and_then(Value::as_str)
            .map(Into::into),
        actor_id: row.try_get("actor_id")?,
    }))
}

fn authority_json(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    user_id: &str,
    assignment_id: &str,
) -> String {
    json!({
        "companyId": company_id,
        "branchId": branch_id,
        "departmentId": department_id,
        "userId": user_id,
        "assignmentId": assignment_id,
    })
    .to_string()
}

#[allow(clippy::too_many_arguments)]
async fn write_ledger(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    assignment_id: &str,
    record_id: &str,
    record_type: &str,
    record_version: i64,
    fingerprint: &str,
    result: &TaskReceipt,
    authority: &str,
    now: i64,
) -> Result<(), Error> {
    let raw = serde_json::to_string(result).map_err(|_| {
        unavailable(
            "TASK_RECEIPT_INVALID",
            "The Staff Work result could not be retained.",
        )
    })?;
    let inserted = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(fingerprint)
    .bind(record_id)
    .bind(&raw)
    .bind(now)
    .bind(authority)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if inserted != 1 {
        return Err(idempotency_conflict().into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(format!("staff-task-audit-{key}"))
    .bind(key)
    .bind(actor_id)
    .bind(assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(operation)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("staff-task-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(&raw)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn notify(
    connection: &mut PgConnection,
    key: &str,
    company_id: &str,
    user_id: &str,
    task_id: &str,
    version: i64,
    message: &str,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
         record_version,message,created_at) VALUES($1,$2,$3,'task',$4,$5,$6,$7) \
         ON CONFLICT DO NOTHING",
    )
    .bind(format!("staff-task-notice-{key}-{user_id}"))
    .bind(company_id)
    .bind(user_id)
    .bind(task_id)
    .bind(version)
    .bind(message)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Generic idempotent staff notification writer. Operations owns
/// `staff_notifications`; other owners and composition must not write it
/// directly. The deterministic id makes a retried command a no-op.
#[allow(clippy::too_many_arguments)]
pub async fn notify_staff_record(
    connection: &mut PgConnection,
    key: &str,
    company_id: &str,
    user_id: &str,
    record_type: &str,
    record_id: &str,
    record_version: i64,
    message: &str,
    now: i64,
) -> Result<(), BusinessError> {
    if key.is_empty()
        || company_id.is_empty()
        || user_id.is_empty()
        || record_type.is_empty()
        || record_id.is_empty()
        || message.is_empty()
        || record_version < 0
        || now < 0
    {
        return Err(BusinessError::invalid(
            "STAFF_NOTIFICATION_INVALID",
            "Use one bounded staff notification.",
        ));
    }
    sqlx::query(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
         record_version,message,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT DO NOTHING",
    )
    .bind(format!("staff-record-notice-{key}-{user_id}"))
    .bind(company_id)
    .bind(user_id)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(message)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "STAFF_NOTIFICATION_UNAVAILABLE",
            "The staff notification could not be written.",
        )
    })?;
    Ok(())
}

pub struct NotifyStaffTaskApproval<'a> {
    pub key: &'a str,
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub task_id: &'a str,
    pub version: i64,
    pub phase: &'a str,
    pub now: i64,
}

/// Write the approver notification for one opened Staff Work approval step.
/// Operations owns `staff_notifications`; Workflow/Composition must not write
/// it directly. Idempotent per command and user.
pub async fn notify_staff_task_approval(
    connection: &mut PgConnection,
    notification: NotifyStaffTaskApproval<'_>,
) -> Result<(), BusinessError> {
    let NotifyStaffTaskApproval {
        key,
        company_id,
        user_id,
        task_id,
        version,
        phase,
        now,
    } = notification;
    let label = match phase {
        "start" => "Start",
        "completion" => "Completion",
        _ => "Request",
    };
    notify_staff_record(
        connection,
        key,
        company_id,
        user_id,
        "task",
        task_id,
        version,
        &format!("{label} approval needs your decision"),
        now,
    )
    .await
}

async fn readback_task(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
    expected_state: &str,
    expected_version: i64,
) -> Result<(), Error> {
    let row = sqlx::query("SELECT state,version FROM staff_tasks WHERE id=$1 AND company_id=$2")
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(changed)?;
    let state: String = row.try_get("state")?;
    let version: i64 = row.try_get("version")?;
    if state != expected_state || version != expected_version {
        return Err(unavailable(
            "TASK_READBACK_INVALID",
            "The Staff Work command did not persist its expected owner row.",
        )
        .into());
    }
    Ok(())
}

pub struct PgStaffTasks<'a> {
    connection: &'a mut PgConnection,
    project_history: bool,
}
impl<'a> PgStaffTasks<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            project_history: true,
        }
    }
    pub fn set_project_history(&mut self, project_history: bool) {
        self.project_history = project_history;
    }
}

impl StaffTaskRepository for PgStaffTasks<'_> {
    type Error = Error;

    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn stored_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> StaffTaskFuture<'a, Option<StoredTaskReceipt>, Self::Error> {
        Box::pin(async move { read_receipt(self.connection, key).await })
    }

    fn task<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        id: &'a str,
        now: i64,
    ) -> StaffTaskFuture<'a, Option<TaskRow>, Self::Error> {
        Box::pin(async move { read_task(self.connection, actor, id, now).await })
    }

    fn list<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        project_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, Vec<TaskRow>, Self::Error> {
        Box::pin(async move {
            list_tasks(
                self.connection,
                actor,
                project_id,
                now_millis(),
                self.project_history,
            )
            .await
        })
    }

    fn inbox<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        project_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, Vec<TaskRow>, Self::Error> {
        Box::pin(async move {
            inbox_tasks(
                self.connection,
                actor,
                project_id,
                now_millis(),
                self.project_history,
            )
            .await
        })
    }

    fn delegation<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
        delegation_id: &'a str,
        now: i64,
    ) -> StaffTaskFuture<'a, Option<DelegationFact>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,delegate_user_id,version FROM staff_task_delegations \
                 WHERE id=$1 AND company_id=$2 AND task_id=$3 AND status='active' \
                 AND starts_at<=$4 AND expires_at>$4 FOR SHARE",
            )
            .bind(delegation_id)
            .bind(company_id)
            .bind(task_id)
            .bind(now)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row
                .map(|row| {
                    Ok::<DelegationFact, sqlx::Error>(DelegationFact {
                        id: row.try_get("id")?,
                        delegate_user_id: row.try_get("delegate_user_id")?,
                        version: row.try_get("version")?,
                    })
                })
                .transpose()?)
        })
    }

    fn delegation_history<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<DelegationHistoryRow>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id,delegator_user_id,delegate_user_id,starts_at,expires_at,\
                 reason,status,revoked_by,revoked_at,revoke_reason \
                 FROM staff_task_delegations WHERE company_id=$1 AND task_id=$2 \
                 ORDER BY created_at DESC,id DESC LIMIT 100",
            )
            .bind(company_id)
            .bind(task_id)
            .fetch_all(&mut *self.connection)
            .await?;
            let mut history = Vec::with_capacity(rows.len());
            for row in rows {
                let delegate: String = row.try_get("delegate_user_id")?;
                history.push(DelegationHistoryRow {
                    id: row.try_get("id")?,
                    delegate_name: delegate.clone(),
                    delegator_name: row.try_get("delegator_user_id")?,
                    starts_at: row.try_get("starts_at")?,
                    expires_at: row.try_get("expires_at")?,
                    reason: row.try_get("reason")?,
                    status: row.try_get("status")?,
                    revoked_by_name: row.try_get::<Option<String>, _>("revoked_by")?,
                    revoked_at: row.try_get("revoked_at")?,
                    revoke_reason: row.try_get("revoke_reason")?,
                });
            }
            Ok(history)
        })
    }

    fn timeline<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<TaskTimelineRow>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT a.action,a.actor_id,a.record_version,a.created_at,r.request_hash,r.result_json \
                 FROM audit_events a \
                 JOIN command_receipts r ON r.command_id=a.command_id \
                 WHERE a.record_type='task' AND a.record_id=$2 AND r.record_id=$2 \
                   AND r.operation=a.action \
                   AND r.authority_json::jsonb->>'companyId'=$1 \
                 ORDER BY a.created_at ASC,a.record_version ASC,a.id ASC LIMIT $3",
            )
            .bind(company_id)
            .bind(task_id)
            .bind((MAX_TIMELINE + 1) as i64)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > MAX_TIMELINE {
                return Err(unavailable(
                    "TASK_TIMELINE_LIMIT",
                    "The Staff Work task timeline exceeds its bounded read.",
                )
                .into());
            }
            let mut timeline = Vec::with_capacity(rows.len());
            for row in rows {
                let result: String = row.try_get("result_json")?;
                let state = timeline_state(&result).ok_or_else(|| {
                    unavailable(
                        "TASK_TIMELINE_INVALID",
                        "The Staff Work task timeline could not be read.",
                    )
                })?;
                let actor_user_id: String = row.try_get("actor_id")?;
                let request_hash: String = row.try_get("request_hash")?;
                timeline.push(TaskTimelineRow {
                    action: row.try_get("action")?,
                    actor_user_id: actor_user_id.clone(),
                    actor_name: actor_user_id,
                    state,
                    version: row.try_get("record_version")?,
                    note: timeline_note(&request_hash),
                    created_at: row.try_get("created_at")?,
                });
            }
            Ok(timeline)
        })
    }

    fn save<'a>(&'a mut self, plan: SaveTaskPlan) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let due_at = plan.due_at;
            let start_json = serde_json::to_string(&plan.input.start_approvers).map_err(|_| {
                unavailable("TASK_FIELDS_INVALID", "The approval route is invalid.")
            })?;
            let completion_json =
                serde_json::to_string(&plan.input.completion_approvers).map_err(|_| {
                    unavailable("TASK_FIELDS_INVALID", "The approval route is invalid.")
                })?;
            let existing: Option<(i64,)> = if plan.insert_only {
                None
            } else {
                sqlx::query_as(
                    "SELECT version FROM staff_tasks WHERE id=$1 AND company_id=$2 FOR UPDATE",
                )
                .bind(&plan.record_id)
                .bind(&plan.company_id)
                .fetch_optional(&mut *self.connection)
                .await?
            };
            if let Some((version,)) = existing {
                if version != plan.input.expected_version {
                    return Err(changed());
                }
                let updated = sqlx::query(
                    "UPDATE staff_tasks SET title=$1,description=$2,assignee_user_id=$3,due_at=$4,\
                     project_id=$5,start_approvers_json=$6,completion_approvers_json=$7,state=$8,\
                     completion_note='',blocked_reason=NULL,revision=revision+$9,version=version+1,\
                     updated_at=$10 WHERE id=$11 AND company_id=$12 AND version=$13",
                )
                .bind(plan.input.title.trim())
                .bind(plan.input.description.trim())
                .bind(&plan.input.assignee_user_id)
                .bind(due_at)
                .bind(&plan.input.project_id)
                .bind(&start_json)
                .bind(&completion_json)
                .bind(&plan.state)
                .bind(i64::from(plan.revision))
                .bind(plan.now)
                .bind(&plan.record_id)
                .bind(&plan.company_id)
                .bind(plan.input.expected_version)
                .execute(&mut *self.connection)
                .await
                .map_err(write_error)?
                .rows_affected();
                if updated != 1 {
                    return Err(changed());
                }
            } else {
                if plan.input.expected_version != 1 {
                    return Err(changed());
                }
                sqlx::query(
                    "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,description,\
                     creator_user_id,assignee_user_id,due_at,project_id,start_approvers_json,\
                     completion_approvers_json,state,blocked_reason,template_id,template_version,\
                     schedule_id,occurrence_at,created_at,updated_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)",
                )
                .bind(&plan.record_id)
                .bind(&plan.company_id)
                .bind(plan.branch_id.as_deref())
                .bind(plan.department_id.as_deref())
                .bind(plan.input.title.trim())
                .bind(plan.input.description.trim())
                .bind(&plan.creator_user_id)
                .bind(&plan.input.assignee_user_id)
                .bind(due_at)
                .bind(&plan.input.project_id)
                .bind(&start_json)
                .bind(&completion_json)
                .bind(&plan.state)
                .bind(plan.blocked_reason.as_deref())
                .bind(plan.template_id.as_deref())
                .bind(plan.template_version)
                .bind(plan.schedule_id.as_deref())
                .bind(plan.occurrence_at)
                .bind(plan.now)
                .bind(plan.now)
                .execute(&mut *self.connection)
                .await
                .map_err(write_error)?;
            }
            let message = plan.notification.as_deref().unwrap_or(if plan.revision {
                "Task revised; approvals restart"
            } else {
                "Task assigned to you"
            });
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.input.assignee_user_id,
                &plan.record_id,
                plan.version,
                message,
                plan.now,
            )
            .await?;
            if let Some(message) = plan.creator_notification.as_deref() {
                notify_staff_record(
                    self.connection,
                    plan.key.as_str(),
                    &plan.company_id,
                    &plan.creator_user_id,
                    "task",
                    &plan.record_id,
                    plan.version,
                    message,
                    plan.now,
                )
                .await?;
            }
            if plan.write_ledger {
                let authority = authority_json(
                    &plan.company_id,
                    plan.authority_branch_id.as_deref(),
                    plan.authority_department_id.as_deref(),
                    &plan.actor_id,
                    &plan.assignment_id,
                );
                write_ledger(
                    self.connection,
                    plan.key.as_str(),
                    &plan.operation,
                    &plan.actor_id,
                    &plan.assignment_id,
                    &plan.record_id,
                    "task",
                    plan.version,
                    &plan.request_fingerprint,
                    &plan.receipt,
                    &authority,
                    plan.now,
                )
                .await?;
            }
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.record_id,
                &plan.state,
                plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn transition<'a>(
        &'a mut self,
        plan: TransitionTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET state=$1,\
                 completion_note=CASE WHEN $2 IN ('complete','save-progress') THEN $3 ELSE completion_note END,\
                 blocked_reason=NULL,version=version+1,updated_at=$4 \
                 WHERE id=$5 AND company_id=$6 AND version=$7",
            )
            .bind(plan.plan.state)
            .bind(plan.input.action.as_str())
            .bind(plan.input.note.trim())
            .bind(plan.now)
            .bind(&plan.record_id)
            .bind(&plan.company_id)
            .bind(plan.input.expected_version)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.row.assignee_user_id,
                &plan.record_id,
                plan.plan.version,
                &format!("Task {}", plan.plan.state.replace('_', " ")),
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.record_id,
                plan.plan.state,
                plan.plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn delegate<'a>(
        &'a mut self,
        plan: DelegateTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            sqlx::query(
                "INSERT INTO staff_task_delegations(id,company_id,task_id,delegator_user_id,\
                 delegate_user_id,starts_at,expires_at,reason,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$9)",
            )
            .bind(&plan.delegation_id)
            .bind(&plan.company_id)
            .bind(&plan.task_id)
            .bind(&plan.actor_id)
            .bind(&plan.delegate_user_id)
            .bind(plan.now)
            .bind(plan.expires_at)
            .bind(&plan.reason)
            .bind(plan.now)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET version=version+1,updated_at=$1 \
                 WHERE id=$2 AND company_id=$3 AND version=$4",
            )
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.delegate_user_id,
                &plan.task_id,
                plan.version,
                "Task delegated to you",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn revoke<'a>(
        &'a mut self,
        plan: RevokeDelegationPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_task_delegations SET status='revoked',revoked_by=$1,revoke_reason=$2,\
                 revoked_at=$3,updated_at=$3,version=version+1 \
                 WHERE id=$4 AND company_id=$5 AND task_id=$6 AND status='active'",
            )
            .bind(&plan.actor_id)
            .bind(&plan.reason)
            .bind(plan.now)
            .bind(&plan.delegation_id)
            .bind(&plan.company_id)
            .bind(&plan.task_id)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(missing_delegation().into());
            }
            let tasks = sqlx::query(
                "UPDATE staff_tasks SET version=version+1,updated_at=$1 \
                 WHERE id=$2 AND company_id=$3 AND version=$4",
            )
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if tasks != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.delegate_user_id,
                &plan.task_id,
                plan.version,
                "Task delegation revoked; the accountable assignee resumes ownership.",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn reopen<'a>(
        &'a mut self,
        plan: ReopenTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET state=$1,blocked_reason=NULL,version=version+1,\
                 updated_at=$2 WHERE id=$3 AND company_id=$4 AND version=$5 AND state='completed'",
            )
            .bind(&plan.state)
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.assignee_user_id,
                &plan.task_id,
                plan.version,
                "Task reopened",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.task_id,
                &plan.state,
                plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn reassign<'a>(
        &'a mut self,
        plan: ReassignTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET assignee_user_id=$1,version=version+1,updated_at=$2 \
                 WHERE id=$3 AND company_id=$4 AND version=$5",
            )
            .bind(&plan.assignee_user_id)
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.assignee_user_id,
                &plan.task_id,
                plan.version,
                "Task reassigned to you",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.task_id,
                &plan.state,
                plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn set_project<'a>(
        &'a mut self,
        plan: SetProjectTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET project_id=$1,version=version+1,updated_at=$2 \
                 WHERE id=$3 AND company_id=$4 AND version=$5",
            )
            .bind(&plan.project_id)
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.assignee_user_id,
                &plan.task_id,
                plan.version,
                "Task project updated",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.task_id,
                &plan.state,
                plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn alert_rows<'a>(
        &'a mut self,
        now: i64,
        warning_window_ms: i64,
    ) -> StaffTaskFuture<'a, Vec<AlertTask>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT t.id,t.company_id,t.title,t.due_at,t.version,t.assignee_user_id,\
                 t.creator_user_id,t.project_id,d.delegate_user_id,\
                 (SELECT coalesce(jsonb_agg(DISTINCT user_id),'[]'::jsonb) \
                    FROM (SELECT jsonb_array_elements_text(t.start_approvers_json::jsonb) user_id \
                          UNION SELECT jsonb_array_elements_text(t.completion_approvers_json::jsonb) user_id) u)::text approvers \
                 FROM staff_tasks t \
                 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd \
                   WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' \
                     AND sd.starts_at<=$3 AND sd.expires_at>$3 \
                   ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) d ON TRUE \
                 WHERE t.state NOT IN ('completed','cancelled') AND t.due_at IS NOT NULL \
                   AND t.due_at<=$2 ORDER BY t.due_at,t.id LIMIT $4",
            )
            .bind(now)
            .bind(now + warning_window_ms)
            .bind(now)
            .bind((MAX_ALERTS + 1) as i64)
            .fetch_all(&mut *self.connection)
            .await?;
            let mut tasks = Vec::with_capacity(rows.len());
            for row in rows {
                let raw: Option<String> = row.try_get("approvers")?;
                let approvers = raw
                    .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                    .unwrap_or_default();
                tasks.push(AlertTask {
                    id: row.try_get("id")?,
                    company_id: row.try_get("company_id")?,
                    title: row.try_get("title")?,
                    due_at: row.try_get("due_at")?,
                    version: row.try_get("version")?,
                    assignee_user_id: row.try_get("assignee_user_id")?,
                    creator_user_id: row.try_get("creator_user_id")?,
                    project_id: row.try_get("project_id")?,
                    project_owner_id: None,
                    delegate_user_id: row.try_get("delegate_user_id")?,
                    approvers,
                });
            }
            Ok(tasks)
        })
    }

    fn unblock<'a>(
        &'a mut self,
        plan: UnblockTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET blocked_reason=NULL,version=version+1,\
                 updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4 AND blocked_reason IS NOT NULL",
            )
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.assignee_user_id,
                &plan.task_id,
                plan.version,
                "Task blocker resolved",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.task_id,
                &plan.state,
                plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }

    fn stage_alert<'a>(&'a mut self, plan: AlertPlan) -> StaffTaskFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let inserted = sqlx::query(
                "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
                 record_version,message,created_at) VALUES($1,$2,$3,'staff_task_alert',$4,$5,$6,$7) \
                 ON CONFLICT DO NOTHING",
            )
            .bind(format!(
                "staff-task-alert-{}-{}-{}-{}",
                plan.phase, plan.task_id, plan.version, plan.user_id
            ))
            .bind(&plan.company_id)
            .bind(&plan.user_id)
            .bind(&plan.task_id)
            .bind(plan.version)
            .bind(&plan.message)
            .bind(plan.now)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(inserted == 1)
        })
    }

    fn reschedule<'a>(
        &'a mut self,
        plan: RescheduleTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            require_serializable(self.connection).await?;
            let updated = sqlx::query(
                "UPDATE staff_tasks SET due_at=$1,version=version+1,updated_at=$2 \
                 WHERE id=$3 AND company_id=$4 AND version=$5",
            )
            .bind(plan.due_at)
            .bind(plan.now)
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(plan.version - 1)
            .execute(&mut *self.connection)
            .await
            .map_err(write_error)?
            .rows_affected();
            if updated != 1 {
                return Err(changed());
            }
            notify(
                self.connection,
                plan.key.as_str(),
                &plan.company_id,
                &plan.assignee_user_id,
                &plan.task_id,
                plan.version,
                "Task due date updated",
                plan.now,
            )
            .await?;
            let authority = authority_json(
                &plan.company_id,
                plan.branch_id.as_deref(),
                plan.department_id.as_deref(),
                &plan.actor_id,
                &plan.assignment_id,
            );
            write_ledger(
                self.connection,
                plan.key.as_str(),
                &plan.operation,
                &plan.actor_id,
                &plan.assignment_id,
                &plan.record_id,
                "task",
                plan.version,
                &plan.request_fingerprint,
                &plan.receipt,
                &authority,
                plan.now,
            )
            .await?;
            readback_task(
                self.connection,
                &plan.company_id,
                &plan.task_id,
                &plan.state,
                plan.version,
            )
            .await?;
            Ok(plan.receipt)
        })
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

/// Bounded detail read reused by composition before a command: it validates the
/// caller's unit and returns the exact current owner row, never a fabricated one.
pub async fn read_staff_task(
    connection: &mut PgConnection,
    actor: &StaffTaskActor,
    id: &str,
    now: i64,
) -> Result<Option<TaskRow>, Error> {
    require_serializable(connection).await?;
    read_task(connection, actor, id, now).await
}

/// Task and owner references for a current Records participant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffTaskRecordOrigin {
    pub project_id: Option<String>,
    pub template_id: Option<String>,
    pub post_id: Option<String>,
}

/// Checks Records' task participant predicate within the caller's Holding transaction.
/// Selected Records authority, purchased history and post visibility belong to the caller.
pub async fn read_staff_task_record_origin(
    connection: &mut PgConnection,
    company: &CompanyId,
    task: &RecordId,
    user: &UserId,
) -> Result<Option<StaffTaskRecordOrigin>, Error> {
    require_serializable(connection).await?;
    let now =
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(&mut *connection)
            .await?;
    let Some(source) = crate::adapters::record_source::read_social_task_source(
        connection,
        company,
        task.as_str(),
        user.as_str(),
        now,
    )
    .await?
    else {
        return Ok(None);
    };
    // Records checks membership against the task's project_id. The Social
    // predicate checks against the same-Company Project join instead.
    let participates = source.preview_participant
        || sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM staff_project_members WHERE project_id=$1 AND user_id=$2)",
        )
        .bind(source.project_id.as_deref())
        .bind(user.as_str())
        .fetch_one(connection)
        .await?;
    Ok(participates.then_some(StaffTaskRecordOrigin {
        project_id: source.project_id,
        template_id: source.template_id,
        post_id: source.origin_post_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gated_list_query_filters_project_rows_before_limit() {
        let sql = list_query(false);
        let gate = sql.find("AND t.project_id IS NULL").expect("project gate");
        let subquery_order = sql
            .find("ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1")
            .expect("delegation subquery order by");
        let outer = format!("ORDER BY t.updated_at DESC,t.id LIMIT {}", MAX_LIST + 1);
        let outer_order = sql.find(&outer).expect("outer order by/limit");
        let outer_limit = sql
            .find(&format!("LIMIT {}", MAX_LIST + 1))
            .expect("outer limit");
        assert!(subquery_order < gate);
        assert!(gate < outer_order);
        assert!(gate < outer_limit);
        assert!(sql.contains("($2::text IS NULL OR t.project_id=$2)"));
    }

    #[test]
    fn ungated_list_query_preserves_project_rows() {
        assert!(!list_query(true).contains("AND t.project_id IS NULL"));
    }

    #[test]
    fn inbox_query_scopes_to_assignee_or_active_delegate_before_limit() {
        let sql = inbox_query(false);
        let assignee = sql
            .find("iam_same_person($6,t.assignee_user_id,t.company_id)")
            .expect("assignee predicate");
        let delegate = sql
            .find("iam_same_person($6,sd.delegate_user_id,sd.company_id)")
            .expect("delegate predicate");
        let gate = sql.find("AND t.project_id IS NULL").expect("project gate");
        let outer = format!("ORDER BY t.updated_at DESC,t.id LIMIT {}", MAX_LIST + 1);
        let outer_order = sql.find(&outer).expect("outer order by/limit");
        assert!(assignee < delegate);
        assert!(delegate < gate);
        assert!(gate < outer_order);
        assert!(sql.contains("sd.status='active'"));
        assert!(sql.contains("($2::text IS NULL OR t.project_id=$2)"));
    }

    #[test]
    fn ungated_inbox_query_preserves_project_rows() {
        assert!(!inbox_query(true).contains("AND t.project_id IS NULL"));
    }
}
