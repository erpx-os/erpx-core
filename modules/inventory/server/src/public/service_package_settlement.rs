//! Raw native Service v1 observation; this grants no stock or package writes.
pub const CONTRACT: &str = "inventory.service-package-settlement.v1";
pub use crate::adapters::service_package_settlement::{
    CurrentServiceInventorySettlement, ServiceInventorySettlementEvent,
    ServiceInventorySettlementObservation, ServiceInventorySettlementOrder,
    ServiceInventorySettlementReferences, ServiceInventorySettlementReservation,
    lock_service_inventory_settlement, read_service_inventory_settlement,
};
