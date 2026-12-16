//! Public Inventory count attachment command boundary.
//!
//! Composition runs [`count_attachment_source_read_locks_pg`]
//! before its business reads and
//! [`count_attachment_boundary_begin`] /
//! [`count_attachment_boundary_after`] around its business
//! writes for `stock_count` / `inventory_stock_count` Files
//! operations, on the same connection: registered row/table locks
//! and guard assertions execute owner-side verbatim, while
//! Commercial purchase boundaries/locks, Identity/Workflow
//! authority guards, finance leases/deferred effects, and quality
//! locks arrive through the bound
//! [`CountAttachmentCommandBoundaryPorts`]. The retained
//! `23514 count-file-` failure mapping is
//! [`count_attachment_failure`]; see the adapter docs for the
//! exact retained contract.
pub use crate::adapters::count_attachment_command_boundary::{
    CONTRACT_VERSION, CountAttachmentBoundaryScope, CountAttachmentCommandBoundary,
    CountAttachmentCommandBoundaryPorts, count_attachment_boundary_after,
    count_attachment_boundary_begin, count_attachment_failure,
    count_attachment_source_read_locks_pg, count_file_source_guard_kind, count_guard_condition,
};
pub use crate::adapters::count_attachment_purchase::CountAttachmentPurchaseScope;
pub use crate::adapters::flow_purchase_guard::{InventoryEnforcementMode, InventoryFlowActor};
