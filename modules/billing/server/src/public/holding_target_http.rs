//! Native Billing Holding-target route port. Composition mounts the router
//! on the private owner gateway and implements the backend by validating the
//! current session, Holding-owner and company authority, resolving the
//! Holding slug, acquiring a Control connection and calling
//! [`crate::public::target::read_target_billing_period`]. No TypeScript
//! reader is an alternative authority for this route.
pub use crate::adapters::holding_target_http::{
    BillingHoldingTargetHttpBackend, BillingHoldingTargetHttpFuture,
    BillingHoldingTargetHttpRequest, BillingHoldingTargetHttpResponse,
    BillingHoldingTargetHttpState, BillingHoldingTargetHttpTarget, billing_holding_target_router,
    holding_target_data,
};
