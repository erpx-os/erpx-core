//! Owner-local Workforce records-surface read scope (records B19).
//!
//! Composition calls [`workforce_source_read_scope_records`] for an
//! enforced-mode actor to obtain the `(sql, binds)` fragment
//! `(NOT(module_id='people_payroll' AND ({actual})) OR
//! EXISTS({visible}))` over `workspace_records` rows. The retained
//! non-enforced `TRUE` branch and the staff/inbox roster branch stay
//! with the caller (see the adapter module docs).
//!
//! Composition calls [`workforce_record_read_frag`] for the
//! `requireWorkforceWorkspaceRecordRead` point gate to obtain the
//! `(values, runtime_predicate)` pair for a `time` / `leave` /
//! `overtime` kind: values are the retained `src.args` (without the
//! leading `[id, company_id]`, which composition prepends) and the
//! predicate is the raw `${current}) AND (${policy}` string to
//! splice into the unpurchased template selected by
//! [`workforce_record_unpurchased_frag_kind`].
pub use crate::adapters::workforce_record_scope::{
    WorkforceRecordScopeActor, WorkforceRecordScopeAuthority, workforce_record_read_frag,
    workforce_record_unpurchased_frag_kind, workforce_source_read_scope_records,
};
