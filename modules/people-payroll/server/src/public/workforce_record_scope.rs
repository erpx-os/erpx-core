//! Owner-local Workforce records-surface read scope (records B19).
//!
//! Composition calls [`workforce_source_read_scope_records`] for an
//! enforced-mode actor to obtain the `(sql, binds)` fragment
//! `(NOT(module_id='people_payroll' AND ({actual})) OR
//! EXISTS({visible}))` over `workspace_records` rows. The retained
//! non-enforced `TRUE` branch and the staff/inbox roster branch stay
//! with the caller (see the adapter module docs).
pub use crate::adapters::workforce_record_scope::{
    WorkforceRecordScopeActor, WorkforceRecordScopeAuthority, workforce_source_read_scope_records,
};
