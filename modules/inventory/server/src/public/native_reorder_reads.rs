//! Stable public export for the native reorder-policy list owner slice.
//! Composition mounts `router` behind the gateway entry; no TypeScript
//! fallback is exposed and this crate never edits composition.

pub use crate::adapters::native_reorder_reads::{
    InventoryReorderReadHttpBackend, LIST_PATH, ReorderReadActor, ReorderReadHttpFuture,
    ReorderReadHttpRequest, ReorderReadTarget, forbidden, read_reorder_policies_pg, router,
    scope_required, unavailable, valid_id, valid_slug,
};
