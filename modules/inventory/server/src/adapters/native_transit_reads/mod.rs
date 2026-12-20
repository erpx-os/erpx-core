//! Native owner slice for the stock-transit GET reads (list, detail).
//!
//! `postgres` owns the exact retained owner SQL and bind order;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount and the remaining cross-owner bindings
//! (Finance periods/accounts, IAM flags, purchase gate); the retained
//! TypeScript route stays live until composition mounts this router.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    InventoryTransitRead, TransitDetail, TransitReadFuture, detail_envelope, list_envelope,
};
pub use domain::{
    DETAIL_PATH, DETAIL_VALUE_COUNT, LIST_PATH, LIST_VALUE_COUNT, TransitDetailRequest,
    TransitListRequest, not_found, unavailable, valid_id, valid_slug,
};
pub use http::{
    TransitAuthority, TransitAuthorityFuture, TransitTarget, router, router_for_holdings,
    router_for_holdings_with_authority, router_with_reader,
};
pub use postgres::{EVENTS_SQL, LINES_SQL, LIST_SQL, LOTS_SQL, PgInventoryTransitRead, SCOPED_SQL};
