//! Native POS owner-projection fragments consumed by the cross-owner
//! TypeScript adapters. The frozen statements live in the Rust-owned JSON
//! contract; TypeScript reads the same contract through its adapters and
//! carries no statement token for these fragments.
pub use crate::adapters::owner_projection_fragments::{
    OWNER_PROJECTION_FRAGMENTS_JSON, addon_hotel_fulfillments_source, addon_hotel_payments_source,
    addon_hotel_postings_source, addon_hotel_required_postings_source,
    addon_hotel_reservations_source, addon_hotel_sales_source, addon_hotel_stock_moves_source,
    addon_restaurant_fulfillments_source, addon_restaurant_payments_source,
    addon_restaurant_postings_source, addon_restaurant_required_postings_source,
    addon_restaurant_reservations_source, addon_restaurant_sales_source,
    addon_restaurant_stock_moves_source, finance_bank_pos_cash_available, finance_record_invoice,
    finance_record_journal, finance_record_payment_head, finance_record_payment_source,
    package_settlement_payments,
    package_settlement_postings, package_settlement_reservations, package_settlement_settings,
    platform_pos_settings, record_source_ids_denied,
};
