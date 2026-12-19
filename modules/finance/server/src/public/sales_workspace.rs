//! Native Finance sales workspace read for `GET /finance/sales`.
pub use crate::adapters::sales_workspace::{
    SalesDocumentsPageRequest, SalesWorkspace, SalesWorkspaceCommerceFuture, SalesWorkspaceCommercePort,
    SalesWorkspacePage,
    SalesWorkspaceQuery, lock_sales_workspace_sources, read_sales_workspace,
};
