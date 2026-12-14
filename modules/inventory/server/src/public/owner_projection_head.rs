//! Native Inventory owner-projection contract consumed by delegated read
//! adapters. The frozen statements live in Rust-owned JSON; TypeScript reads
//! the same contract and carries no statement token.
pub use crate::adapters::owner_projection_head::{
    OWNER_PROJECTION_HEAD_SOURCES_JSON, commerce_stock_projection, inventory_counts_projection,
    inventory_ledger_projection, inventory_lot_balances_projection, inventory_lots_projection,
    inventory_order_reservations_projection,
};
