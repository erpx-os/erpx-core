//! Native PMS package-obligation settlement fragments consumed by the
//! cross-owner TypeScript adapters. The frozen statements live in the
//! Rust-owned JSON contract; TypeScript reads the same contract through its
//! adapters and carries no statement token for these fragments.
pub use crate::adapters::package_obligation_fragments::{
    PACKAGE_OBLIGATION_FRAGMENTS_JSON, pms_addon_linen_accounts, pms_addon_linen_payments,
    pms_addon_linen_postings, pms_addon_linen_required_postings, pms_addon_linen_stock_moves,
    pms_addon_pos_accounts, pms_addon_pos_payments, pms_addon_pos_postings,
    pms_addon_pos_required_postings, pms_addon_pos_stock_moves, pms_package_clearing,
    pms_package_payments, pms_package_postings, pms_package_properties,
    pms_package_room_charges, pms_package_stock_moves,
};
