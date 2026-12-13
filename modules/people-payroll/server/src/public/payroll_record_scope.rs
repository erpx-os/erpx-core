//! Owner-local Payroll records-surface read scope (records B3).
//!
//! Composition calls [`payroll_source_read_scope_base_records`] for an
//! enforced-mode actor to obtain the `(sql, binds)` fragment
//! `(NOT (module_id='people_payroll' AND ({actualSource})) OR
//! EXISTS({visible}))` over `workspace_records` rows. The retained
//! non-enforced `TRUE` branch and the Expense sub-fragment ANDed by
//! the retained `payrollSourceReadScope` stay with the caller
//! (see the adapter module docs).
pub use crate::adapters::payroll_record_scope::{
    PayrollRecordScopeActor, payroll_record_read_frag, payroll_source_read_scope_base_records,
};
