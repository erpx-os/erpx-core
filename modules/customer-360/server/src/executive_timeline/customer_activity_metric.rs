//! Native Executive customer-activity metric source ports.
pub use crate::executive_timeline::adapters::PgCustomerActivityMetric;
pub use crate::executive_timeline::application::{
    CustomerActivityMetricFuture, CustomerActivityMetricRepository, customer_activity_metric,
};
pub use crate::executive_timeline::domain::{
    CustomerActivityBreakdown, CustomerActivityMetricGroup, CustomerActivityMetricQuery,
    MAX_GROUPS, MAX_RANGE_MS, SOURCE_TYPES,
};
