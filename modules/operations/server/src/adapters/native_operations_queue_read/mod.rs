//! Native Operations queue reads: owner-local SQL execution and axum ingress
//! for the `operations/queue-policies` and `operations/exception-events`
//! routes.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{OperationsQueueRead, OperationsQueueReadFuture, OperationsQueueReadHandler};
pub use domain::{ExceptionEventRow, QueuePolicyRow};
pub use http::{OperationsQueueReadTarget, router, router_for_holdings, router_with_reader};
pub use postgres::{PgOperationsQueueRead, EXCEPTION_EVENTS_SQL, QUEUE_POLICIES_SQL};
