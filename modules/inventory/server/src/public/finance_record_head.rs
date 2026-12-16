//! Native Inventory finance-record contract consumed by delegated read
//! adapters. The frozen journal segments live in Rust-owned JSON;
//! TypeScript reads the same contract and carries no statement token.
pub use crate::adapters::finance_record_head::{
    FINANCE_RECORD_HEAD_SOURCES_JSON, count_journal_segments,
    initial_physical_count_journal_tail_segments, landed_cost_journal_segments,
    sales_quality_count_journal_segments, supply_inventory_terminal_receipts_segments,
    transit_loss_journal_segments,
};
