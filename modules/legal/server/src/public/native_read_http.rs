//! Public surface for the native Legal read-plan HTTP transport.
//! The axum ingress lives in `native_read_http`; this facade exposes the
//! target/backend contract and router builder so composition can mount the
//! exact Holding-target route without importing adapter internals.
pub use crate::adapters::native_read_http::{
    LegalPlanBranch, LegalPlanExecuteFuture, LegalPlanExecutePort, LegalPlanExecuteRequest,
    NativeLegalPlanBackend, NativeLegalPlanFuture, NativeLegalPlanRequest, NativeLegalPlanTarget,
    native_legal_read_router, native_legal_read_router_with_plan_executor, plan,
};
