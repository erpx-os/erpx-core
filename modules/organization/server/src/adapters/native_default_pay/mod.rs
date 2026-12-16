//! Native migration of the `organization/positions/{id}/default-pay` POST.
//!
//! Owner-local successor of the retained `savePositionPayDefault` writer: the
//! Organization-owned `position_pay_defaults` table, its expected-version
//! guard and the active-position check run here end-to-end (owner SQL in
//! `postgres`, rules in `application`, invariants in `domain`, axum ingress
//! in `http`). The only cross-owner statement is the read-only monthly
//! pay-group projection, mirroring the acceptance read's placement probe.
//! The TypeScript writer is retired by the lead once this router is mounted.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{DefaultPayStore, SaveOutcome, StoreFuture, handle};
pub use domain::{
    DefaultPayEnvelope, DefaultPayInput, DefaultPayQuery, DefaultPayResult, valid_id,
};
pub use http::{LaneTarget, router, router_for_holdings};
pub use postgres::{
    AUTHORITY_SQL, INSERT_SQL, OPERATION, PAY_GROUP_SQL, POSITION_SQL, RECEIPT_INSERT_SQL,
    RECEIPT_READ_SQL, VERSION_SQL, PgDefaultPay,
};
