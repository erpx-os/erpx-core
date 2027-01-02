//! Delegating backend for the Projects `[[...path]]` catch-all router:
//! typed sibling delegation plus the composition tasks port.
pub use crate::catchall::adapters_project_catchall_backend::{
    DelegatingProjectsCatchallBackend, ProjectTasksPort,
};
