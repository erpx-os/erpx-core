//! Public Inventory transfer/transit attachment purchase witness.
//!
//! Composition runs [`authorize_transfer_attachment_purchase_pg`]
//! after the Files generic scope decision for `stock_transfer` /
//! `inventory_transfer` / `inventory_transit` targets allows, on
//! the same connection: current-assignment recheck, transfers
//! history gate and scoped source read (registered plans verbatim),
//! then the single `supply.transfers` capability check at the
//! authorize purpose. [`transfer_attachment_purchase_scope_pg`]
//! supplies the retained service-path scope (image witness +
//! scope purpose) for locks/boundary staging. Locks, boundary
//! guards and the purchase-failure mapping stay composition-side;
//! see the adapter docs for the exact retained contract.
pub use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
pub use crate::adapters::transfer_attachment_purchase::{
    CONTRACT_VERSION, TRANSFER_ATTACHMENT_CAPABILITY, TransferAttachmentOperation,
    TransferAttachmentCtx, TransferAttachmentPurchaseScope, TransferAttachmentPurpose,
    TransferPurchaseTargetKind,
    UnavailableTransferPurchaseAccessPort, authorize_transfer_attachment_purchase_pg, target_kind,
    transfer_attachment_purchase_scope_pg,
};
