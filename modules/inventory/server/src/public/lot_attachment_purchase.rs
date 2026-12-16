//! Public Inventory lot attachment read witness.
//!
//! Composition runs [`authorize_inventory_lot_attachment_read_pg`]
//! immediately after the Files generic scope decision for
//! `inventory_lot` reads: the selected capability
//! (`supply.stock` when its history decision is `GRANTED`, else
//! `inventory.stock-core`) is enforced at the `history` purpose
//! through the bound [`InventoryPurchasedAccessCodesPort`], whose
//! raw decision codes surface verbatim on denial. See the adapter
//! docs for the exact retained contract and the composition
//! binding over the Commercial reader.
pub use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPackageDecisionCode, InventoryPurchasedAccessCodes,
    InventoryPurchasedAccessCodesPort, UnavailableInventoryPurchasedAccessCodesPort,
};
pub use crate::adapters::lot_attachment_purchase::{
    CONTRACT_VERSION, LOT_ATTACHMENT_TARGET_TYPE, LOT_CORE_CAPABILITY, LOT_SUPPLY_CAPABILITY,
    LotAttachmentOperation, authorize_inventory_lot_attachment_read_pg, lot_attachment_capability,
};
