//! Production `BetaTaskCreator` for the collaboration beta post-task
//! routes (`POST /posts/{id}/task`), over Postgres.
//!
//! The collaboration orchestration (`PgBetaBackend::task` and
//! `PgPostTaskBackend::task`) has already resolved the gateway actor,
//! run the readable-post check and the existing-origin shortcut, and
//! parsed the request (`taskSourceSchema` + `taskSchema` on the
//! standalone route; the raw body on the landed beta route). This
//! creator is the operations-owned remainder (TS `saveTaskNative` ->
//! native Staff Work `saveTask`): it parses the `{source, task}` body
//! into a [`SaveTaskCommand`] with the source witness pinned to the
//! path post id, then runs the retained application `save_task`
//! create inside one serializable unit of work over
//! [`PgStaffTasks`]. The record id is `task-post-{postId}` (the
//! source-aware derivation in `domain::staff_tasks::task_record_id`,
//! TS `staff-tasks.ts` parity), the operation is `task.create`, and
//! the reply is the `{id, state, version}` receipt the beta route
//! forwards verbatim.
//!
//! Cross-owner facts (active staff, project, workflow route and the
//! collaboration source binding) stay behind the established
//! [`StaffTaskFactDelegates`] seam, which composition already mounts
//! for Staff Work (`StaffWorkFactDelegates`). Composition therefore
//! supplies only a [`BetaTaskSourceFactory`]: how to build the
//! [`StaffTaskActor`] from the beta gateway actor and how to build
//! the per-call delegates for that actor/`now`. This crate never
//! fabricates those facts; with `FailClosedStaffTaskFactDelegates`
//! the create refuses with the named `TASK_*_SOURCE_REQUIRED` code.
use crate::adapters::staff_task_sources::{PgStaffTaskSources, StaffTaskFactDelegates};
use crate::adapters::staff_tasks::PgStaffTasks;
use crate::application::staff_tasks::save_task;
use crate::domain::staff_tasks::{SaveTaskCommand, StaffTaskActor};
use erpx_collaboration_server::public::beta_http::{
    BetaActor, BetaTaskCreator, BetaTaskCreatorFuture,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::Arc;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TASK_UNAVAILABLE",
        "Staff Work tasks are unavailable.",
    )
}

/// Composition seam for [`PgBetaTaskCreator`]: the per-request
/// authority and cross-owner delegates `save_task` needs, neither of
/// which the beta gateway headers carry on their own.
pub trait BetaTaskSourceFactory: Send + Sync + 'static {
    type Delegates: StaffTaskFactDelegates;

    /// Build the Staff Work actor for one beta gateway actor. The
    /// gateway already authenticated the request; composition maps
    /// its work-context/permissions policy here.
    fn actor(&self, actor: &BetaActor, now: i64) -> Result<StaffTaskActor, BusinessError>;

    /// Build the cross-owner delegates for one create attempt
    /// (a fresh instance per serializable retry, as `save_task`
    /// lends the unit through `&mut self` delegate calls).
    fn delegates(&self, actor: &StaffTaskActor, now: i64) -> Self::Delegates;
}

/// Postgres `BetaTaskCreator` over the retained Staff Work command.
pub struct PgBetaTaskCreator<F: BetaTaskSourceFactory> {
    pool: DatabasePool,
    factory: Arc<F>,
}

impl<F: BetaTaskSourceFactory> PgBetaTaskCreator<F> {
    pub fn new(pool: DatabasePool, factory: F) -> Self {
        Self {
            pool,
            factory: Arc::new(factory),
        }
    }
}

/// Parse the beta `{source, task}` body into the operations command.
/// The source `postId` is pinned to the path post id (TS spread
/// semantics: `{...input.source, postId: id}`), so a body naming a
/// different post cannot bind this task's origin to another post. A
/// flattened command body (task fields at the top level, `source`
/// nested) is accepted as the second shape.
pub fn beta_task_command(input: &Value, post_id: &str) -> Result<SaveTaskCommand, BusinessError> {
    let failure = || invalid("The task request is invalid.");
    let task = input.get("task").unwrap_or(input);
    let Some(mut task_object) = task.as_object().cloned() else {
        return Err(failure());
    };
    let Some(mut source_object) = input
        .get("source")
        .and_then(Value::as_object)
        .cloned()
        .or_else(|| {
            task_object
                .get("source")
                .and_then(Value::as_object)
                .cloned()
        })
    else {
        return Err(failure());
    };
    const SOURCE_KEYS: [&str; 5] = [
        "postId",
        "sourceVersion",
        "sourceHash",
        "commentIds",
        "aiDraftId",
    ];
    let mut source_object: serde_json::Map<String, Value> = SOURCE_KEYS
        .iter()
        .filter_map(|key| source_object.remove(*key).map(|value| (key.to_string(), value)))
        .collect();
    source_object.insert("postId".to_owned(), json!(post_id));
    task_object.insert("source".to_owned(), Value::Object(source_object));
    // Zod strips unknown keys; keep only the command fields so a body
    // carrying route metadata still parses as TS `taskSchema` did.
    const COMMAND_KEYS: [&str; 10] = [
        "title",
        "description",
        "assigneeUserId",
        "projectId",
        "startApprovers",
        "completionApprovers",
        "dueAt",
        "expectedVersion",
        "reason",
        "source",
    ];
    let object: serde_json::Map<String, Value> = COMMAND_KEYS
        .iter()
        .filter_map(|key| task_object.remove(*key).map(|value| (key.to_string(), value)))
        .collect();
    serde_json::from_value(Value::Object(object)).map_err(|_| failure())
}

impl<F: BetaTaskSourceFactory> BetaTaskCreator for PgBetaTaskCreator<F> {
    fn create_task<'a>(
        &'a self,
        actor: &'a BetaActor,
        post_id: &'a str,
        key: &'a str,
        input: Value,
        now: i64,
    ) -> BetaTaskCreatorFuture<'a, Value> {
        Box::pin(async move {
            let command = beta_task_command(&input, post_id)?;
            let staff_actor = self.factory.actor(actor, now)?;
            let key = key.to_owned();
            let factory = self.factory.clone();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let receipt = unit
                .run(TransactionOptions::default(), move |connection| {
                    let factory = factory.clone();
                    let actor = staff_actor.clone();
                    let command = command.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let mut repository = PgStaffTasks::new(connection);
                        let mut sources = PgStaffTaskSources::new(factory.delegates(&actor, now));
                        save_task(
                            &actor,
                            &mut repository,
                            &mut sources,
                            None,
                            &command,
                            &key,
                            false,
                            now,
                        )
                        .await
                    })
                })
                .await;
            match receipt {
                Ok(receipt) => Ok(json!({
                    "id": receipt.id,
                    "state": receipt.state,
                    "version": receipt.version,
                })),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::staff_tasks::task_record_id;
    use serde_json::json;

    fn body() -> Value {
        json!({
            "source": {
                "postId": "other-post",
                "sourceVersion": 3,
                "sourceHash": "a".repeat(64),
                "commentIds": ["c1"],
                "aiDraftId": null
            },
            "task": {
                "title": "Follow up",
                "description": "Call the hotel.",
                "assigneeUserId": "u1",
                "projectId": null,
                "startApprovers": [],
                "completionApprovers": [],
                "dueAt": null,
                "expectedVersion": 1,
                "reason": ""
            }
        })
    }

    #[test]
    fn parses_nested_body_and_pins_source_post_to_path() {
        let command = beta_task_command(&body(), "p1").expect("valid body");
        assert_eq!(command.title, "Follow up");
        assert_eq!(command.assignee_user_id, "u1");
        let source = command.source.as_ref().expect("source witness");
        assert_eq!(source.post_id, "p1");
        assert_eq!(source.source_version, 3);
        assert_eq!(source.comment_ids, vec!["c1".to_owned()]);
        // TS record id for a sourced create.
        assert_eq!(task_record_id(&command, "key-1", None), "task-post-p1");
    }

    #[test]
    fn parses_flattened_command_body() {
        let mut flattened = body()["task"].clone();
        flattened["source"] = body()["source"].clone();
        let command = beta_task_command(&flattened, "p9").expect("flattened body");
        assert_eq!(command.source.expect("source").post_id, "p9");
    }

    #[test]
    fn rejects_missing_source_and_non_object_task() {
        let missing = json!({"task": {"title": "Follow up", "assigneeUserId": "u1"}});
        assert_eq!(
            beta_task_command(&missing, "p1").unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let wrong = json!({"source": {"sourceVersion": 1}, "task": "x"});
        assert_eq!(
            beta_task_command(&wrong, "p1").unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }
}
