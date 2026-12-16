//! Domain types for the native task projection source read.

/// The row shape returned by the task projection source read.
///
/// It is the owner row that already backs the native caller-unit port
/// `workflow_projection_source`. The route reuses that single owner
/// definition instead of carrying a second copy of the statement.
pub use crate::adapters::workflow_projection_source::TaskProjectionSource as TaskProjectionSourceRow;
