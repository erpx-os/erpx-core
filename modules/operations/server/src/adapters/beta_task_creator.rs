//! DRAFT (r51w30, deep) owner impl for lead integration. Target file:
//! `modules/operations/server/src/adapters/beta_task_creator.rs`.
//! Supersedes r51w09 `operations-beta_task_creator.rs` skeleton with
//! three parity fixes verified at HEAD `997c4e41d10d`:
//! 1. Path `post_id` wins over body `source.postId` (TS `api.ts` task
//!    branch spreads `input.source` then forces `postId: id`).
//! 2. `projectId` present => `422 POST_TASK_PROJECT` (TS
//!    `application/social-task.ts` `taskSourceStatements`); the
//!    generic `save_task` path alone would happily bind a project.
//! 3. Serializable Holding transaction (`SET TRANSACTION ISOLATION
//!    LEVEL SERIALIZABLE` right after `begin()`), because
//!    `PgStaffTasks` and the collaboration source policy both refuse
//!    non-serializable units (`STAFF_TASK_SERIALIZABLE_REQUIRED` /
//!    `SOCIAL_SOURCE_SERIALIZABLE_REQUIRED` at HEAD). The r51w09
//!    `begin()`-only draft would fail closed on every create.
//!
//! Lead wiring (same as r51w09, unchanged):
//! 1. `adapters/mod.rs`: `pub mod beta_task_creator;`
//! 2. `public/staff_tasks.rs`: re-export `BetaTaskSourceFactory`,
//!    `PgBetaTaskCreator`.
//! 3. Composition `posts_beta_bindings.rs` (r51w09 lane) supplies
//!    `BetaTaskSourceFactoryImpl`; apply `composition-bind-fix.txt`
//!    in this lane for the comment-hash correction.

use crate::adapters::staff_task_sources::{PgStaffTaskSources, StaffTaskFactDelegates};
use crate::adapters::staff_tasks::PgStaffTasks;
use crate::application::staff_tasks::save_task;
use crate::domain::staff_tasks::{SaveTaskCommand, StaffTaskActor};
use erpx_collaboration_server::public::beta_http::{
    BetaActor, BetaTaskCreator, BetaTaskCreatorFuture,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Connection as _;

pub trait BetaTaskSourceFactory: Send + Sync {
    type Delegates: StaffTaskFactDelegates;

    fn actor(&self, actor: &BetaActor, now: i64) -> Result<StaffTaskActor, BusinessError>;

    fn delegates(&self, actor: &StaffTaskActor, now: i64) -> Self::Delegates;
}

pub struct PgBetaTaskCreator<F: BetaTaskSourceFactory> {
    pool: DatabasePool,
    factory: F,
}

impl<F: BetaTaskSourceFactory> PgBetaTaskCreator<F> {
    pub fn new(pool: DatabasePool, factory: F) -> Self {
        Self { pool, factory }
    }
}

fn invalid_input() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "VALIDATION_FAILED",
        "Provide a valid task and its post source.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BETA_TASK_CREATOR_UNAVAILABLE",
        "The native beta task creator is unavailable.",
    )
}

fn storage(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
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
            let staff_actor = self.factory.actor(actor, now)?;
            let command: SaveTaskCommand = {
                let task = input.get("task").cloned().ok_or_else(invalid_input)?;
                let mut source = input.get("source").cloned().ok_or_else(invalid_input)?;
                // TS: `{...input.source, postId: id}` — the path id
                // always wins; a forged body postId never binds.
                let source_obj = source.as_object_mut().ok_or_else(invalid_input)?;
                source_obj.insert("postId".to_owned(), Value::String(post_id.to_owned()));
                let mut merged = task.as_object().cloned().ok_or_else(invalid_input)?;
                merged.insert("source".to_owned(), source);
                serde_json::from_value(Value::Object(merged)).map_err(|_| invalid_input())?
            };
            // A post task carries a source witness by construction;
            // reject a witness-less merge instead of creating an
            // unbound task (TS always parses taskSourceSchema here).
            if command.source.is_none() {
                return Err(invalid_input());
            }
            // TS `taskSourceStatements`: post tasks use named
            // participants, never a project.
            if command.project_id.is_some() {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "POST_TASK_PROJECT",
                    "Post tasks use named participants. Remove the project before saving.",
                ));
            }
            let delegates = self.factory.delegates(&staff_actor, now);
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let mut transaction = connection.begin().await.map_err(|_| unavailable())?;
            // PgStaffTasks::save and social_source_policy::ready both
            // require serializable; set it as the first statement.
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *transaction)
                .await
                .map_err(|_| unavailable())?;
            let receipt = {
                let mut repository = PgStaffTasks::new(&mut transaction);
                let mut sources = PgStaffTaskSources::new(delegates);
                save_task(
                    &staff_actor,
                    &mut repository,
                    &mut sources,
                    None,
                    &command,
                    key,
                    false,
                    now,
                )
                .await
                .map_err(storage)?
            };
            transaction.commit().await.map_err(|_| unavailable())?;
            serde_json::to_value(&receipt).map_err(|_| unavailable())
        })
    }
}
