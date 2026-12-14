//! Public surface for the native CRM sales-projection reads.
//!
//! Composition assembles the actor, scope, purchase-enforcement facts
//! and the serializable unit behind `SalesProjectionHttpBackend`; the
//! router and PostgreSQL adapter remain owner-owned and have no
//! TypeScript fallback.
pub use crate::adapters::sales_projection_http::{
    SalesOpenOpportunitiesQuery, SalesOpenOpportunitiesReadRequest, SalesOpportunityCountsQuery,
    SalesOpportunityCountsReadRequest, SalesProjectionHttpBackend, SalesProjectionHttpFuture,
    SalesProjectionHttpResponse, SalesProjectionHttpTarget, sales_projection_http_router,
};
pub use crate::adapters::sales_projection_postgres::{
    COUNTS_DENIED_SQL, COUNTS_SCOPED_SQL, COUNTS_SQL, OPEN_DENIED_SQL, OPEN_SCOPED_SQL, OPEN_SQL,
    PgSalesProjection,
};
pub use crate::application::sales_projection::{
    SalesProjectionFuture, SalesProjectionRepository, crm_sales_open_opportunities,
    crm_sales_opportunity_counts,
};
pub use crate::domain::sales_projection::{
    SalesOpenOpportunities, SalesOpenOpportunityRow, SalesOpportunityCountRow,
    SalesOpportunityCounts, SalesProjectionActor, SalesProjectionTier,
    validate_sales_open_opportunities, validate_sales_open_opportunity_rows,
    validate_sales_opportunity_count_rows, validate_sales_opportunity_counts,
};
