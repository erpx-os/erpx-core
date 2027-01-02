//! Public surface for the exact-path `GET .../ecommerce` dispatch ingress.
//!
//! Composition mounts `ecommerce_route_http_router` behind the existing
//! `CheckoutDetailBackend` and the workspace/parts backend port, so the
//! retained Next `GET /ecommerce` query dispatch (checkout detail by `id`,
//! bare workspace) is owned natively at its exact path.
pub use crate::route::adapters::ecommerce_route_http::{
    EcommerceDetail, EcommerceRouteHttpBackend, EcommerceRouteHttpFuture, EcommerceRouteHttpTarget,
    EcommerceRouteQuery, ecommerce_route_http_router, ecommerce_route_query,
};
