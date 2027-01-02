//! Public surface for the native Marketing read-plan HTTP transport.
//! The axum ingress lives in `native_read_http`; this facade exposes the
//! target/backend contract and router builder so composition can mount the
//! exact Holding-target route without importing adapter internals.
pub use crate::native::adapters::native_read_http::{
    MarketingPlanExecuteFuture, MarketingPlanExecutePort, MarketingPlanExecuteRequest,
    NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest, NativeReadPlanScope,
    NativeReadPlanTarget, native_marketing_read_router,
    native_marketing_read_router_with_plan_executor, plan,
};
pub use crate::native::adapters::native_read_postgres::PgMarketingReadBackend;
