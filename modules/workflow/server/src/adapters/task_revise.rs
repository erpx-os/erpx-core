//! Native Workflow `task.revise` command over the command ledger for draft tasks.
use crate::adapters::postgres_commands::{
    CommandOutcome, PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use crate::application::commands::CommandActor;
use crate::domain::{
    command_json::CommandJson,
    task_revise::{TaskReviseInput, TaskRevisePlan, TaskReviseTaskRow, plan_task_revise},
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, IdentifierSource,
};
use sqlx::{PgConnection, Row};
use std::future::Future;

type Error = PgTransactionError<BusinessError>;

fn readback_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TASK_REVISE_READBACK_INVALID",
        "The task revision was not persisted as expected.",
    )
}

pub trait TaskReviseEligibility: Send {
    fn can_revise(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        task: &TaskReviseTaskRow,
    ) -> impl Future<Output = Result<bool, Error>> + Send;
}

/// Owner-local default: only the task creator configures a draft. Composition
/// may widen this to the project owner through its own eligibility port.
#[derive(Default)]
pub struct CreatorReviseEligibility;

impl TaskReviseEligibility for CreatorReviseEligibility {
    fn can_revise(
        &mut self,
        _connection: &mut PgConnection,
        actor: &CommandActor,
        task: &TaskReviseTaskRow,
    ) -> impl Future<Output = Result<bool, Error>> + Send {
        let allowed = actor.user_id.as_str() == task.creator_user_id;
        async move { Ok(allowed) }
    }
}

async fn read_task(
    connection: &mut PgConnection,
    id: &str,
    company: &CompanyId,
) -> Result<TaskReviseTaskRow, Error> {
    let row = sqlx::query(
        "SELECT id,company_id,title,description,assignee_user_id,project_id,\
         start_approvers_json,completion_approvers_json,due_at,state,version,creator_user_id \
         FROM staff_tasks WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| {
        BusinessError::new(FailureKind::NotFound, "TASK_NOT_FOUND", "Task not found.")
    })?;
    Ok(TaskReviseTaskRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        project_id: row.try_get("project_id")?,
        start_approvers_json: row.try_get("start_approvers_json")?,
        completion_approvers_json: row.try_get("completion_approvers_json")?,
        due_at: row.try_get("due_at")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        creator_user_id: row.try_get("creator_user_id")?,
    })
}

async fn read_instances(
    connection: &mut PgConnection,
    task_id: &str,
    company: &CompanyId,
) -> Result<Vec<String>, Error> {
    let rows = sqlx::query(
        "SELECT id FROM approval_instances WHERE record_type='task' \
         AND record_id=$1 AND company_id=$2 \
         AND state IN ('pending','blocked','approved') ORDER BY insertion_order FOR UPDATE",
    )
    .bind(task_id)
    .bind(company.as_str())
    .fetch_all(&mut *connection)
    .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in &rows {
        ids.push(row.try_get("id")?);
    }
    Ok(ids)
}

fn version_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TASK_VERSION_CHANGED",
        "The task changed; reload before revising.",
    )
}

struct Prepared {
    plan: TaskRevisePlan,
    expected_version: i64,
    instances: Vec<String>,
    reason: String,
}

pub struct TaskReviseEffects<'a, E: TaskReviseEligibility, C: Clock> {
    pub company: CompanyId,
    pub eligibility: &'a mut E,
    pub clock: &'a C,
    prepared: Option<Prepared>,
}

impl<E: TaskReviseEligibility, C: Clock + Sync> PgOwnerCommandEffects
    for TaskReviseEffects<'_, E, C>
{
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let task = read_task(connection, &command.record_id, &self.company).await?;
        let _ = read_instances(connection, &task.id, &self.company).await?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let input = TaskReviseInput::parse(command.input.as_str())?;
        if command.operation != "task.revise" {
            return Err(BusinessError::invalid(
                "COMMAND_DESCRIPTOR_INVALID",
                "The task revision command does not match its action.",
            )
            .into());
        }
        let task = read_task(connection, &command.record_id, &actor.company_id).await?;
        let instances = read_instances(connection, &task.id, &actor.company_id).await?;
        let can_revise = self
            .eligibility
            .can_revise(connection, actor, &task)
            .await?;
        let plan = plan_task_revise(&input, &task, can_revise)?;
        let result = serde_json::json!({
            "id": plan.task_id,
            "state": plan.state,
            "version": plan.version,
        });
        let result = CommandJson::parse(&result.to_string())?;
        self.prepared = Some(Prepared {
            plan,
            expected_version: input.expected_version,
            instances,
            reason: input.reason.clone(),
        });
        Ok(WorkflowOutput {
            version: input.expected_version + 1,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(readback_invalid)?;
        let now = self.clock.now().get();
        let changed = sqlx::query(
            "UPDATE staff_tasks SET title=$1,description=$2,assignee_user_id=$3,project_id=$4,\
             start_approvers_json=$5,completion_approvers_json=$6,due_at=$7,state=$8,\
             version=version+1,updated_at=$9 WHERE id=$10 AND version=$11",
        )
        .bind(&prepared.plan.title)
        .bind(&prepared.plan.description)
        .bind(&prepared.plan.assignee_user_id)
        .bind(&prepared.plan.project_id)
        .bind(&prepared.plan.start_approvers_json)
        .bind(&prepared.plan.completion_approvers_json)
        .bind(prepared.plan.due_at)
        .bind(&prepared.plan.state)
        .bind(now)
        .bind(&prepared.plan.task_id)
        .bind(prepared.expected_version)
        .execute(&mut *connection)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(version_changed().into());
        }
        if !prepared.instances.is_empty() {
            let closed = sqlx::query(
                "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$1 \
                 WHERE record_type='task' AND record_id=$2 AND company_id=$3 \
                 AND state IN ('pending','blocked','approved')",
            )
            .bind(now)
            .bind(&prepared.plan.task_id)
            .bind(actor.company_id.as_str())
            .execute(&mut *connection)
            .await?;
            if closed.rows_affected() as usize != prepared.instances.len() {
                return Err(version_changed().into());
            }
            for instance in &prepared.instances {
                sqlx::query(
                    "INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,\
                     reviewed_version,command_id,created_at) \
                     VALUES($1,$2,'revise',$3,$4,$5,$6,$7)",
                )
                .bind(format!("{}-{}", command.key, instance))
                .bind(instance)
                .bind(actor.user_id.as_str())
                .bind(&prepared.reason)
                .bind(prepared.expected_version)
                .bind(&command.key)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _actor: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(readback_invalid)?;
        let row: (
            String,
            String,
            String,
            Option<String>,
            String,
            String,
            Option<i64>,
            String,
            i64,
        ) = sqlx::query_as(
            "SELECT title,description,assignee_user_id,project_id,start_approvers_json,\
             completion_approvers_json,due_at,state,version FROM staff_tasks WHERE id=$1",
        )
        .bind(&prepared.plan.task_id)
        .fetch_one(&mut *connection)
        .await?;
        if row
            != (
                prepared.plan.title.clone(),
                prepared.plan.description.clone(),
                prepared.plan.assignee_user_id.clone(),
                prepared.plan.project_id.clone(),
                prepared.plan.start_approvers_json.clone(),
                prepared.plan.completion_approvers_json.clone(),
                prepared.plan.due_at,
                prepared.plan.state.clone(),
                prepared.plan.version,
            )
        {
            return Err(readback_invalid().into());
        }
        let decisions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_decisions WHERE command_id=$1 AND action='revise'",
        )
        .bind(&command.key)
        .fetch_one(&mut *connection)
        .await?;
        if decisions as usize != prepared.instances.len() {
            return Err(readback_invalid().into());
        }
        for instance in &prepared.instances {
            let state: String =
                sqlx::query_scalar("SELECT state FROM approval_instances WHERE id=$1")
                    .bind(instance)
                    .fetch_one(&mut *connection)
                    .await?;
            if state != "superseded" {
                return Err(readback_invalid().into());
            }
        }
        Ok(())
    }
}

pub async fn execute_task_revise<A, C, I, E>(
    company: CompanyId,
    connection: &mut PgConnection,
    authority: &mut A,
    clock: &C,
    identifiers: &mut I,
    eligibility: &mut E,
    command: &WorkflowRequest,
) -> Result<CommandOutcome, Error>
where
    A: crate::adapters::postgres_commands::PgCommandAuthority,
    C: Clock + Sync,
    I: IdentifierSource,
    E: TaskReviseEligibility,
{
    let mut effects = TaskReviseEffects {
        company: company.clone(),
        eligibility,
        clock,
        prepared: None,
    };
    PgCommandLedger::new(company, connection, authority, clock, identifiers)
        .execute(command, &mut effects)
        .await
}
