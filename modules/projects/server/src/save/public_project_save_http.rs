//! Owner-local HTTP ingress for native Projects create/edit commands.
pub use crate::save::adapters_project_save_http::{
    ProjectSaveHttpBackend, ProjectSaveHttpFuture, ProjectSaveHttpRequest,
    ProjectSaveHttpResponse, ProjectSaveHttpTarget, project_save_router,
};
