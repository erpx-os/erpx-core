//! R3 native read for `GET /api/v1/holdings/{holding_slug}/page-layouts/{page_key}`.
//!
//! Additive owner module for the lead to mount; no existing router, composition
//! or TypeScript file is changed here. The retained owner SQL, pure projection
//! and exact `{data: LayoutSnapshot}` HTTP transport already live in this crate
//! (`page_layouts_read.rs`, `domain/page_layouts.rs`, `page_layouts_http.rs`).
//! This module supplies the Pg backend bindings: composition resolves the
//! session/Company/navigation/authority facts into
//! [`PageLayoutsReadContext`] / [`PageLayoutsCommandContext`], the owner
//! executes the exact `page_layouts` SELECT (read) and the retained
//! advisory-lock/receipt/version-fenced transaction (command) on its scoped
//! pool, and the existing router applies the envelope and security headers.
//! Mount [`router_for_holdings_with_command`] to serve GET and POST; the
//! read-only [`router_for_holdings`] keeps POST fail-closed.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    PageLayoutsCommandPort, PageLayoutsReadPort, ReadFuture, handle, handle_command,
};
pub use domain::{
    CommandQuery, HoldingsGuardBinds, ReadQuery, command_hash, project_snapshot, replay_snapshot,
    validate, validate_command,
};
pub use http::{
    LaneTarget, NativePageLayoutsBackend, PageLayoutsCommandAuthority, PageLayoutsCommandContext,
    PageLayoutsReadAuthority, PageLayoutsReadContext, router_for_holdings,
    router_for_holdings_with_command,
};
pub use postgres::{PgPageLayoutCommand, PgPageLayoutRead};
