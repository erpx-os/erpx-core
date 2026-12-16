//! Delegating backend for the Projects `[[...path]]` catch-all router:
//! typed sibling delegation plus the composition tasks port.
pub use crate::adapters::project_catchall_backend::{
    DelegatingProjectsCatchallBackend, ProjectTasksPort,
};
