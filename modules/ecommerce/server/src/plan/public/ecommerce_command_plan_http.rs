//! Owner-local command-plan ingress for the Ecommerce listing-evidence and
//! purchase-boundary reads and guards.
//! The caller supplies only a closed kind and positional binds; the exact
//! frozen statement is resolved in Rust and returned for execution on the
//! caller's open unit.
pub use crate::plan::adapters::ecommerce_command_plan_http::{
    ATTACHMENT_VERSION_STEP, EcommerceCommandPlanCommand, EcommerceCommandPlanHttpState,
    EcommerceCommandPlanTarget, ecommerce_command_plan_router,
    ecommerce_command_plan_router_with_executor,
};
pub use crate::plan::adapters::ecommerce_plan_execute::{
    EcommercePlanExecuteFuture, EcommercePlanExecuteRequest, EcommercePlanExecutor,
    PgEcommercePlanExecutor, command_plan_executes,
};
