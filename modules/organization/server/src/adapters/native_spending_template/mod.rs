//! Native migration of the `organization/spending-template` POST route family.
//!
//! Owner-local successor of the retained `saveSpendingTemplate` writer: the
//! Organization-owned `spending_approval_templates` table, its version guard
//! and the active-position check run here end-to-end (owner SQL in `postgres`,
//! rules in `application`, invariants in `domain`, axum ingress in `http`).
//! The TypeScript writer is retired by the lead once this router is mounted.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{SpendingStore, StoreFuture, handle};
pub use domain::{
    SpendingEnvelope, SpendingException, SpendingInput, SpendingQuery, SpendingResult, valid_id,
};
pub use http::{LaneTarget, router, router_for_holdings};
pub use postgres::{
    ACTIVE_POSITION_SQL, AUTHORITY_SQL, GUARD_SQL, OPERATION, PUBLISH_SQL, RECEIPT_INSERT_SQL,
    RECEIPT_READ_SQL, PgSpendingTemplate,
};
