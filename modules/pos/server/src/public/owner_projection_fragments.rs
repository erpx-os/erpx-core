//! Native POS owner-projection fragments consumed by the cross-owner
//! TypeScript adapters. The frozen statements live in the Rust-owned JSON
//! contract; TypeScript reads the same contract through its adapters and
//! carries no statement token for these fragments.
pub use crate::adapters::owner_projection_fragments::{
    OWNER_PROJECTION_FRAGMENTS_JSON, finance_bank_pos_cash_available, finance_record_invoice,
    finance_record_journal, finance_record_payment_head, package_settlement_payments,
    package_settlement_postings, package_settlement_reservations, package_settlement_settings,
    platform_pos_settings,
};
