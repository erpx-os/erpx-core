//! Commerce Quality hold-origin port for Work Projection
//! `quality_hold_rows`: executes the registered
//! `commerce_rd_quality_origin_row` plan on the caller's connection
//! and returns the matched origin kind + witness, or `None` (the
//! quality owner then falls back to `advanced`). Composition adapts
//! [`PgQualityHoldOriginResolver`] onto the quality crate's
//! `QualityOriginResolver` trait (see the adapter module docs for
//! the 1:1 type mapping); this crate carries no quality dependency.
pub use crate::adapters::quality_hold_origin::{
    PgQualityHoldOriginResolver, QualityHoldOriginHit, QualityHoldOriginImage,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "commerce.quality-hold-origin.v1";
