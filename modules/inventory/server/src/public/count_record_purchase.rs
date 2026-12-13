//! Public records-surface enforced count-source read scope.
//!
//! Exports the owner port of the retained TypeScript
//! `countSourceReadScope` records branch (`adapters/count-record-purchases.ts`)
//! at enforced commerce mode: the joined `(where, binds)` scope plus
//! its disjoint per-kind alternatives. The commerce mode gate stays
//! caller-side; composition binds this only in enforced mode.
pub use crate::adapters::count_record_purchase::{
    CountRecordActor, CountRecordReadScope, count_source_read_scope_records_enforced,
    count_source_read_scope_records_enforced_with_alternatives,
};
