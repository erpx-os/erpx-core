//! Owner-local Rust routes for two retained TS `betaHandler("beta")` paths:
//! `GET /beta/settings` and `POST /beta/feedback`.
//!
//! The TS application (`application/api.ts`) still serves both on the
//! catch-all. This module implements the same browser paths without editing
//! composition or gateway: registered-target routing, the `betaBody`
//! transport order (origin-if-present, 24000-byte cap, `INVALID_JSON`,
//! then the Idempotency-Key rule), and Postgres execution for the
//! manage_erpx-owned facts. `policy`/`usage`, `invites` and `feedback`
//! reuse the same-crate owner readers (`beta_settings`, `native_lane_34`);
//! `files`, `reports` and `billing` stay behind composition-supplied ports
//! and fail closed when a port is absent instead of inventing facts.
//! The TS `holding_owner` authority gate has no context header in the
//! owner-router pattern, so composition must bind this router only behind
//! that gate; the router asserts registered target, Company and user scope.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    BetaBillingPort, BetaBillingPortFuture, BetaCatchallBackend, BetaCatchallFuture,
    BetaFilesPort, BetaFilesPortFuture, BetaReportsPort, BetaReportsPortFuture,
};
pub use http::{BetaCatchallTarget, beta_catchall_router};
pub use postgres::PgBetaCatchallBackend;
