//! Public owner exports for the R3 bare attachment-sets collection
//! contract (generic list + create domain facts).
//!
//! The multi-owner `classify` verdict is owner-local here so the
//! composition backend dispatches by validated `targetType` without
//! duplicating the retained route order. The consolidated axum
//! `router` stays lead-mounted (see the lane report): mounting it
//! beside the existing list registration would duplicate the GET.
pub use crate::domain::native_r3_attachment_sets::{
    COMPONENT_KINDS, MAX_BODY_BYTES, MAX_EXPECTED_VERSION, PATH, SetsRoute, classify, js_len,
    list_filter, query_values, valid_key, valid_origin, valid_slug, validate_create,
};
