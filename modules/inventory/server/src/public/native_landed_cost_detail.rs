//! Stable public export for the native landed-cost detail owner slice.
//! Composition mounts `router` behind the gateway entry; no TypeScript
//! fallback is exposed and this crate never edits composition.

pub use crate::adapters::native_landed_cost_detail::{
    InventoryLandedCostDetailHttpBackend, LANDED_COST_CAPABILITIES, LandedCostDetail,
    LandedCostDetailActor, LandedCostDetailHttpFuture, LandedCostDetailHttpRequest,
    LandedCostDetailTarget, READ_PATH, not_found, read_landed_cost_detail_pg, router, unavailable,
    valid_id, valid_slug,
};
