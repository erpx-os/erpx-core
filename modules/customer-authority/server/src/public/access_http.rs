//! Owner-local Customer Authority customer-access HTTP router.
pub use crate::adapters::access_http::{
    CustomerAccessHttpBackend, CustomerAccessHttpCommand, CustomerAccessHttpFuture,
    CustomerAccessHttpRequest, CustomerAccessHttpResponse, CustomerAccessHttpTarget,
    CustomerAccessReadRequest, customer_access_http_router,
};
