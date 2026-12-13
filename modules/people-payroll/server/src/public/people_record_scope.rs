//! Owner-local People records-surface read scope (records B4).
//!
//! Composition calls [`people_source_read_scope_records`] for an
//! enforced-mode actor to obtain the `(sql, binds)` fragment
//! `(NOT(module_id='people_payroll' AND ({baseActual})) OR
//! EXISTS({visible}))` over `workspace_records` rows. The retained
//! non-enforced `TRUE` branch, the staff/inbox branch and the
//! work-surface policy variants stay with the caller (see the
//! adapter module docs).
//!
//! Composition also calls [`people_record_read_frag`] for the
//! `requirePeopleWorkspaceRecordRead` point gate to obtain the
//! `(kind, values, runtime_predicate)` triple: `values` are the
//! registered template binds with the fragment binds appended in
//! retained order, and the caller splices `runtime_predicate`
//! into the template via the native-read fragment envelope.
pub use crate::adapters::people_record_scope::{
    PeopleRecordScopeActor, people_record_read_frag, people_source_read_scope_records,
};
