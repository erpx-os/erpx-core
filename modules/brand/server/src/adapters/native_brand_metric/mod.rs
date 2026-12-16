//! Native Brand executive-metric reads (the `RD_METRIC_*` tail).
//!
//! The owner-executed successor of `executive-metric-projections.ts`:
//! Rust owns the exact statements (byte-identical to the registered
//! `native_read_sql` plans), the Company scope, the projection and the
//! response shape. TypeScript becomes a strict transport with no SQL, no
//! plan request and no fallback reader.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{read_brand_metric, BrandMetricFuture, BrandMetricRead};
pub use domain::{
    project as project_metric_rows, validate as validate_metric_request, BrandMetricRequest,
    MetricKind, MetricRow, MAX_LABEL_BYTES, MAX_ROWS,
};
pub use http::{router, router_for_holdings, MetricTarget};
pub use postgres::{rendered_sql, PgBrandMetricRead};
