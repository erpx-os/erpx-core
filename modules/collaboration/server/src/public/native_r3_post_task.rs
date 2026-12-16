//! Native HTTP ingress for `GET posts/{post_id}/task-source` and
//! `POST posts/{post_id}/task`. Composition mounts
//! [`native_r3_post_task_router`] with [`PgPostTaskBackend`] targets,
//! binding the operations task creator through
//! [`PgPostTaskBackend::with_beta_creator`] ([`BetaPostTaskCreator`]);
//! unbound, creation fails closed 503 `BETA_TASK_CREATOR_UNAVAILABLE`.
pub const CONTRACT_VERSION: &str = "collaboration.native_r3_post_task.v1";

pub use crate::adapters::beta_pg::BetaTaskCreator;
pub use crate::adapters::native_r3_post_task::{
    BetaPostTaskCreator, PgPostTaskBackend, PostTaskActor, PostTaskBackend, PostTaskCreateRequest,
    PostTaskCreator, PostTaskHttpState, PostTaskHttpTarget, PostTaskSourceRequest, post_task_actor,
    native_r3_post_task_router,
};
pub use crate::domain::native_r3_post_task::{
    PostTaskInput, PostTaskSource, parse_post_task_input, parse_post_task_source,
    task_creator_input,
};
