//! Public surface for the exact-path `POST .../marketing` dispatch ingress.
//!
//! Composition mounts `marketing_route_command_http_router` behind the
//! existing lead-command backend (with its link-cost and handoff ports
//! bound), so the retained Next `POST /marketing` classification
//! (native attempts, campaign link-cost, candidate handoff, retained
//! creates/changes) is owned natively at its exact path.
pub use crate::workspace::adapters::marketing_route_command_http::{
    MarketingRouteCommandHttpTarget, marketing_route_command_http_router,
};
pub use crate::workspace::domain::marketing_route_command::{MarketingRouteCommand, marketing_route_command};
