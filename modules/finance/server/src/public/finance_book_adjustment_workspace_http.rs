//! Owner-local Finance book-adjustment workspace HTTP ingress.
pub use crate::adapters::finance_book_adjustment_workspace_http::{
    FinanceBookAdjustmentWorkspaceHttpBackend, FinanceBookAdjustmentWorkspaceHttpFuture,
    FinanceBookAdjustmentWorkspaceHttpRequest, FinanceBookAdjustmentWorkspaceHttpState,
    FinanceBookAdjustmentWorkspaceHttpTarget, FinanceBookAdjustmentWorkspaceOriginPolicy,
    finance_book_adjustment_workspace_http_router,
    finance_book_adjustment_workspace_http_router_with_origin_policy,
};
