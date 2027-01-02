//! Public surface for the exact-path `GET .../marketing` dispatch ingress.
//!
//! Composition mounts `marketing_route_http_router` behind the existing
//! `MarketingLeadHttpBackend` and the workspace backend port, so the
//! retained Next `GET /marketing` query dispatch (candidate detail by `id`,
//! bare workspace) is owned natively at its exact path.
pub use crate::workspace::adapters::marketing_route_http::{
    MarketingRouteHttpTarget, MarketingRouteQuery, MarketingWorkspaceHttpBackend,
    MarketingWorkspaceHttpFuture, MarketingWorkspaceHttpRequest, MarketingWorkspaceHttpResponse,
    marketing_route_http_router, marketing_route_query,
};
