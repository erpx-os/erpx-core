//! Native Staff Work task/alert use cases.
//!
//! Every command is validated against the current selected actor and canonical
//! People/Projects/Collaboration/Workflow facts supplied by their public ports.
//! The repository owns one serializable transaction, the receipt/audit/outbox
//! ledger and owner rows. A replay is valid only when the key, operation,
//! record, request fingerprint and selected scope all agree.
use crate::domain::staff_tasks::{
    ActiveDelegation, ApprovalView, AttachmentRow, DecisionFact, DelegateTaskCommand,
    DelegationHistoryRow, MAX_ALERTS, MAX_LIST, ReassignTaskCommand, ReopenTaskCommand,
    RescheduleTaskCommand,
    RevokeTaskDelegationCommand, SaveTaskCommand, SetProjectTaskCommand,
    StaffTaskActor, StaffTaskAlertResult, StoredTaskReceipt, TaskAccessFacts, TaskAction,
    TaskDetail, TaskReceipt, TaskRow, TaskScope, TaskSourceWitness, TaskTimelineRow,
    TransitionPlan, TransitionTaskCommand, UnblockTaskCommand, can_attach, can_configure,
    delegation_active, delegation_record_id, delegation_required,
    fingerprint_json, idempotency_conflict, incomplete_receipt, invalid_receipt, is_assigned,
    missing_delegation, permitted_actions, plan_transition, require_scope, scope_mismatch,
    task_access_denied, task_not_found, task_record_id,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type StaffTaskFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct StaffFact {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}
#[derive(Clone, Debug)]
pub struct ProjectFact {
    pub owner_user_id: String,
    pub title: String,
}
#[derive(Clone, Debug)]
pub struct PostFact {
    pub id: String,
    pub author_id: String,
}
#[derive(Clone, Debug)]
pub struct RouteFact {
    pub blocked_reason: Option<String>,
}
#[derive(Clone, Debug)]
pub struct DelegationFact {
    pub id: String,
    pub delegate_user_id: String,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct SaveTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    /// Task owner/creator. Manual runs use the selected actor; a scheduled
    /// occurrence keeps the published template creator.
    pub creator_user_id: String,
    pub assignment_id: String,
    pub input: SaveTaskCommand,
    pub due_at: Option<i64>,
    pub state: String,
    pub version: i64,
    pub revision: bool,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
    /// Ledger authority is the selected actor scope, which may differ from the
    /// occurrence/task scope for a routine template.
    pub authority_branch_id: Option<String>,
    pub authority_department_id: Option<String>,
    /// Routine occurrence snapshot. Ordinary save/revise leaves every field
    /// empty; `routine.run` supplies the published template identity and the
    /// blocked/notification facts computed before this owner write.
    pub template_id: Option<String>,
    pub template_version: Option<i64>,
    pub schedule_id: Option<String>,
    pub occurrence_at: Option<i64>,
    pub blocked_reason: Option<String>,
    pub notification: Option<String>,
    pub creator_notification: Option<String>,
    /// `routine.run` always creates the occurrence row. A command key can never
    /// reuse a different actor's `task-${key}` row through the update branch.
    pub insert_only: bool,
    /// The scheduled occurrence journals its own `routine.occurrence` audit and
    /// `task.generated` outbox rows; it must not add a second command receipt.
    pub write_ledger: bool,
}

/// Internal write variant for the owner task insert. `Standard` preserves the
/// retained `task.create`/`task.update`/`task.revise` command. `Routine` is the
/// manual `routine.run` occurrence create and never updates an existing row.
#[derive(Clone, Debug)]
pub enum SaveTaskMode {
    Standard,
    Routine(Box<RoutineTaskWrite>),
}

/// Template snapshot and retained occurrence facts supplied by the routine run
/// use case. Route/project validation already happened there; this struct is
/// not request authority.
#[derive(Clone, Debug)]
pub struct RoutineTaskWrite {
    pub template_id: String,
    pub template_version: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub state: String,
    pub blocked_reason: Option<String>,
    pub notification: String,
    pub creator_notification: Option<String>,
    pub open_start_approval: bool,
    pub request_fingerprint: String,
    /// Task owner/creator. A manual run is the selected actor; a scheduled
    /// occurrence retains the published template creator.
    pub creator_user_id: String,
    /// Explicit task row id for a scheduled occurrence. A manual run keeps the
    /// retained `task-${key}` id.
    pub record_id: Option<String>,
    pub schedule_id: Option<String>,
    pub occurrence_at: Option<i64>,
    /// Scheduled occurrences carry the already-computed epoch-millisecond due
    /// instant instead of re-parsing an ISO request value.
    pub due_at_millis: Option<i64>,
    /// A scheduled occurrence is admitted by its captured authorization, not
    /// by a live request; the retained generator never required write/read
    /// permissions or the creator's active-staff fact.
    pub require_write: bool,
    pub require_current_staff: bool,
    /// Manual `routine.run` keeps the standard command ledger; a scheduled
    /// occurrence journals only the generator audit/outbox rows.
    pub write_ledger: bool,
}
#[derive(Clone, Debug)]
pub struct TransitionTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub input: TransitionTaskCommand,
    pub row: TaskRow,
    pub plan: TransitionPlan,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}
#[derive(Clone, Debug)]
pub struct DelegateTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub delegation_id: String,
    pub delegate_user_id: String,
    pub expires_at: i64,
    pub reason: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}
#[derive(Clone, Debug)]
pub struct RevokeDelegationPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub delegation_id: String,
    pub delegate_user_id: String,
    pub reason: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}
#[derive(Clone, Debug)]
pub struct ReassignTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub assignee_user_id: String,
    pub state: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}
#[derive(Clone, Debug)]
pub struct AlertPlan {
    pub company_id: String,
    pub task_id: String,
    pub user_id: String,
    pub message: String,
    pub phase: &'static str,
    pub version: i64,
    pub now: i64,
}
#[derive(Clone, Debug)]
pub struct RescheduleTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub assignee_user_id: String,
    pub due_at: Option<i64>,
    pub state: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}

#[derive(Clone, Debug)]
pub struct ReopenTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub assignee_user_id: String,
    pub state: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}

#[derive(Clone, Debug)]
pub struct UnblockTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub assignee_user_id: String,
    pub state: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}

#[derive(Clone, Debug)]
pub struct SetProjectTaskPlan {
    pub key: CommandKey,
    pub operation: String,
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub task_id: String,
    pub project_id: Option<String>,
    pub assignee_user_id: String,
    pub state: String,
    pub version: i64,
    pub now: i64,
    pub request_fingerprint: String,
    pub receipt: TaskReceipt,
}
/// Owner persistence boundary. Implementations must use the caller's retained
/// serializable unit and write the command receipt, audit/outbox and owner rows
/// atomically. A key may never commit a second time.
pub trait StaffTaskRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Lend the caller's retained serializable unit to [`StaffTaskSources`] for
    /// one fact call.
    ///
    /// A real adapter always returns its own unit, so People/Projects/
    /// Collaboration/Files/Workflow facts resolve inside the same transaction
    /// the owner rows and ledger are written to. `None` exists only for
    /// owner-local fakes that answer facts without SQL; a composition delegate
    /// refuses when the unit is absent instead of fabricating a fact. The
    /// borrow ends when the source future completes, so the application keeps
    /// using the repository between fact reads and never holds two `&mut` to
    /// the transaction.
    fn connection(&mut self) -> Option<&mut sqlx::PgConnection>;
    fn stored_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> StaffTaskFuture<'a, Option<StoredTaskReceipt>, Self::Error>;
    fn task<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        id: &'a str,
        now: i64,
    ) -> StaffTaskFuture<'a, Option<TaskRow>, Self::Error>;
    fn list<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        project_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, Vec<TaskRow>, Self::Error>;
    fn inbox<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        project_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, Vec<TaskRow>, Self::Error> {
        let _ = (actor, project_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_INBOX_REQUIRED",
                "Staff Work requires the assigned inbox query, which this repository has not mounted.",
            )
            .into())
        })
    }
    fn delegation<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
        delegation_id: &'a str,
        now: i64,
    ) -> StaffTaskFuture<'a, Option<DelegationFact>, Self::Error>;
    fn delegation_history<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<DelegationHistoryRow>, Self::Error>;
    fn timeline<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<TaskTimelineRow>, Self::Error> {
        let _ = (company_id, task_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_TIMELINE_REQUIRED",
                "Staff Work requires the persisted task timeline query, which this repository has not mounted.",
            )
            .into())
        })
    }
    fn save<'a>(&'a mut self, plan: SaveTaskPlan) -> StaffTaskFuture<'a, TaskReceipt, Self::Error>;
    fn transition<'a>(
        &'a mut self,
        plan: TransitionTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error>;
    fn delegate<'a>(
        &'a mut self,
        plan: DelegateTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error>;
    fn revoke<'a>(
        &'a mut self,
        plan: RevokeDelegationPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error>;
    fn reassign<'a>(
        &'a mut self,
        plan: ReassignTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        let _ = plan;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_REASSIGN_REQUIRED",
                "Staff Work requires the persisted task reassign command, which this repository has not mounted.",
            )
            .into())
        })
    }
    fn alert_rows<'a>(
        &'a mut self,
        now: i64,
        warning_window_ms: i64,
    ) -> StaffTaskFuture<'a, Vec<crate::domain::staff_tasks::AlertTask>, Self::Error>;
    fn stage_alert<'a>(&'a mut self, plan: AlertPlan) -> StaffTaskFuture<'a, bool, Self::Error>;
    fn reopen<'a>(
        &'a mut self,
        plan: ReopenTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        let _ = plan;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_REOPEN_REQUIRED",
                "Staff Work requires the persisted task reopen command, which this repository has not mounted.",
            )
            .into())
        })
    }
    fn unblock<'a>(
        &'a mut self,
        plan: UnblockTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        let _ = plan;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_UNBLOCK_REQUIRED",
                "Staff Work requires the persisted task unblock command, which this repository has not mounted.",
            )
            .into())
        })
    }
    fn set_project<'a>(
        &'a mut self,
        plan: SetProjectTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        let _ = plan;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_SET_PROJECT_REQUIRED",
                "Staff Work requires the persisted task project command, which this repository has not mounted.",
            )
            .into())
        })
    }
    fn reschedule<'a>(
        &'a mut self,
        plan: RescheduleTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        let _ = plan;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_RESCHEDULE_REQUIRED",
                "Staff Work requires the persisted task reschedule command, which this repository has not mounted.",
            )
            .into())
        })
    }
}

/// Current cross-owner facts and effects. None of these implementations live in
/// this crate: composition binds the owning People, Projects, Collaboration,
/// Files, PMS feature and Workflow ports. A missing fact is a refusal, never a
/// silent default.
pub trait StaffTaskSources: Send {
    type Error: From<BusinessError> + Send;
    fn active_staff<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<StaffFact>, Self::Error>;
    fn project<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
        project_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<ProjectFact>, Self::Error>;
    fn same_person<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, Self::Error>;
    fn same_person_between<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
        user_a: &'a str,
        user_b: &'a str,
    ) -> StaffTaskFuture<'a, bool, Self::Error>;
    fn readable_post<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        post_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<PostFact>, Self::Error>;
    /// Collaboration: bind the reviewed post source to the saved task inside
    /// the caller's retained transaction.
    fn bind_task_source<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        task_id: &'a str,
        key: &'a str,
        witness: &'a TaskSourceWitness,
    ) -> StaffTaskFuture<'a, (), Self::Error>;
    #[allow(clippy::too_many_arguments)]
    fn task_route<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        scope: &'a TaskScope,
        creator_user_id: &'a str,
        assignee_user_id: &'a str,
        phase: &'a str,
        approvers: &'a [String],
        service_task: bool,
    ) -> StaffTaskFuture<'a, RouteFact, Self::Error>;
    fn approval_view<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        task: &'a TaskRow,
    ) -> StaffTaskFuture<'a, ApprovalView, Self::Error>;
    fn open_approval<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        key: &'a str,
        task: &'a TaskRow,
        phase: &'a str,
        route: &'a RouteFact,
        version: i64,
    ) -> StaffTaskFuture<'a, (), Self::Error>;
    fn prepare_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        key: &'a str,
        task: &'a TaskRow,
        approve: bool,
        note: &'a str,
        expected_version: i64,
    ) -> StaffTaskFuture<'a, DecisionFact, Self::Error>;
    fn close_approvals<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        key: &'a str,
        task_id: &'a str,
        reason: &'a str,
        expected_version: i64,
    ) -> StaffTaskFuture<'a, (), Self::Error>;
    fn attachments<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<AttachmentRow>, Self::Error>;
    fn bind_task_evidence<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        task: &'a TaskRow,
        key: &'a str,
        attachment_set_ids: &'a [String],
        now: i64,
    ) -> StaffTaskFuture<'a, (), Self::Error> {
        let _ = (unit, actor, task, key, attachment_set_ids, now);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_FILES_EVIDENCE_BINDING_REQUIRED",
                "Staff Work requires the current Files evidence-binding port, which composition has not mounted.",
            )
            .into())
        })
    }
    fn person_name<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<String>, Self::Error>;
    fn feature_enabled<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        company_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, Self::Error>;
}

pub(crate) fn replay(
    stored: Option<StoredTaskReceipt>,
    operation: &str,
    record_id: &str,
    request_fingerprint: &str,
    actor: &StaffTaskActor,
) -> Result<Option<TaskReceipt>, BusinessError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    if stored.operation != operation
        || stored.record_id != record_id
        || stored.request_fingerprint != request_fingerprint
        || stored.company_id != actor.company_id
        || scope_mismatch(&actor.branch_id, &stored.branch_id)
        || scope_mismatch(&actor.department_id, &stored.department_id)
        || stored.actor_id != actor.user_id
    {
        return Err(idempotency_conflict());
    }
    let Some(result) = stored.result_json else {
        return Err(incomplete_receipt());
    };
    let receipt: TaskReceipt = serde_json::from_str(&result).map_err(|_| invalid_receipt())?;
    if receipt.id.is_empty() || receipt.version < 1 || receipt.state.is_empty() {
        return Err(invalid_receipt());
    }
    Ok(Some(receipt))
}

fn check_receipt(
    receipt: TaskReceipt,
    record_id: &str,
    state: &str,
    version: i64,
) -> Result<TaskReceipt, BusinessError> {
    if receipt.id != record_id || receipt.state != state || receipt.version != version {
        return Err(invalid_receipt());
    }
    Ok(receipt)
}

async fn facts<R, S>(
    actor: &StaffTaskActor,
    row: &TaskRow,
    repository: &mut R,
    sources: &mut S,
) -> Result<TaskAccessFacts, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    let same_creator = sources
        .same_person(repository.connection(), actor, &row.creator_user_id)
        .await?;
    let same_assignee = sources
        .same_person(repository.connection(), actor, &row.assignee_user_id)
        .await?;
    let same_delegate = match row.active_delegate_user_id.as_deref() {
        Some(user) => {
            sources
                .same_person(repository.connection(), actor, user)
                .await?
        }
        None => false,
    };
    let (same_project_owner, project_member) = match row.project_id.as_deref() {
        Some(project_id) => match sources
            .project(repository.connection(), &actor.company_id, project_id)
            .await?
        {
            Some(project) => (
                sources
                    .same_person(repository.connection(), actor, &project.owner_user_id)
                    .await?,
                false,
            ),
            None => (false, false),
        },
        None => (false, false),
    };
    let approver = {
        let users = row.approvers()?;
        let mut found = false;
        for user in users {
            if sources
                .same_person(repository.connection(), actor, &user)
                .await?
            {
                found = true;
                break;
            }
        }
        found
    };
    Ok(TaskAccessFacts {
        same_creator,
        same_assignee,
        same_delegate,
        same_project_owner,
        approver,
        project_member,
    })
}

async fn require_visible<R, S>(
    actor: &StaffTaskActor,
    row: &TaskRow,
    repository: &mut R,
    sources: &mut S,
) -> Result<TaskAccessFacts, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    require_scope(actor, row)?;
    let facts = facts(actor, row, repository, sources).await?;
    if !facts.can_read() {
        return Err(task_not_found().into());
    }
    Ok(facts)
}

async fn require_manage<R, S>(
    actor: &StaffTaskActor,
    row: &TaskRow,
    repository: &mut R,
    sources: &mut S,
) -> Result<TaskAccessFacts, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    let facts = require_visible(actor, row, repository, sources).await?;
    if !can_configure(&facts) {
        return Err(task_access_denied().into());
    }
    Ok(facts)
}

pub async fn list_tasks<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    project_id: Option<&str>,
    now: i64,
) -> Result<Vec<TaskRow>, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    visible_tasks(actor, repository, sources, project_id, now, false).await
}

pub async fn assigned_tasks<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    project_id: Option<&str>,
    now: i64,
) -> Result<Vec<TaskRow>, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    visible_tasks(actor, repository, sources, project_id, now, true).await
}

async fn visible_tasks<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    project_id: Option<&str>,
    now: i64,
    assigned_only: bool,
) -> Result<Vec<TaskRow>, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_read(now)?;
    if let Some(project_id) = project_id {
        crate::domain::field_policy::identifier(project_id)?;
    }
    let rows = if assigned_only {
        repository.inbox(actor, project_id).await?
    } else {
        repository.list(actor, project_id).await?
    };
    let mut visible = Vec::new();
    for row in rows {
        if row.company_id != actor.company_id
            || scope_mismatch(&actor.branch_id, &row.branch_id)
            || scope_mismatch(&actor.department_id, &row.department_id)
        {
            continue;
        }
        let access = facts(actor, &row, repository, sources).await?;
        if access.can_read() && (!assigned_only || is_assigned(&access)) {
            // Retained `listTasks` source filter (TS staff-tasks.ts:75-76):
            // a collaboration-sourced row whose post is no longer readable
            // by this actor is skipped exactly like a 404 `readablePost`;
            // any other source error propagates.
            if let Some(post_id) = row.source_post_id.as_deref() {
                let fact = sources
                    .readable_post(repository.connection(), actor, post_id)
                    .await?;
                if fact.is_none() {
                    continue;
                }
            }
            visible.push(row);
        }
        if visible.len() == MAX_LIST {
            break;
        }
    }
    Ok(visible)
}

/// Decorated staff-task work rows for Work Projection: the retained
/// `listTasks` visibility read, then per row the retained
/// `taskWorkState` facts (approval view, route-phase blocked
/// reasons for non-terminal rows, permitted actions) plus the
/// assignee/project display names. A `Forbidden`/`NotFound` read
/// refusal (no `records.read` / no `operations` module) returns an
/// empty queue; a stale context propagates. Source-row readability
/// is applied by `list_tasks` exactly as retained `listTasks` (rows
/// whose collaboration post is unreadable are skipped; other source
/// errors propagate), and the route-phase `service_task` flag is the
/// retained `!!source_post_id` derivation.
pub async fn staff_task_work_rows<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    now: i64,
) -> Result<Vec<crate::domain::staff_tasks::StaffTaskWorkRow>, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    match actor.require_read(now) {
        Ok(()) => {}
        Err(error)
            if matches!(
                error.kind,
                erpx_platform_shared_server::public::FailureKind::Forbidden
                    | erpx_platform_shared_server::public::FailureKind::NotFound
            ) =>
        {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error.into()),
    }
    let rows = list_tasks(actor, repository, sources, None, now).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let access = facts(actor, &row, repository, sources).await?;
        let approval = sources
            .approval_view(repository.connection(), actor, &row)
            .await?;
        let mut blocked = approval
            .blocked_reason
            .clone()
            .or_else(|| row.blocked_reason.clone());
        if !row.is_terminal() {
            let phases: &[&str] = match row.state.as_str() {
                "draft" => &["start", "completion"],
                "ready" | "in_progress" | "rework" | "start_approval" => &["completion"],
                _ => &[],
            };
            for phase in phases {
                if blocked.is_some() {
                    break;
                }
                let approvers = if *phase == "start" {
                    row.start_approvers()?
                } else {
                    row.completion_approvers()?
                };
                let route = sources
                    .task_route(
                        repository.connection(),
                        &row.scope(),
                        &row.creator_user_id,
                        &row.assignee_user_id,
                        phase,
                        &approvers,
                        row.is_service_task(),
                    )
                    .await?;
                blocked = route.blocked_reason;
            }
        }
        let assignee_name = sources
            .person_name(
                repository.connection(),
                &actor.company_id,
                &row.assignee_user_id,
            )
            .await?
            .unwrap_or_else(|| row.assignee_user_id.clone());
        let project_title = match row.project_id.as_deref() {
            Some(project_id) => sources
                .project(repository.connection(), &actor.company_id, project_id)
                .await?
                .map(|project| project.title),
            None => None,
        };
        out.push(crate::domain::staff_tasks::staff_task_work_row(
            &row,
            &access,
            &approval,
            blocked,
            assignee_name,
            project_title,
        )?);
    }
    Ok(out)
}

pub async fn task_detail<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    now: i64,
) -> Result<TaskDetail, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_read(now)?;
    crate::domain::field_policy::identifier(id)?;
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    let access = require_visible(actor, &row, repository, sources).await?;
    // Retained `getTask` source guard (TS staff-tasks.ts:207-208): an
    // unreadable collaboration source post refuses the detail read with
    // the same 404 `readablePost` raises; other source errors propagate.
    if let Some(post_id) = row.source_post_id.as_deref() {
        let fact = sources
            .readable_post(repository.connection(), actor, post_id)
            .await?;
        if fact.is_none() {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "POST_NOT_FOUND",
                "This post is unavailable.",
            )
            .into());
        }
    }
    let approval = sources
        .approval_view(repository.connection(), actor, &row)
        .await?;
    let blocked = approval
        .blocked_reason
        .clone()
        .or_else(|| row.blocked_reason.clone());
    let permitted_actions = permitted_actions(&row, &access, Some(&approval), blocked.as_deref())?;
    let delegation = match row.active_delegation_id.as_deref() {
        Some(delegation_id) => {
            let delegate_user_id = row.active_delegate_user_id.clone().unwrap_or_default();
            let delegate_name = match row.active_delegate_name.clone() {
                Some(name) if !name.is_empty() => name,
                _ => sources
                    .person_name(
                        repository.connection(),
                        &actor.company_id,
                        &delegate_user_id,
                    )
                    .await?
                    .unwrap_or_else(|| delegate_user_id.clone()),
            };
            Some(ActiveDelegation {
                id: delegation_id.to_owned(),
                delegate_user_id,
                delegate_name,
                expires_at: row.active_delegate_expires_at.unwrap_or_default(),
                reason: row.active_delegate_reason.clone().unwrap_or_default(),
                version: row.active_delegate_version.unwrap_or(1),
            })
        }
        None => None,
    };
    let mut delegation_history = repository.delegation_history(&actor.company_id, id).await?;
    for history in &mut delegation_history {
        if let Some(name) = sources
            .person_name(
                repository.connection(),
                &actor.company_id,
                &history.delegate_name,
            )
            .await?
        {
            history.delegate_name = name;
        }
        if let Some(name) = sources
            .person_name(
                repository.connection(),
                &actor.company_id,
                &history.delegator_name,
            )
            .await?
        {
            history.delegator_name = name;
        }
    }
    let attachments = sources
        .attachments(repository.connection(), actor, id)
        .await?;
    Ok(TaskDetail {
        task: row,
        approval,
        permitted_actions,
        blocked_reason: blocked,
        delegation,
        delegation_history,
        attachments,
    })
}

pub async fn task_timeline<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    now: i64,
) -> Result<Vec<TaskTimelineRow>, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_read(now)?;
    crate::domain::field_policy::identifier(id)?;
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_visible(actor, &row, repository, sources).await?;
    if let Some(post_id) = row.source_post_id.as_deref() {
        let fact = sources
            .readable_post(repository.connection(), actor, post_id)
            .await?;
        if fact.is_none() {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "POST_NOT_FOUND",
                "This post is unavailable.",
            )
            .into());
        }
    }
    let mut timeline = repository.timeline(&actor.company_id, id).await?;
    for entry in &mut timeline {
        if let Some(name) = sources
            .person_name(
                repository.connection(),
                &actor.company_id,
                &entry.actor_user_id,
            )
            .await?
        {
            entry.actor_name = name;
        }
    }
    Ok(timeline)
}

#[allow(clippy::too_many_arguments)]
pub async fn save_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: Option<&str>,
    input: &SaveTaskCommand,
    key: &str,
    revision: bool,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    save_task_mode(
        actor,
        repository,
        sources,
        id,
        input,
        key,
        revision,
        now,
        SaveTaskMode::Standard,
    )
    .await
}

/// Shared Staff Work task create/update path. `Standard` is the retained
/// save/revise command; `Routine` is the manual `routine.run` occurrence create.
#[allow(clippy::too_many_arguments)]
pub async fn save_task_mode<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: Option<&str>,
    input: &SaveTaskCommand,
    key: &str,
    revision: bool,
    now: i64,
    mode: SaveTaskMode,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    input.validate()?;
    let routine = match &mode {
        SaveTaskMode::Standard => None,
        SaveTaskMode::Routine(value) => Some(value),
    };
    if routine.is_none_or(|routine| routine.require_write) {
        actor.require_write(now)?;
    }
    if let Some(id) = id {
        crate::domain::field_policy::identifier(id)?;
    }
    let key = CommandKey::new(key)?;
    let record_id = match routine {
        Some(routine) => routine
            .record_id
            .clone()
            .unwrap_or_else(|| format!("task-{}", key.as_str())),
        None => task_record_id(input, key.as_str(), id),
    };
    let operation = match routine {
        Some(_) => "routine.run",
        None if revision => "task.revise",
        None if id.is_some() => "task.update",
        None => "task.create",
    };
    let fingerprint = match routine {
        Some(routine) => routine.request_fingerprint.clone(),
        None => fingerprint_json(operation, &record_id, input)?,
    };
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        &record_id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let current = if routine.is_some() {
        None
    } else {
        match id {
            Some(id) => Some(
                repository
                    .task(actor, id, now)
                    .await?
                    .ok_or_else(task_not_found)?,
            ),
            None => None,
        }
    };
    if let Some(current) = current.as_ref() {
        let facts = require_manage(actor, current, repository, sources).await?;
        let _ = facts;
        let was_reviewed = !current.is_ordinary()?;
        if was_reviewed && input.is_ordinary() {
            return Err(BusinessError::invalid(
                "TASK_REVIEW_REQUIRED",
                "A reviewed task must keep at least one approval step.",
            )
            .into());
        }
        if revision && !input.is_ordinary() && input.reason.trim().is_empty() {
            return Err(BusinessError::invalid(
                "REVISION_REASON_REQUIRED",
                "Explain the material revision; approvals will restart.",
            )
            .into());
        }
    }
    if revision && id.is_none() {
        return Err(BusinessError::invalid("TASK_NOT_FOUND", "Choose the task to revise.").into());
    }
    if let Some(routine) = routine {
        if routine.require_current_staff {
            let _staff = sources
                .active_staff(repository.connection(), &actor.company_id, &actor.user_id)
                .await?
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "TASK_STAFF_REQUIRED",
                        "Choose a current active staff member.",
                    )
                })?;
        }
        let version = 1;
        let approval_key = key.as_str().to_owned();
        let due_at = match routine.due_at_millis {
            Some(due_at) => Some(due_at),
            None => input.due_millis()?,
        };
        let receipt = repository
            .save(SaveTaskPlan {
                key,
                operation: operation.into(),
                record_id: record_id.clone(),
                company_id: actor.company_id.clone(),
                branch_id: routine.branch_id.clone(),
                department_id: routine.department_id.clone(),
                actor_id: actor.user_id.clone(),
                creator_user_id: routine.creator_user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                input: input.clone(),
                due_at,
                state: routine.state.clone(),
                version,
                revision: false,
                now,
                request_fingerprint: fingerprint,
                receipt: TaskReceipt::new(record_id.clone(), routine.state.as_str(), version),
                authority_branch_id: actor.branch_id.clone(),
                authority_department_id: actor.department_id.clone(),
                template_id: Some(routine.template_id.clone()),
                template_version: Some(routine.template_version),
                schedule_id: routine.schedule_id.clone(),
                occurrence_at: routine.occurrence_at,
                blocked_reason: routine.blocked_reason.clone(),
                notification: Some(routine.notification.clone()),
                creator_notification: routine.creator_notification.clone(),
                insert_only: true,
                write_ledger: routine.write_ledger,
            })
            .await?;
        if routine.open_start_approval {
            let row = routine_task_row(routine, &record_id, actor, input, version, now)?;
            sources
                .open_approval(
                    repository.connection(),
                    &approval_key,
                    &row,
                    "start",
                    &RouteFact {
                        blocked_reason: None,
                    },
                    version,
                )
                .await?;
        }
        return check_receipt(receipt, &record_id, &routine.state, version).map_err(Into::into);
    }
    let creator = current
        .as_ref()
        .map(|row| row.creator_user_id.as_str())
        .unwrap_or(actor.user_id.as_str());
    let staff = sources
        .active_staff(repository.connection(), &actor.company_id, &actor.user_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Forbidden,
                "TASK_STAFF_REQUIRED",
                "Choose a current active staff member.",
            )
        })?;
    sources
        .active_staff(
            repository.connection(),
            &actor.company_id,
            &input.assignee_user_id,
        )
        .await?
        .ok_or_else(|| {
            BusinessError::invalid(
                "TASK_ASSIGNEE_INVALID",
                "Choose a current active staff member as the assignee.",
            )
        })?;
    if let Some(project_id) = input.project_id.as_deref() {
        sources
            .project(repository.connection(), &actor.company_id, project_id)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "TASK_PROJECT_NOT_FOUND",
                    "Project not found.",
                )
            })?;
    }
    let scope = TaskScope {
        company_id: actor.company_id.clone(),
        branch_id: current
            .as_ref()
            .and_then(|row| row.branch_id.clone())
            .or_else(|| staff.branch_id.clone()),
        department_id: current
            .as_ref()
            .and_then(|row| row.department_id.clone())
            .or_else(|| staff.department_id.clone()),
    };
    // Retained `saveTask` derivation (TS staff-tasks.ts:150):
    // `!!(source || current?.source_post_id)`.
    let service_task = input.source.is_some()
        || current
            .as_ref()
            .is_some_and(|row| row.is_service_task());
    let phases = [
        ("start", input.start_approvers.as_slice()),
        ("completion", input.completion_approvers.as_slice()),
    ];
    for (phase, approvers) in phases {
        let route = sources
            .task_route(
                repository.connection(),
                &scope,
                creator,
                &input.assignee_user_id,
                phase,
                approvers,
                service_task,
            )
            .await?;
        if let Some(_blocked) = route.blocked_reason {
            return Err(BusinessError::invalid(
                "TASK_ROUTE_INVALID",
                "The approval route is invalid for the selected scope.",
            )
            .into());
        }
    }
    let state = if input.is_ordinary() {
        "ready"
    } else {
        "draft"
    };
    let version = current
        .as_ref()
        .map(|_row| input.expected_version + 1)
        .unwrap_or(1);
    if let Some(current) = current.as_ref()
        && current.version != input.expected_version
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    let branch_id = current
        .as_ref()
        .and_then(|row| row.branch_id.clone())
        .or_else(|| staff.branch_id.clone());
    let department_id = current
        .as_ref()
        .and_then(|row| row.department_id.clone())
        .or_else(|| staff.department_id.clone());
    let source_key = key.as_str().to_owned();
    let receipt = repository
        .save(SaveTaskPlan {
            key,
            operation: operation.into(),
            record_id: record_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: branch_id.clone(),
            department_id: department_id.clone(),
            actor_id: actor.user_id.clone(),
            creator_user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            input: input.clone(),
            due_at: input.due_millis()?,
            state: state.into(),
            version,
            revision,
            now,
            request_fingerprint: fingerprint,
            receipt: TaskReceipt::new(record_id.clone(), state, version),
            authority_branch_id: branch_id.clone(),
            authority_department_id: department_id.clone(),
            template_id: None,
            template_version: None,
            schedule_id: None,
            occurrence_at: None,
            blocked_reason: None,
            notification: None,
            creator_notification: None,
            insert_only: false,
            write_ledger: true,
        })
        .await?;
    if let Some(witness) = input.source.as_ref() {
        sources
            .bind_task_source(
                repository.connection(),
                actor,
                &record_id,
                &source_key,
                witness,
            )
            .await?;
    }
    check_receipt(receipt, &record_id, state, version).map_err(Into::into)
}

fn routine_task_row(
    routine: &RoutineTaskWrite,
    record_id: &str,
    actor: &StaffTaskActor,
    input: &SaveTaskCommand,
    version: i64,
    now: i64,
) -> Result<TaskRow, BusinessError> {
    Ok(TaskRow {
        id: record_id.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: routine.branch_id.clone(),
        department_id: routine.department_id.clone(),
        title: input.title.trim().into(),
        description: input.description.trim().into(),
        creator_user_id: routine.creator_user_id.clone(),
        assignee_user_id: input.assignee_user_id.clone(),
        due_at: routine.due_at_millis.or(input.due_millis()?),
        project_id: input.project_id.clone(),
        source_post_id: None,
        start_approvers_json: serde_json::to_string(&input.start_approvers).map_err(|_| {
            BusinessError::invalid("TASK_FIELDS_INVALID", "The approval route is invalid.")
        })?,
        completion_approvers_json: serde_json::to_string(&input.completion_approvers).map_err(
            |_| BusinessError::invalid("TASK_FIELDS_INVALID", "The approval route is invalid."),
        )?,
        state: routine.state.clone(),
        blocked_reason: routine.blocked_reason.clone(),
        revision: 1,
        version,
        template_id: Some(routine.template_id.clone()),
        template_version: Some(routine.template_version),
        schedule_id: routine.schedule_id.clone(),
        occurrence_at: routine.occurrence_at,
        completion_note: String::new(),
        active_delegation_id: None,
        active_delegate_user_id: None,
        active_delegate_name: None,
        active_delegate_expires_at: None,
        active_delegate_reason: None,
        active_delegate_version: None,
        created_at: now,
        updated_at: now,
    })
}

pub async fn transition_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &TransitionTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = format!("task.{}", input.action.as_str());
    let fingerprint = fingerprint_json(&operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        &operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    let facts = require_visible(actor, &row, repository, sources).await?;
    let approval = sources
        .approval_view(repository.connection(), actor, &row)
        .await?;
    if row.is_terminal() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_TERMINAL",
            "Completed or cancelled tasks cannot be changed.",
        )
        .into());
    }
    let permitted = permitted_actions(
        &row,
        &facts,
        Some(&approval),
        approval
            .blocked_reason
            .as_deref()
            .or(row.blocked_reason.as_deref()),
    )?;
    if !permitted.iter().any(|value| value == input.action.as_str()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "TASK_ACTION_UNAVAILABLE",
            "This action is unavailable for this participant and task state.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    let mut decision = None;
    match input.action {
        TaskAction::Submit | TaskAction::Complete => {
            let approvers = if input.action == TaskAction::Submit {
                row.start_approvers()?
            } else {
                row.completion_approvers()?
            };
            if !approvers.is_empty() {
                let phase = if input.action == TaskAction::Submit {
                    "start"
                } else {
                    "completion"
                };
                let route = sources
                    .task_route(
                        repository.connection(),
                        &row.scope(),
                        &row.creator_user_id,
                        &row.assignee_user_id,
                        phase,
                        &approvers,
                        false,
                    )
                    .await?;
                if let Some(_blocked) = route.blocked_reason {
                    return Err(BusinessError::invalid(
                        "TASK_ROUTE_INVALID",
                        "The approval route is invalid for the selected scope.",
                    )
                    .into());
                }
                sources
                    .open_approval(
                        repository.connection(),
                        key.as_str(),
                        &row,
                        phase,
                        &route,
                        input.expected_version + 1,
                    )
                    .await?;
            }
        }
        TaskAction::Approve | TaskAction::Reject => {
            decision = Some(
                sources
                    .prepare_decision(
                        repository.connection(),
                        key.as_str(),
                        &row,
                        input.action == TaskAction::Approve,
                        &input.note,
                        input.expected_version,
                    )
                    .await?,
            );
        }
        TaskAction::Cancel => {
            sources
                .close_approvals(
                    repository.connection(),
                    key.as_str(),
                    id,
                    &input.note,
                    input.expected_version,
                )
                .await?;
        }
        TaskAction::Start | TaskAction::SaveProgress => {}
    }
    let plan = plan_transition(&row, input, &facts, Some(&approval), decision.as_ref())?;
    if !input.attachment_set_ids.is_empty() {
        sources
            .bind_task_evidence(
                repository.connection(),
                actor,
                &row,
                key.as_str(),
                &input.attachment_set_ids,
                now,
            )
            .await?;
    }
    let state = plan.state;
    let version = plan.version;
    let receipt = repository
        .transition(TransitionTaskPlan {
            key,
            operation,
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            input: input.clone(),
            row,
            plan,
            now,
            request_fingerprint: fingerprint,
            receipt: TaskReceipt::new(id, state, version),
        })
        .await?;
    check_receipt(receipt, id, state, version).map_err(Into::into)
}

pub async fn delegate_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &DelegateTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    let expires_at = input.validate(now)?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.delegate";
    let fingerprint = fingerprint_json(operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    let facts = require_visible(actor, &row, repository, sources).await?;
    if !can_configure(&facts) {
        return Err(delegation_required().into());
    }
    if row.is_terminal() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_TERMINAL",
            "Completed or cancelled tasks cannot be delegated.",
        )
        .into());
    }
    if row.active_delegation_id.is_some() {
        return Err(delegation_active().into());
    }
    if sources
        .same_person(repository.connection(), actor, &input.delegate_user_id)
        .await?
        || sources
            .same_person_between(
                repository.connection(),
                &actor.company_id,
                &input.delegate_user_id,
                &row.assignee_user_id,
            )
            .await?
    {
        return Err(BusinessError::invalid(
            "TASK_DELEGATE_INVALID",
            "Choose a different active staff member as the temporary delegate.",
        )
        .into());
    }
    if row
        .approvers()?
        .iter()
        .any(|user| user == &input.delegate_user_id)
    {
        return Err(BusinessError::invalid(
            "TASK_DELEGATE_INDEPENDENCE",
            "A configured approver cannot also receive temporary task ownership.",
        )
        .into());
    }
    sources
        .active_staff(
            repository.connection(),
            &actor.company_id,
            &input.delegate_user_id,
        )
        .await?
        .ok_or_else(|| {
            BusinessError::invalid(
                "TASK_DELEGATE_INVALID",
                "Choose a current active staff member as the delegate.",
            )
        })?;
    let delegation_id = delegation_record_id(key.as_str());
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, "delegated", version);
    let committed = repository
        .delegate(DelegateTaskPlan {
            key,
            operation: operation.into(),
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            delegation_id,
            delegate_user_id: input.delegate_user_id.clone(),
            expires_at,
            reason: input.reason.trim().into(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, "delegated", version).map_err(Into::into)
}

pub async fn revoke_task_delegation<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &RevokeTaskDelegationCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.delegate-revoke";
    let record_id = format!("{id}:{}", input.delegation_id);
    let fingerprint = fingerprint_json(operation, &record_id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        &record_id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_manage(actor, &row, repository, sources).await?;
    let delegation = repository
        .delegation(&actor.company_id, id, &input.delegation_id, now)
        .await?
        .ok_or_else(missing_delegation)?;
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, "revoked", version);
    let committed = repository
        .revoke(RevokeDelegationPlan {
            key,
            operation: operation.into(),
            record_id: record_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            delegation_id: delegation.id,
            delegate_user_id: delegation.delegate_user_id,
            reason: input.reason.trim().into(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, "revoked", version).map_err(Into::into)
}

pub async fn reassign_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &ReassignTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.reassign";
    let fingerprint = fingerprint_json(operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_manage(actor, &row, repository, sources).await?;
    if row.is_terminal() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_TERMINAL",
            "Completed or cancelled tasks cannot be changed.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    if sources
        .same_person_between(
            repository.connection(),
            &actor.company_id,
            &input.assignee_user_id,
            &row.assignee_user_id,
        )
        .await?
    {
        return Err(BusinessError::invalid(
            "TASK_REASSIGN_INVALID",
            "Choose a different active staff member as the assignee.",
        )
        .into());
    }
    if row
        .approvers()?
        .iter()
        .any(|user| user == &input.assignee_user_id)
    {
        return Err(BusinessError::invalid(
            "TASK_REASSIGN_INDEPENDENCE",
            "A configured approver cannot also receive this task.",
        )
        .into());
    }
    sources
        .active_staff(
            repository.connection(),
            &actor.company_id,
            &input.assignee_user_id,
        )
        .await?
        .ok_or_else(|| {
            BusinessError::invalid(
                "TASK_ASSIGNEE_INVALID",
                "Choose a current active staff member as the assignee.",
            )
        })?;
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, row.state.as_str(), version);
    let committed = repository
        .reassign(ReassignTaskPlan {
            key,
            operation: operation.into(),
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            assignee_user_id: input.assignee_user_id.clone(),
            state: row.state.clone(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, &row.state, version).map_err(Into::into)
}

pub async fn escalate_staff_tasks<R, S>(
    repository: &mut R,
    sources: &mut S,
    now: i64,
    warning_window_ms: i64,
) -> Result<StaffTaskAlertResult, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    if !(0..=7 * 86_400_000).contains(&warning_window_ms) {
        return Err(BusinessError::invalid(
            "TASK_ALERT_WINDOW_INVALID",
            "Use a bounded task alert window.",
        )
        .into());
    }
    let rows = repository.alert_rows(now, warning_window_ms).await?;
    if rows.len() > MAX_ALERTS {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "TASK_ALERT_LIMIT",
            "The task alert cohort exceeds its bounded read.",
        )
        .into());
    }
    let mut due_soon = 0;
    let mut overdue = 0;
    for mut task in rows {
        if !sources
            .feature_enabled(repository.connection(), &task.company_id)
            .await?
        {
            continue;
        }
        if task.project_owner_id.is_none()
            && let Some(project_id) = task.project_id.clone()
        {
            task.project_owner_id = sources
                .project(repository.connection(), &task.company_id, &project_id)
                .await?
                .map(|project| project.owner_user_id);
        }
        let is_overdue = task.due_at < now;
        let phase = if is_overdue { "overdue" } else { "due-soon" };
        let message = if is_overdue {
            format!(
                "Task overdue: {}. Follow up or escalate the owner.",
                task.title
            )
        } else {
            format!("Task due within 24 hours: {}.", task.title)
        };
        let mut recipients = vec![task.assignee_user_id.clone()];
        if let Some(delegate) = task.delegate_user_id.clone() {
            recipients.push(delegate);
        }
        if is_overdue {
            recipients.push(task.creator_user_id.clone());
            if let Some(owner) = task.project_owner_id.clone() {
                recipients.push(owner);
            }
        }
        recipients.extend(task.approvers.iter().cloned());
        recipients.sort();
        recipients.dedup();
        recipients.retain(|user| !user.is_empty());
        for user_id in recipients {
            let inserted = repository
                .stage_alert(AlertPlan {
                    company_id: task.company_id.clone(),
                    task_id: task.id.clone(),
                    user_id,
                    message: message.clone(),
                    phase,
                    version: task.version,
                    now,
                })
                .await?;
            if inserted {
                if is_overdue {
                    overdue += 1;
                } else {
                    due_soon += 1;
                }
            }
        }
    }
    Ok(StaffTaskAlertResult { due_soon, overdue })
}

pub async fn set_project_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &SetProjectTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.set_project";
    let fingerprint = fingerprint_json(operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_manage(actor, &row, repository, sources).await?;
    if row.is_terminal() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_TERMINAL",
            "Completed or cancelled tasks cannot be changed.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    if row.project_id == input.project_id {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_PROJECT_INVALID",
            "Choose a different project for this task.",
        )
        .into());
    }
    if let Some(project_id) = input.project_id.as_deref() {
        sources
            .project(repository.connection(), &actor.company_id, project_id)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "TASK_PROJECT_NOT_FOUND",
                    "Project not found.",
                )
            })?;
    }
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, row.state.as_str(), version);
    let committed = repository
        .set_project(SetProjectTaskPlan {
            key,
            operation: operation.into(),
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            project_id: input.project_id.clone(),
            assignee_user_id: row.assignee_user_id.clone(),
            state: row.state.clone(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, &row.state, version).map_err(Into::into)
}

pub async fn unblock_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &UnblockTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.unblock";
    let fingerprint = fingerprint_json(operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_manage(actor, &row, repository, sources).await?;
    if row.is_terminal() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_TERMINAL",
            "Completed or cancelled tasks cannot be changed.",
        )
        .into());
    }
    if row
        .blocked_reason
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_UNBLOCK_INVALID",
            "Only a blocked task can be unblocked.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    if let Some(project_id) = row.project_id.as_deref() {
        sources
            .project(repository.connection(), &actor.company_id, project_id)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "TASK_PROJECT_NOT_FOUND",
                    "Project not found.",
                )
            })?;
    }
    let approval = sources
        .approval_view(repository.connection(), actor, &row)
        .await?;
    if approval.blocked_reason.is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_BLOCKER_UNRESOLVED",
            "The task is still blocked by an unresolved dependency.",
        )
        .into());
    }
    let phases: &[&str] = match row.state.as_str() {
        "draft" => &["start", "completion"],
        "ready" | "in_progress" | "rework" | "start_approval" => &["completion"],
        _ => &[],
    };
    for phase in phases {
        let approvers = if *phase == "start" {
            row.start_approvers()?
        } else {
            row.completion_approvers()?
        };
        let route = sources
            .task_route(
                repository.connection(),
                &row.scope(),
                &row.creator_user_id,
                &row.assignee_user_id,
                phase,
                &approvers,
                row.is_service_task(),
            )
            .await?;
        if route.blocked_reason.is_some() {
            return Err(BusinessError::invalid(
                "TASK_ROUTE_INVALID",
                "The approval route is invalid for the selected scope.",
            )
            .into());
        }
    }
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, row.state.as_str(), version);
    let committed = repository
        .unblock(UnblockTaskPlan {
            key,
            operation: operation.into(),
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            assignee_user_id: row.assignee_user_id.clone(),
            state: row.state.clone(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, &row.state, version).map_err(Into::into)
}


pub async fn reschedule_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &RescheduleTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    let due_at = input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.reschedule";
    let fingerprint = fingerprint_json(operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_manage(actor, &row, repository, sources).await?;
    if row.is_terminal() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_TERMINAL",
            "Completed or cancelled tasks cannot be changed.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    if due_at.is_none()
        && (!row.start_approvers()?.is_empty() || !row.completion_approvers()?.is_empty())
    {
        return Err(BusinessError::invalid(
            "TASK_DUE_REQUIRED",
            "Set a due date for work that requires approval.",
        )
        .into());
    }
    if due_at == row.due_at {
        return Err(BusinessError::invalid(
            "TASK_DUE_INVALID",
            "Choose a different due date for this task.",
        )
        .into());
    }
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, row.state.as_str(), version);
    let committed = repository
        .reschedule(RescheduleTaskPlan {
            key,
            operation: operation.into(),
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            assignee_user_id: row.assignee_user_id.clone(),
            due_at,
            state: row.state.clone(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, &row.state, version).map_err(Into::into)
}

pub async fn reopen_task<R, S>(
    actor: &StaffTaskActor,
    repository: &mut R,
    sources: &mut S,
    id: &str,
    input: &ReopenTaskCommand,
    key: &str,
    now: i64,
) -> Result<TaskReceipt, R::Error>
where
    R: StaffTaskRepository,
    S: StaffTaskSources,
    R::Error: From<S::Error> + From<BusinessError>,
{
    actor.require_write(now)?;
    input.validate()?;
    crate::domain::field_policy::identifier(id)?;
    let key = CommandKey::new(key)?;
    let operation = "task.reopen";
    let fingerprint = fingerprint_json(operation, id, input)?;
    if let Some(receipt) = replay(
        repository.stored_receipt(key.as_str()).await?,
        operation,
        id,
        &fingerprint,
        actor,
    )? {
        return Ok(receipt);
    }
    let row = repository
        .task(actor, id, now)
        .await?
        .ok_or_else(task_not_found)?;
    require_manage(actor, &row, repository, sources).await?;
    if row.state != "completed" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_REOPEN_INVALID",
            "Only a completed task can be reopened.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TASK_VERSION_CHANGED",
            "The task changed. Reload it and review again.",
        )
        .into());
    }
    let version = input.expected_version + 1;
    let receipt = TaskReceipt::new(id, "in_progress", version);
    let committed = repository
        .reopen(ReopenTaskPlan {
            key,
            operation: operation.into(),
            record_id: id.to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            actor_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            task_id: id.to_owned(),
            assignee_user_id: row.assignee_user_id.clone(),
            state: "in_progress".into(),
            version,
            now,
            request_fingerprint: fingerprint,
            receipt,
        })
        .await?;
    check_receipt(committed, id, "in_progress", version).map_err(Into::into)
}

pub fn can_attach_task(task: &TaskRow, facts: &TaskAccessFacts) -> Result<bool, BusinessError> {
    can_attach(task, facts)
}
pub fn task_is_assigned(facts: &TaskAccessFacts) -> bool {
    is_assigned(facts)
}
