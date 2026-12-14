//! Native PMS read-tail fragment heads consumed by the owner-local
//! TypeScript adapters. The frozen texts live in the Rust-owned JSON
//! contract; TypeScript reads the same contract through its adapters and
//! carries no statement token for these fragments.
pub use crate::adapters::read_tail_fragments::{
    READ_TAIL_FRAGMENTS_JSON, crm_hotel_reservation_with_state,
    crm_hotel_reservation_without_state, pms_import_journal_identity_head,
    pms_journal_identity_head, pms_properties_projection, pms_purchase_clock_head,
    pms_recipient_from_head, pms_records_projection,
};
