//! Owner-local Finance business-contract workspace HTTP ingress.
pub use crate::adapters::finance_business_contract_workspace_http::{
    FinanceBusinessContractWorkspaceHttpBackend, FinanceBusinessContractWorkspaceHttpFuture,
    FinanceBusinessContractWorkspaceHttpRequest, FinanceBusinessContractWorkspaceHttpResponse,
    FinanceBusinessContractWorkspaceHttpState,
    FinanceBusinessContractWorkspaceHttpTarget, FinanceBusinessContractWorkspaceOriginPolicy,
    finance_business_contract_workspace_http_router,
    finance_business_contract_workspace_http_router_with_origin_policy,
};
