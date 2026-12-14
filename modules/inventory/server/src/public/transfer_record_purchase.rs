//! Public records-surface enforced transfer-source read scope.
//!
//! Exports the owner port of the retained TypeScript
//! `transferSourceReadScope` records branch
//! (`adapters/transfer-record-purchases.ts`) at enforced commerce
//! mode: the joined `(where, binds)` scope. The commerce mode gate
//! stays caller-side; composition binds this only in enforced mode.
pub use crate::adapters::transfer_record_purchase::{
    TransferRecordActor, transfer_source_read_scope_records_enforced,
};
