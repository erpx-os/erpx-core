//! Owner-local HTTP ingress for native Projects milestone commands.
pub use crate::commands::adapters_project_commands_http::{
    ProjectCommandHttpFuture, ProjectCommandHttpResponse, ProjectCommandHttpTarget,
    ProjectMilestoneCommandHttpBackend, ProjectMilestoneSaveHttpRequest,
    ProjectMilestoneTransitionHttpRequest, project_milestone_commands_router,
};
