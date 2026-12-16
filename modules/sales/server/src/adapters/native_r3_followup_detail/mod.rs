//! Additive native read for `GET /api/v1/holdings/{holding_slug}/customer-followups/{followup_id}`.
//!
//! Owner-local read plus the pool-backed [`PgFollowupDetailBackend`],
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
    DetailFuture, DetailInput, DetailRows, FollowupDetailStore, read_detail, render_detail,
};
pub use backend::{FollowupDetailPoolTarget, PgFollowupDetailBackend, router_for_holdings};
pub use domain::{DETAIL_PATH, history_sql, request_invalid, row_sql};
pub use http::{
    AuthorizedFollowupDetail, DETAIL_BRANCH, DETAIL_CONTEXT_COMPANY, DETAIL_CONTEXT_PERMISSIONS,
    DETAIL_CONTEXT_USER, DETAIL_DEPARTMENT, FollowupDetailBackend, FollowupDetailTarget, router,
};
pub use postgres::{PgFollowupDetailStore, read_detail_on_connection};
