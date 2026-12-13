//! Native Platform Administration release-predicate string generators.
//! Pure SQL-string rendering for scheduled-feature dispatch; executes
//! nothing and grants nothing.
pub use crate::adapters::release_predicate::{
    ActiveBranchCountOptions, BusinessAcceptanceSetupOptions, RELEASE_PREDICATE_SOURCES_JSON,
    ReleasePredicateTemplates, ReleaseScopeVersion, accepted_predicate_template,
    accepted_release_predicate, accepted_release_predicate_for_scope,
    accepted_release_predicate_with_artifact, active_branch_count_sql,
    business_acceptance_setup_sql, currency_predicate_template, derived_source_exists_sql,
    latest_release_id_sql, latest_release_row_sql, release_acceptance_exists_sql,
    release_acceptance_row_sql, release_acceptance_version_guard_sql, release_currency_predicate,
    release_predicate_templates, release_revision_read_sql, release_revision_table,
    release_table_exists_sql, release_table_exists_sql_with_gap, required_gate_template,
};
