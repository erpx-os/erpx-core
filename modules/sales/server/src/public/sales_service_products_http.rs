//! Owner-local HTTP ingress for the native Sales service-product list.
pub use crate::adapters::sales_service_products_http::{
    SalesServiceProductsHttpBackend, SalesServiceProductsHttpFuture,
    SalesServiceProductsHttpRequest, SalesServiceProductsHttpResponse,
    SalesServiceProductsHttpTarget, sales_service_products_router,
};
