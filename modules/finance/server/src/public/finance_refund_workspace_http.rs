//! Owner-local HTTP ingress for the native Finance refund workspace reads.
pub use crate::adapters::finance_refund_workspace_http::{
    FinanceRefundWorkspaceHttpBackend, FinanceRefundWorkspaceHttpFuture,
    FinanceRefundWorkspaceHttpRequest, FinanceRefundWorkspaceHttpResponse,
    FinanceRefundWorkspaceHttpState,
    FinanceRefundWorkspaceHttpTarget, FinanceRefundWorkspaceOriginPolicy,
    finance_refund_workspace_http_router, finance_refund_workspace_http_router_with_origin_policy,
};
