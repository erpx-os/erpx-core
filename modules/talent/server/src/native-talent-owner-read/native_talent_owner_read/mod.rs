//! Native Talent owner-read adapter (W1).
//!
//! `exec` is the only layer that executes SQL — on a caller's open
//! connection via `execute_on_connection`, or inside one owner unit
//! per HTTP request. `postgres` is the pooled handle; `http` is the
//! axum ingress that drives the application port through the injected
//! owner reader.

pub mod exec;
pub mod http;
pub mod postgres;

pub use exec::execute_on_connection;
pub use http::{TalentOwnerReadTarget, router, router_for_holdings, router_with_reader};
pub use postgres::PgTalentOwnerRead;
