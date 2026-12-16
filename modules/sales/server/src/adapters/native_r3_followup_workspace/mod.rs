//! Additive native read for `GET /api/v1/holdings/{holding_slug}/customer-followups`.
//!
//! Owner-local read plus the pool-backed [`PgFollowupWorkspaceBackend`],
//! which re-derives current IAM authority and Commercial purchase admission
//! inside its retained SERIALIZABLE transaction. Composition mounts it with
//! [`router_for_holdings`] (one Holding pool per registered target) or by
//! placing `backend.into_target(...)` in [`router`].
mod application;
mod backend;
mod domain;
mod http;
mod postgres;

pub use application::{
    FollowupWorkspaceStore, WorkspaceFuture, WorkspaceInput, WorkspaceRows, read_workspace,
    render_workspace,
};
pub use backend::{FollowupWorkspacePoolTarget, PgFollowupWorkspaceBackend, router_for_holdings};
pub use domain::{
    WORKSPACE_PATH, WorkspaceQuery, items_sql, order_sql, recipients_sql, request_invalid,
};
pub use http::{
    AuthorizedFollowupWorkspace, FollowupWorkspaceBackend, FollowupWorkspaceTarget,
    WORKSPACE_BRANCH, WORKSPACE_CONTEXT_COMPANY, WORKSPACE_CONTEXT_PERMISSIONS,
    WORKSPACE_CONTEXT_USER, WORKSPACE_DEPARTMENT, router,
};
pub use postgres::{PgFollowupWorkspaceStore, read_workspace_on_connection};
