//! Owner-local facade for the native read-tail SQL contract.
//!
//! Consumers render the frozen shapes on their own unit; no statement text is
//! authored in TypeScript and no relation or predicate is accepted from an
//! untrusted caller.

pub use crate::adapters::read_tail::{
    READ_TAIL_SOURCES_JSON, executive_connection_holding_binding, executive_external_tokens,
    executive_generation_jobs, executive_report_revisions, executive_report_shares,
    executive_reports, executive_token_active, executive_token_by_hash, holding_bindings,
    jobs_active_holding_bindings, jobs_holding_binding_by_id, jobs_usage_holding_bindings,
    project_dependency_rows_head, project_owner_or_member, project_owner_or_member_column,
    report_lock, report_version_guard, runtime_health,
};
