//! Native department override pending-request read: owner-local SQL execution
//! and axum ingress for the department override pending route.
//!
//! The Records owner executes the statement on its Holding pool and returns
//! typed rows. No SQL is planned for, or returned to, TypeScript. The route is
//! served by the mounted owner-local Records router, so composition needs no
//! change.

mod application;
mod domain;
mod http;
pub(crate) mod postgres;

pub use application::{PendingRequestsFuture, PendingRequestsHandler, PendingRequestsRead};
pub use domain::PendingRequest;
pub use http::{router, router_for_holdings, router_with_reader, PendingRequestsTarget};
pub use postgres::PgPendingRequestsRead;
