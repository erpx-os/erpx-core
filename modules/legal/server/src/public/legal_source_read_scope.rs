//! Native Legal source read scope for the Records surface (enforced
//! mode). Callers supply the actor facts and the validated scheduled
//! release fragment for `legal_native.company_id`; the owner renders
//! the exact TS fragment and binds.
pub use crate::adapters::legal_source_read_scope::{
    LegalSourceReadActor, legal_source_read_scope,
};
