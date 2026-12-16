//! Public surface for the exact-path `GET .../crm` dispatch ingress.
//!
//! Composition mounts `crm_route_http_router` behind the existing
//! `GuestHistoryHttpBackend` and `CrmWorkspaceDetailHttpBackend` ports, so
//! the retained Next `GET /crm` query dispatch (guest-history view, lead
//! detail by `id`, bare workspace) is owned natively at its exact path.
//! SQL remains in `PgGuestHistory` and `PgCrmWorkspaceDetail`.
pub use crate::adapters::crm_route_http::{
    CrmRouteHttpTarget, CrmRouteQuery, crm_route_http_router, crm_route_query,
};
