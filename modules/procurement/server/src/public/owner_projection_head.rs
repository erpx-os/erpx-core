//! Native Procurement owner-projection contract consumed by delegated read
//! adapters. The frozen statements live in Rust-owned JSON; TypeScript reads
//! the same contract and carries no statement token.
pub use crate::adapters::owner_projection_head::{
    procurement_bill_match_receipts_projection, procurement_bill_matches_projection,
    procurement_request_orders_projection, OWNER_PROJECTION_HEAD_SOURCES_JSON,
};
