//! Public surface for the native R3 Manufacturing posting-setup owner slice.
//!
//! Composition mounts the router, supplies the backend that resolves the
//! Account session, Company scope, Finance authority, purchased-package
//! admission and workflow command, and runs the owner SQL on the caller's
//! Holding transaction. Consumers never import adapter internals.
pub use crate::adapters::native_r3_posting_setup_http::{
    PostingSetupHttpBackend, PostingSetupHttpFuture, PostingSetupHttpRequest,
    PostingSetupHttpResponse, PostingSetupHttpTarget, posting_setup_router,
};
pub use crate::adapters::native_r3_posting_setup_read::{
    POSTING_SETUP_SQL, PgPostingSetupRead, posting_setup_read_in_unit,
};
pub use crate::application::native_r3_posting_setup::{
    PostingSetupFuture, PostingSetupRepository, manufacturing_posting_setup,
};
pub use crate::domain::native_r3_posting_setup::{PostingSetupActor, Row, validate_rows};
