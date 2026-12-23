//! Owner-local Finance sales workspace HTTP ingress.
pub use crate::adapters::sales_workspace_http::{
    FinanceSalesOriginPolicy, FinanceSalesWorkspaceHttpBackend, FinanceSalesWorkspaceHttpFuture,
    FinanceSalesWorkspaceHttpRequest, FinanceSalesWorkspaceHttpResponse,
    FinanceSalesWorkspaceHttpState,
    FinanceSalesWorkspaceHttpTarget, finance_sales_workspace_http_router,
    finance_sales_workspace_http_router_with_origin_policy,
};
