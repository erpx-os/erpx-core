//! Owner-local purchase-access port for Workflow flow reads.
//!
//! Composition binds these against the Workflow
//! `InventoryFlowPurchaseGuard` port (count/transfer access facts);
//! the decoration and derivation stay in the Workflow crate.
pub use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPackageDecisionCode,
    InventoryPurchaseAccessPort, InventoryPurchasedAccess, InventoryPurchasedAccessCodes,
    InventoryPurchasedAccessCodesPort, UnavailableInventoryPurchasedAccessCodesPort,
    require_count_flow_read, require_transfer_flow_read,
};
