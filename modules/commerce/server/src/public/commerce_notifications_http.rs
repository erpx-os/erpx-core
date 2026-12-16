//! Owner-local Commerce customer-notifications HTTP ingress.
pub use crate::adapters::commerce_notifications_http::{
    CommerceNotificationsHttpBackend, CommerceNotificationsHttpFuture,
    CommerceNotificationsHttpRequest, CommerceNotificationsHttpTarget,
    commerce_notifications_http_router,
};
