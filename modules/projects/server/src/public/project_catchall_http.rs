//! Native Projects `[[...path]]` catch-all HTTP ingress.
pub use crate::adapters::project_catchall_http::{
    ProjectsCatchallBackend, ProjectsCatchallCommandKind, ProjectsCatchallCommandRequest,
    ProjectsCatchallFuture, ProjectsCatchallReadKind, ProjectsCatchallReadRequest,
    ProjectsCatchallTarget, projects_catchall_router,
};
