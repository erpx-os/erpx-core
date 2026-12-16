//! Native owner port for the executive metric and evidence reads.
//!
//! The PostgreSQL adapter executes the owner-read SQL on the caller's unit;
//! there is no HTTP route in this family and no TypeScript statement mirror
//! remains for these operations after composition binds this port.
pub use crate::adapters::executive_postgres::PgExecutive;
pub use crate::application::executive::{
    ExecutiveFuture, ExecutiveSource, executive_duplicate_read, executive_duplicate_search,
    executive_identity_read, executive_identity_search, executive_metric_rows,
};
pub use crate::domain::executive::{
    DAY_MS, DUPLICATE_READ_KIND, DuplicateReviewEvidenceRow, DuplicateSearchQuery,
    ExecutiveMetricQuery, ExecutiveWindow, IDENTITY_READ_KIND, IdentityChangeEvidenceRow,
    IdentitySearchQuery, MAX_EVIDENCE_LIMIT, METRIC_DUPLICATE_REVIEWS_PENDING,
    METRIC_IDENTITY_CHANGE_EVENTS, METRICS, RawMetricRow, invalid, metric_kind, normalized_query,
    unavailable, validate_metric_rows,
};
