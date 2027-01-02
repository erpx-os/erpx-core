//! Owner-local HTTP ingress for the native Finance tax workspace reads.
pub use crate::adapters::finance_tax_workspace_http::{
    FinanceTaxWorkspaceHttpBackend, FinanceTaxWorkspaceHttpFuture, FinanceTaxWorkspaceHttpRequest,
    FinanceTaxWorkspaceHttpResponse, FinanceTaxWorkspaceHttpState, FinanceTaxWorkspaceHttpTarget,
    FinanceTaxWorkspaceOriginPolicy, finance_tax_workspace_http_router,
    finance_tax_workspace_http_router_with_origin_policy,
};
