//! Native handover-acknowledgement read: owner-local SQL execution and axum
//! ingress for the `GET /{postId}/acknowledgement` path of the handover route.

mod http;
mod postgres;

pub use http::{AckConfiguredTarget, AckTarget, configured, router, router_for_holdings};
pub use postgres::PgHandoverAckSource;
pub use postgres::{ACKNOWLEDGEMENTS_HEAD, RECIPIENTS_SQL, render_acknowledgements_sql};
