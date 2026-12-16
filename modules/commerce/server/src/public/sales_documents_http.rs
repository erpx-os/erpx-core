//! Owner-local Commerce sales-documents HTTP ingress.
pub use crate::adapters::sales_documents_http::{
    CommerceSalesDocumentsHttpBackend, CommerceSalesDocumentsHttpFuture,
    CommerceSalesDocumentsHttpRequest, CommerceSalesDocumentsHttpState,
    CommerceSalesDocumentsHttpTarget, commerce_sales_documents_http_router,
    commerce_sales_documents_http_router_with_origin_policy, read_sales_documents_page,
};
