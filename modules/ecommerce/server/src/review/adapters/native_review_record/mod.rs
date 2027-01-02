//! Native migration for the Ecommerce channel/listing review-record reads.
//!
//! Rust owns the closed r3 channel/listing review statements, the
//! authorized Company scope and the `{record}` payload the retired
//! TypeScript `changeEcommerce` review path read before committing a
//! review. The review commits keep their own native writes.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{ReviewRecordFuture, ReviewRecordRead, read_review_record};
pub use domain::{
    ReviewKind, ReviewRecordScope, ReviewRow, not_found, project, unavailable, valid_id,
    validate_scope,
};
pub use http::{ReviewRecordTarget, router, router_for_holdings};
pub use postgres::{PgReviewRecordRead, review_record_sql};
