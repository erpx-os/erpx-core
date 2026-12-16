//! Owner-local Finance book workspace HTTP ingress.
pub use crate::adapters::finance_book_workspace_http::{
    FinanceBookWorkspaceHttpBackend, FinanceBookWorkspaceHttpFuture,
    FinanceBookWorkspaceHttpRequest, FinanceBookWorkspaceHttpState, FinanceBookWorkspaceHttpTarget,
    FinanceBookWorkspaceOriginPolicy, finance_book_workspace_http_router,
    finance_book_workspace_http_router_with_origin_policy,
};
