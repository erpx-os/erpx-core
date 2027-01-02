//! Native Agent owner-write HTTP ingress and owner-local router.
pub use crate::owner_write::adapters_owner_write_http::{
    AgentPlanExecutePort, AgentPlanExecuteRequest, OwnerWriteCommandInput, OwnerWriteFuture,
    OwnerWriteHttpBackend, OwnerWriteHttpRequest, OwnerWriteHttpTarget, owner_write_router,
    owner_write_router_with_plan_executor,
};
