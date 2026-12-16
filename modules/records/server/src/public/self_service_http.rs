//! Owner-local Records self-service summary HTTP ingress.
pub use crate::adapters::self_service_http::{
    SelfServiceHttpBackend, SelfServiceHttpFuture, SelfServiceHttpTarget, self_service_http_router,
    validate_targets,
};
