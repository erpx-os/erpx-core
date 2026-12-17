//! Owner-local Quality purchase-source resolution for Work
//! Projection (`quality_hold_rows` / `quality_alert_rows` settle).
//!
//! Binding contract: composition projects the authorized context
//! onto [`QualitySourceActor`], implements [`QualityOriginResolver`]
//! over the commerce-owned origin rows on its Holding connection
//! (this crate does not depend on the commerce crate), supplies
//! [`PurchaseAxesResolver`] from its `readPurchasedAccesses`
//! surface, checks enforcement mode first (disabled => no facts),
//! then resolves per-hold [`QualitySourceAccess`] via
//! [`quality_source_access_pg`] and hands the prepared facts to the
//! work port as `MappedSourceAccess`. [`quality_visible_hold_ids_pg`]
//! is the retained `qualityVisibleHolds` end-to-end form.

pub use crate::adapters::quality_purchase_source::{
    CONTRACT_VERSION, CapabilityAxes, DENIED_AXES, NoQualityOriginResolver,
    PreparedQualityPurchaseAxes, PurchaseAxesResolver, QUALITY_CAPABILITY, QualityHoldImage,
    QualityOriginHit, QualityOriginResolver, QualityPurchaseFuture, QualityPurchaseSource,
    QualitySourceActor, QualitySourceScope, aggregate_quality_axes, current_quality_assignment,
    origin_capabilities, origin_kind_for_source_type, quality_source_access_pg,
    quality_visible_hold_ids_pg, resolve_quality_hold_purchase_source,
};
