//! Native owner slice for the inventory reorder-policy list GET read.
//!
//! `application` owns the retained gate order and SQL binds;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount, the account proof, actor projection and
//! the connection. The retained TypeScript route and adapter stay live
//! until composition mounts this router behind a gateway entry.

pub mod application;
pub mod domain;
pub mod http;

pub use application::{ReorderReadActor, read_reorder_policies_pg};
pub use domain::{LIST_PATH, forbidden, scope_required, unavailable, valid_id, valid_slug};
pub use http::{
    InventoryReorderReadHttpBackend, ReorderReadHttpFuture, ReorderReadHttpRequest,
    ReorderReadTarget, router,
};
