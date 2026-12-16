//! Typed PMS-front attachment routing reads (S6): the three owner reads
//! behind the front `pms_attachment` adapter (`setTarget`, `linkSet`,
//! `upload`) plus their TS guards, guard-ready for composition binding.
pub use crate::adapters::pms_front_attachment_reads::{
    PMS_TARGET_TYPES, PmsLinkSet, PmsSetTarget, PmsUploadFact, is_pms_target_type,
    pms_attachment_link_set, pms_attachment_link_set_on, pms_attachment_set_target,
    pms_attachment_set_target_on, pms_attachment_upload_fact, pms_attachment_upload_fact_on,
    require_pms_link_and_set, require_pms_link_and_set_on, require_pms_link_set,
    require_pms_link_set_on, require_pms_set_target, require_pms_set_target_on,
    require_pms_upload_fact, require_pms_upload_fact_on,
};
