//! Public surface for the native Marketing workflow commit route.
pub use crate::native::adapters::native_commit_http::{
    NativeCommitBackend, NativeCommitCommand, NativeCommitFuture, NativeCommitRequest,
    NativeCommitResponse, NativeCommitTarget, native_commit_router,
};
