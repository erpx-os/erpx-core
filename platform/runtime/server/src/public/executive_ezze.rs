//! Public surface for the native Ezze demo wrapper stack.
//!
//! The lead mounts `executive_ezze_router` once the exact-path mount
//! decision is settled, with a composition backend that resolves the
//! actor and supplies the two native Ezze envelope reads.
pub use crate::adapters::executive_ezze_http::{
    ExecutiveEzzeBackend, ExecutiveEzzeFuture, executive_ezze_router,
};
pub use crate::application::executive_ezze::{
    ExecutiveEzzeReads, EzzeDemo, EzzeFailure, execute_ezze_demo,
};
pub use crate::domain::executive_ezze::{
    CODE_CONTEXT_CHANGED, CODE_REQUEST_INVALID, CODE_RESPONSE_INVALID, EzzeActor, EzzeMetrics,
    EzzeNarrative, MAX_CONTENT_UTF16, MAX_REQUEST_BYTES, MAX_SAFE, expected_context,
    narrative_request_valid, parse_metrics, parse_narrative, safe_integer, same_set, verified_data,
};
