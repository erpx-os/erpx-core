//! Public Inventory landed-cost attachment purchase witness.
//!
//! Composition runs [`authorize_landed_cost_attachment_purchase_pg`]
//! after the Files generic-descriptor scope decision for a
//! `landed_cost` target allows, on the same connection: receipt
//! witness + current-assignment recheck (registered plans verbatim)
//! + the three capability checks through the bound
pub use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
pub use crate::adapters::landed_cost_attachment_purchase::{
    CONTRACT_VERSION, LANDED_COST_ATTACHMENT_CAPABILITIES, LANDED_COST_ATTACHMENT_CAPABILITY,
    LANDED_COST_ATTACHMENT_TARGET_TYPE, LandedCostAttachmentOperation, LandedCostCtx,
    LandedCostAttachmentPurchaseScope, LandedCostAttachmentPurpose,
    UnavailableInventoryPurchaseAccessPort, authorize_landed_cost_attachment_purchase_pg,
    landed_cost_attachment_purchase_scope_pg,
};
