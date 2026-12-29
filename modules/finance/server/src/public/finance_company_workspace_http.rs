//! Owner-local HTTP ingress for the native Finance company workspace reads.
pub use crate::adapters::finance_company_workspace_http::{
    FinanceCompanyWorkspaceHttpBackend, FinanceCompanyWorkspaceHttpFuture,
    FinanceCompanyWorkspaceHttpRequest, FinanceCompanyWorkspaceHttpState,
    FinanceCompanyWorkspaceHttpTarget, FinanceCompanyWorkspaceOriginPolicy,
    FinanceReportingWorkspaceHttpResponse,
    finance_company_workspace_http_router,
    finance_company_workspace_http_router_with_origin_policy,
};
