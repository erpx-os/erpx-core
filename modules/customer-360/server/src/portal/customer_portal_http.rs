//! Native customer-portal HTTP ingress and owner-local router.
pub use crate::portal::http::{
    CustomerPortalHttpBackend, CustomerPortalHttpCommandFuture, CustomerPortalHttpCommandRequest,
    CustomerPortalHttpFuture, CustomerPortalHttpReadRequest, CustomerPortalHttpTarget,
    customer_portal_http_router,
};
