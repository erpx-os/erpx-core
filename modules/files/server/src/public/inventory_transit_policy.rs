//! Files-owned inventory-transit attachment policy and composition port.
//!
//! Pure decisions live in `domain::inventory_transit_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` against the registered Inventory plan
//! `RD_TRANSIT_ATTACHMENT_DESCRIPTOR`, the caller must still validate
//! the registered Files policy entry, and the responsible-Branch
//! selection stays purpose-dependent exactly as in TypeScript.
//! `authorize_inventory_transit_attachment_target` returns `Ok(None)`
//! outside `inventory_transit` so composition can fall through to the
//! next branch, exactly as in TypeScript.
pub use crate::application::inventory_transit_policy::{
    InventoryTransitFactsPort, authorize_inventory_transit_attachment_target,
};
pub use crate::domain::inventory_transit_policy::Operation as InventoryTransitOperation;
pub use crate::domain::inventory_transit_policy::{
    InventoryTransitActor, InventoryTransitFacts, InventoryTransitScope,
    InventoryTransitTargetKind, inventory_transit_required_permission,
    inventory_transit_responsible_branch, inventory_transit_scope, target_kind,
};
