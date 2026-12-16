//! Additive native read for `GET /api/v1/holdings/{holding_slug}/marketing`.
//!
//! Owner-local workspace/detail read plus the pool-backed
//! [`PgMarketingBackend`], which re-derives current IAM authority and
//! Commercial purchase admission inside its retained SERIALIZABLE
//! transaction. Composition mounts it with [`router_for_holdings`] (one
//! Holding pool per registered target) or by placing
//! `backend.into_target(...)` in [`router`].
mod application;
mod backend;
mod domain;
mod http;
mod postgres;

pub use application::{
    DetailRows, MarketingFuture, MarketingInput, MarketingStore, WorkspaceRows, read_marketing,
    render_detail, render_workspace,
};
pub use backend::{MarketingPoolTarget, PgMarketingBackend, router_for_holdings};
pub use domain::{
    MARKETING_PATH, MarketingQuery, PresentationRefs, parse_query, presentation_refs,
    render_readiness, request_invalid,
};
pub use http::{
    MARKETING_BRANCH, MARKETING_CONTEXT_COMPANY, MARKETING_CONTEXT_PERMISSIONS,
    MARKETING_CONTEXT_USER, MARKETING_DEPARTMENT, MarketingBackend, MarketingTarget, router,
};
pub use postgres::{
    PgMarketingStore, candidate_source_exists_on_connection, read_detail_on_connection,
    read_workspace_on_connection,
};
