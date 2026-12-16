//! Public Inventory transfer attachment command boundary.
//!
//! Composition calls [`transfer_attachment_boundary_begin`] at the
//! start of its Files unit (no handle ⇒ no boundary work), runs
//! its business writes, then [`transfer_attachment_boundary_after`]
//! before commit — supplying one
//! [`TransferAttachmentCommandBoundaryPorts`] binding (Commercial
//! purchase boundaries, Identity/Workflow authority guards and
//! assertion inserts, finance deferred-effects flush). Trait
//! defaults fail loud. Inventory-owned row locks, owner/authority
//! guard assertions (via the ports), and assertion clearing
//! execute in retained TS order; a guard denial surfaces as the
//! retained `409 TRANSFER_ATTACHMENT_CHANGED`.
pub use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
pub use crate::adapters::transfer_attachment_command_boundary::{
    CONTRACT_VERSION, TransferAttachmentBoundaryScope, TransferAttachmentCommandBoundary,
    TransferAttachmentCommandBoundaryPorts, transfer_attachment_boundary_after,
    transfer_attachment_boundary_begin, transfer_attachment_failure, transfer_authority_guard_kind,
    transfer_guard_condition, transfer_owner_guard_kind, transfer_row_lock_kind,
};
pub use crate::adapters::transfer_attachment_purchase::{
    TransferAttachmentPurchaseScope, TransferPurchaseTargetKind,
};
