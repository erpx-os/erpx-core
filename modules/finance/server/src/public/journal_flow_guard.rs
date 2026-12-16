//! Owner-local legacy-journal fence for Workflow flow reads.
//!
//! Composition binds `require_journal_flow_read` against the
//! Workflow `JournalFlowGuard` port for `journal` records.
pub use crate::adapters::journal_flow_guard::require_journal_flow_read;
