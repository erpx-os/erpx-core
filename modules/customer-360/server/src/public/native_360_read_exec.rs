//! Public surface for the native Customer 360 metric read-execute router.
//! The lead mounts `router`/`router_for_holdings` in platform/composition;
//! the pool-backed route executes the allow-listed metric planner
//! statement in Rust and returns typed `{label, value}` rows.
pub use crate::adapters::native_360_read_exec::{
    Customer360MetricReadTarget, READ_EXECUTE_PATH, execute_lock, execute_read, resolve_metric,
    resolve_read, router, router_for_holdings, sql_with_dollar_binds,
};
