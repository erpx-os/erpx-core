//! Native handover-acknowledgement write: owner-local SQL execution and axum
//! ingress for the `POST /{postId}/acknowledgement` path of the handover route.

mod http;
mod postgres;

pub use http::{AckWriteConfiguredTarget, AckWriteTarget, configured, router, router_for_holdings};
pub use postgres::PgAckWriteStore;
pub use postgres::{ACK_INSERT_SQL, RECEIPT_SQL, RECIPIENT_GUARD_SQL};
