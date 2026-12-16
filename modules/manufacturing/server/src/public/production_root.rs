//! Public surface for the native Manufacturing production root.
//!
//! Composition mounts the router and supplies the backend: the native
//! transport forwards, the wave-3 accounting transport, session/Company
//! scope resolution, and the retained order backend. Consumers never
//! import adapter internals.
pub use crate::adapters::production_root_http::{
    ProductionRootBackend, ProductionRootFuture, ProductionRootHttpRequest,
    ProductionRootHttpResponse, ProductionRootHttpTarget, production_root_router,
};
pub use crate::domain::production_root::{RootDispatch, classify, encode_component};
