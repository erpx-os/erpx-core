//! Native PMS read-tail fragment heads consumed by the owner-local
//! TypeScript adapters. The frozen texts live in the Rust-owned JSON
//! contract; TypeScript reads the same contract through its adapters and
//! carries no statement token for these fragments.
pub use crate::adapters::read_tail_fragments::{
    READ_TAIL_FRAGMENTS_JSON, crm_guest_join_source, crm_hotel_reservation_with_state,
    crm_hotel_reservation_without_state, pms_import_journal_identity_head,
    pms_invoice_identity_head, pms_journal_identity_head, pms_payment_union_head_identity,
    pms_payment_union_head_identity_alias, pms_payment_union_head_source_image,
    pms_payment_union_tail_identity, pms_payment_union_tail_source_image, pms_postings_projection,
    pms_properties_projection, pms_purchase_clock_head, pms_recipient_from_head,
    pms_record_property_join_head, pms_records_projection, pms_scheduled_active_rollout,
    pms_denied_source_sql, pms_scheduled_feature_eng_wrap, pms_scheduled_feature_exists,
    pms_settled_projection_head, pms_settlement_source_key_head, pms_source_ids_head,
    pms_sources_correction_arm, pms_sources_projection, pms_sources_transfer_arm,
};
