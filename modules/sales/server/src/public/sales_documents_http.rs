//! Owner-local HTTP ingress for the native Sales document list.
pub use crate::adapters::sales_documents_http::{
    PgSalesPlanExecutor, SALES_PLAN_MAX_ROWS, SalesDocumentsHttpBackend, SalesDocumentsHttpFuture,
    SalesDocumentsHttpRequest, SalesDocumentsHttpResponse, SalesDocumentsHttpTarget, SalesPlanExecute,
    SalesPlanExecuteFuture, SalesPlanExecuteRequest, sales_documents_router,
    sales_documents_router_with_plan_executors,
};
