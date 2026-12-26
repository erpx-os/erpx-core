//! Stable public export for the native stock-transit GET owner slice.
//! Composition mounts `router` behind the gateway entry; no TypeScript
//! fallback is exposed and this crate never edits composition.

pub use crate::adapters::native_transit_reads::{
    DETAIL_PATH, DETAIL_VALUE_COUNT, EVENTS_SQL, InventoryTransitRead, LINES_SQL, LIST_PATH,
    LIST_SQL, LIST_VALUE_COUNT, LOTS_SQL, PgInventoryTransitRead, SCOPED_SQL, TransitAuthority,
    TransitAuthorityFuture, TransitDetail, TransitDetailRequest, TransitListRequest,
    TransitReadFuture, TransitTarget, detail_envelope, list_envelope, not_found, router,
    router_for_holdings, router_for_holdings_with_authority, router_with_reader, unavailable,
    valid_id, valid_slug,
};
