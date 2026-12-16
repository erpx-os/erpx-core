//! Revision-carrying purchased axes for the Quality per-hold
//! purchase-source preload (`quality_hold_rows`).
//!
//! The revision itself is computed only by the commercial catalogue
//! (`erpx_commercial_server::public::capability_decision::purchased_accesses`);
//! this crate never computes it. Composition pre-resolves that call
//! once per unit over [`QUALITY_PURCHASE_CAPABILITIES`], fills
//! [`CommerceQualityAxes`] verbatim, and adapts its inherent
//! `purchased` / `quality_revision` onto the quality crate's sync
//! `PurchaseAxesResolver`. See the adapter module docs for the
//! census verdict and mapping.
pub use crate::adapters::quality_axes::{
    CommercePurchasedAccessWithRevision, CommerceQualityAxes, CommerceQualityCapabilityAxes,
    QUALITY_PURCHASE_CAPABILITIES, QUALITY_REVISION_CAPABILITY,
};

/// Contract version of this owner-local carrier port.
pub const CONTRACT_VERSION: &str = "commerce.quality-axes.v1";
