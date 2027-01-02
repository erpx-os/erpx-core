//! Owner-local Finance intercompany workspace HTTP ingress.
pub use crate::adapters::finance_intercompany_workspace_http::{
    FinanceIntercompanyWorkspaceHttpBackend, FinanceIntercompanyWorkspaceHttpFuture,
    FinanceIntercompanyWorkspaceHttpRequest, FinanceIntercompanyWorkspaceHttpResponse,
    FinanceIntercompanyWorkspaceHttpState,
    FinanceIntercompanyWorkspaceHttpTarget, FinanceIntercompanyWorkspaceOriginPolicy,
    finance_intercompany_workspace_http_router,
    finance_intercompany_workspace_http_router_with_origin_policy,
};
