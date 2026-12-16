//! Owning source facts and selected assignment visibility on the caller's unit.
pub const CONTRACT_VERSION: &str = "records.source-facts.v1";
pub use crate::adapters::record_source::{
    CurrentRecordSource, PosSaleReadScope, lock_record_sources, pos_sale_visible_for_assignment,
    read_record_source,
};
