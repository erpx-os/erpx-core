//! Native handover-view read: owner-local SQL execution and axum ingress
//! for the `GET /handover` path of the handover route.

mod http;
mod postgres;

pub use http::{configured, router, router_for_holdings, ViewTarget};
pub use postgres::PgHandoverVersionsSource;
