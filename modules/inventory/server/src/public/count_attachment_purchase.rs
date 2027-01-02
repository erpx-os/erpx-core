//! Public Inventory count attachment purchase witness.
//!
//! Composition runs [`authorize_count_attachment_purchase_pg`]
//! after the Files generic-descriptor scope decision for a
//! `stock_count` / `inventory_stock_count` target allows, on the
//! same connection: marked/quality/standard scope resolution
//! (registered plans verbatim, marked authority through the bound
//! [`MarkedCountAuthorityPort`]) + the purchased read + capability
//! checks (enforced for marked witnesses). Source locks, the
//! command boundary over the returned scope, and the
//! purchase-failure mapping stay composition-side; see the adapter
//! docs for the exact retained contract.
pub use crate::adapters::count_attachment_purchase::{
    CONTRACT_VERSION, COUNT_ATTACHMENT_CAPABILITY, CountAttachmentCtx, CountAttachmentOperation,
    CountAttachmentPurchaseScope, CountAttachmentPurpose, UnavailableInventoryPurchaseAccessPort,
    authorize_count_attachment_purchase_pg, count_attachment_purchase_scope_pg,
    is_count_attachment_target,
};
pub use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
pub use crate::adapters::marked_count_authority::MarkedCountAuthorityPort;
