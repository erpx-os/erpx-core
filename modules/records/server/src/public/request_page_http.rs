//! Owner-local Records request-page options HTTP ingress.
pub use crate::adapters::request_page_http::{
    RequestPageHoldingTarget, RequestPageHttpBackend, RequestPageHttpFuture,
    RequestPageHttpRequest, RequestPageHttpTarget, request_page_http_router, router_for_holdings,
    validate_targets,
};
