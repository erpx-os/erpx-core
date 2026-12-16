//! Native push-session HTTP ingress. Composition supplies session and scope.
pub const CONTRACT_VERSION: &str = "collaboration.push-session.http.v1";

pub use crate::adapters::push_session_http::{
    PushSessionCurrentRequest, PushSessionHttpBackend, PushSessionHttpFuture, PushSessionHttpState,
    PushSessionHttpTarget, PushSessionPreferencesRequest, PushSessionRegisterRequest,
    PushSessionRemoveDeviceRequest, push_session_router, register, remove_current_session,
    remove_device,
};
