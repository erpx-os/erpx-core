//! Native Files wave-1b single axum command router.
pub use crate::adapters::files_wave1b_http::{
    FilesCommandBackend, FilesCommandFuture, FilesCommandPlanFuture, FilesCommandRequest,
    FilesCommandTarget, files_command_router, files_command_router_with_plan_executor,
};
