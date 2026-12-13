//! Owner-local People records-surface read scope (records B4).
//!
//! Composition calls [`people_source_read_scope_records`] for an
//! enforced-mode actor to obtain the `(sql, binds)` fragment
//! `(NOT(module_id='people_payroll' AND ({baseActual})) OR
//! EXISTS({visible}))` over `workspace_records` rows. The retained
//! non-enforced `TRUE` branch, the staff/inbox branch and the
//! work-surface policy variants stay with the caller (see the
//! adapter module docs).
pub use crate::adapters::people_record_scope::{
    PeopleRecordScopeActor, people_source_read_scope_records,
};
