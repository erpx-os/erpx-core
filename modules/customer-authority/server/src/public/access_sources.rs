//! Native owner port for the customer-access sources read.
//!
//! The PostgreSQL adapter executes the SQL; this HTTP router is the mount
//! point composition binds for the customer-access route family. No TypeScript
//! statement mirror and no fallback remain for this operation.
pub use crate::access_sources::http::{
    AccessSourcesBackend, AccessSourcesParams, AccessSourcesRequest, AccessSourcesTarget,
    CUSTOMER_ACCESS_SOURCES_PATH, customer_access_sources_router,
};
pub use crate::access_sources::postgres::PgAccessSources;
pub use crate::access_sources::app::{
    AccessSourcesSource, SourcesFuture, customer_access_sources,
};
pub use crate::access::model::{AccessSourceRow, MAX_SOURCE_ROWS};
pub use crate::access_sources::model::{AccessSourcesQuery, invalid, unavailable, validate_rows};
