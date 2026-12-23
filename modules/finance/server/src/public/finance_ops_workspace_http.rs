//! Owner-local HTTP ingress for the native Finance operations workspace reads.
pub use crate::adapters::finance_ops_workspace_http::{
    BankMatchWorkspaceQuery, FinanceOpsWorkspaceHttpBackend, FinanceOpsWorkspaceHttpFuture,
    FinanceOpsWorkspaceHttpRequest, FinanceOpsWorkspaceHttpResponse,
    FinanceOpsWorkspaceHttpState, FinanceOpsWorkspaceHttpTarget, FinanceOpsWorkspaceOriginPolicy,
    finance_ops_workspace_http_router, finance_ops_workspace_http_router_with_origin_policy,
};
