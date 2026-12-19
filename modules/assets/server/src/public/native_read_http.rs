//! Public surface for the native Assets read-plan HTTP transport.
//! The axum ingress lives in `native_read_http`; this facade exposes the
//! target/backend contract and router builder so composition can mount the
//! exact Holding-target route without importing adapter internals.
pub use crate::adapters::native_read_http::{
    AssetsPlanExecuteFuture, AssetsPlanExecutePort, AssetsPlanExecuteRequest,
    NativeReadActorFuture, NativeReadActorPort, NativeReadPlanBackend, NativeReadPlanFuture,
    NativeReadPlanRequest, NativeReadPlanScope, NativeReadPlanTarget,
    UnavailableNativeReadActor, ValidatedActor, native_assets_read_router_with_plan_executor, plan,
};
pub use crate::adapters::native_read_http::native_assets_read_router;
