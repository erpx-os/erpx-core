//! Owner-local Finance accrual workspace HTTP ingress.
pub use crate::adapters::finance_accrual_workspace_http::{
    FinanceAccrualWorkspaceHttpBackend, FinanceAccrualWorkspaceHttpFuture,
    FinanceAccrualWorkspaceHttpRequest, FinanceAccrualWorkspaceHttpResponse,
    FinanceAccrualWorkspaceHttpState,
    FinanceAccrualWorkspaceHttpTarget, FinanceAccrualWorkspaceOriginPolicy,
    finance_accrual_workspace_http_router,
    finance_accrual_workspace_http_router_with_origin_policy,
};
