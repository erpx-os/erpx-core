//! Native Projects read-projection contract consumed by the delegated
//! adapters. The frozen fragments live in Rust-owned JSON; TypeScript reads
//! the same contract through its native port and carries no fragment token.
pub use crate::read::adapters_project_read_projections::{
    allocation_sum, dependency_rows_head, owner_or_member, task_member,
    PROJECT_READ_PROJECTIONS_JSON,
};
