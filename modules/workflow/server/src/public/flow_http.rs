//! Public owner-local flow HTTP router (exact browser paths).
pub use crate::adapters::flow_http::{
    FlowHttpBackend, FlowHttpCommand, FlowHttpFuture, FlowHttpRequest, FlowHttpResponse,
    FlowHttpTarget, flow_http_router,
};
pub use crate::domain::flow_http::{AssignFlowInput, parse_assign, parse_flow_kind};
