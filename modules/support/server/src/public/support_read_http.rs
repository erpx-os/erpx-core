//! Native Support read HTTP ingress contract.
//!
//! Composition supplies the Account proof-derived actor, selected Support
//! scope, purchase gates and Holding transaction through
//! [`SupportReadHttpBackend`]. This owner router validates only registered
//! Host/Holding targets and bounded `id` / `orderId` selectors for the
//! ticket, incident, session and evidence read surfaces.
pub const CONTRACT_VERSION: &str = "support.read-http.v1";

pub use crate::adapters::support_http::SupportHttpFuture;
pub use crate::adapters::support_read_http::{
    support_read_http_router, SupportReadHttpBackend, SupportReadHttpRequest,
    SupportReadHttpTarget,
};
