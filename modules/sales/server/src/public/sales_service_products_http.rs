//! Owner-local HTTP ingress for the native Sales service-product list.
pub use crate::adapters::sales_service_products_backend::{
    CONTEXT_BRANCH, CONTEXT_COMPANY, CONTEXT_DEPARTMENT, CONTEXT_PERMISSIONS, CONTEXT_USER,
    PgSalesServiceProductsBackend, SalesServiceProductsPoolTarget, router_for_holdings,
};
pub use crate::adapters::sales_service_products_http::{
    SalesServiceProductsHttpBackend, SalesServiceProductsHttpFuture,
    SalesServiceProductsHttpRequest, SalesServiceProductsHttpResponse,
    SalesServiceProductsHttpTarget, sales_service_products_router,
};
