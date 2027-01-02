//! Public surface for the exact-path `POST .../ecommerce` dispatch ingress.
//!
//! Composition mounts `ecommerce_route_command_http_router` behind the
//! existing channel/review, listing and cart/checkout backends plus the
//! checkout derivation port, so the retained Next `POST /ecommerce`
//! classification (native listing fence, retained channel/cart/checkout
//! branches, entity-required remainder) is owned natively at its exact
//! path.
pub use crate::route::adapters::ecommerce_route_command_http::{
    EcommerceRouteCheckoutActionHttpRequest, EcommerceRouteCheckoutCreateHttpRequest,
    EcommerceRouteCommandHttpBackend, EcommerceRouteCommandHttpFuture,
    EcommerceRouteCommandHttpTarget, ecommerce_route_command_http_router,
};
pub use crate::route::domain::ecommerce_route_command::{EcommerceRouteCommand, ecommerce_route_command};
