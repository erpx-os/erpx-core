//! Owner-local Finance sales-receipts list HTTP ingress.
pub use crate::adapters::sales_receipts_list_http::{
    FinanceSalesOriginPolicy, FinanceSalesReceiptsListHttpBackend,
    FinanceSalesReceiptsListHttpFuture, FinanceSalesReceiptsListHttpRequest,
    FinanceSalesReceiptsListHttpState, FinanceSalesReceiptsListHttpTarget,
    finance_sales_receipts_list_http_router,
    finance_sales_receipts_list_http_router_with_origin_policy,
};
