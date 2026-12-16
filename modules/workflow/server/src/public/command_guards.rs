//! Stable public surface for the native Workflow work-context guard port.
//!
//! Operations batches these owner statements on its own connection; no SQL is
//! accepted from the caller. The statement type is the Workflow owner's shared
//! `WorkflowWave3Statement` (`sql` with retained `?` placeholders plus the
//! positional payload), so it can be batched exactly like other owner writes.

pub use crate::adapters::command_guards::work_context_guards;
pub use crate::domain::workflow_wave3::WorkflowWave3Statement;
