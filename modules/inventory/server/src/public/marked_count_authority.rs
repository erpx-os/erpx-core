//! Owner-local marked initial-physical-stock-count authority/source proof
//! for Workflow flow reads.
//!
//! Composition binds [`MarkedCountAuthorityPort`] alongside the
//! existing `InventoryPurchaseAccessPort` to lift the
//! `FLOW_COUNT_MARKED_PORT_UNAVAILABLE` refusal in
//! [`super::flow_purchase_guard`]; see
//! `adapters/marked_count_authority.rs` for the retained TS contract
//! and the owner-local census. [`PgMarkedCountAuthorityPort`] is the
//! owner-local PG adapter composition binds by default;
//! [`UnavailableMarkedCountAuthorityPort`] stays the fail-closed
//! unbound default.
pub use crate::adapters::marked_count_authority::{
    MarkedCountAuthorityPort, MarkedCountKind, PgMarkedCountAuthorityPort,
    UnavailableMarkedCountAuthorityPort, require_marked_count_flow_read,
};
