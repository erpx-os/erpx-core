//! Public surface for the native crm command HTTP ingress.
pub use crate::adapters::native_command_http::{
    CrmPlanExecuteFuture, CrmPlanExecutePort, CrmPlanExecuteRequest, NativeCommand,
    NativeCommandHttpBackend, NativeCommandHttpFuture, NativeCommandHttpRequest,
    NativeCommandHttpTarget, native_command_router, native_command_router_with_plan_executor,
    native_company_command_router,
};
