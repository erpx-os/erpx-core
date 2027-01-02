//! Native handover-view read: owner-local SQL execution and axum ingress
//! for the `GET /handover` path of the handover route.

mod http;
mod postgres;

pub use http::{ViewConfiguredTarget, ViewTarget, configured, router, router_for_holdings};
pub use postgres::PgHandoverVersionsSource;
