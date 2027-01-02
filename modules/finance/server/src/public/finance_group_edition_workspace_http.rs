//! Owner-local HTTP ingress for the native Finance group-edition workspace read.
pub use crate::adapters::finance_group_edition_workspace_http::{
    FinanceGroupEditionWorkspaceHttpBackend, FinanceGroupEditionWorkspaceHttpFuture,
    FinanceGroupEditionWorkspaceHttpRequest, FinanceGroupEditionWorkspaceHttpResponse,
    FinanceGroupEditionWorkspaceHttpState,
    FinanceGroupEditionWorkspaceHttpTarget, FinanceGroupEditionWorkspaceOriginPolicy,
    finance_group_edition_workspace_http_router,
    finance_group_edition_workspace_http_router_with_origin_policy,
};
