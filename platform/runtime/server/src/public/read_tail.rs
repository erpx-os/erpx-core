//! Owner-local facade for the native read-tail SQL contract.
//!
//! Consumers render the frozen shapes on their own unit; no statement text is
//! authored in TypeScript and no relation or predicate is accepted from an
//! untrusted caller.

pub use crate::adapters::read_tail::{
    READ_TAIL_SOURCES_JSON, executive_connection_holding_binding, executive_generation_jobs,
    executive_report_revisions, executive_report_shares, executive_reports, executive_token_active,
    executive_token_by_hash, holding_bindings, jobs_active_holding_bindings,
    jobs_holding_binding_by_id, jobs_usage_holding_bindings, mcp_dashboard_head,
    mcp_dashboard_tail, project_dependency_rows_head, project_owner_or_member,
    project_owner_or_member_column, report_by_id_company, report_by_id_version,
    report_library_join, report_lock, report_revision_by_version, report_revisions_recent,
    report_share_by_id_version, report_share_by_recipient, report_share_for_report_alias,
    report_share_for_user, report_shares_by_id, report_shares_by_report, report_shares_set,
    report_version_guard, runtime_health,
};
