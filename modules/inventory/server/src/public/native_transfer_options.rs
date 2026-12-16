//! Stable public export for the native transfer-options owner slice.
//! Composition mounts `router` behind the gateway entry; no TypeScript
//! fallback is exposed and this crate never edits composition.

pub use crate::adapters::native_transfer_options::{
    InventoryTransferOptionsHttpBackend, LocalTransferOptionsBackend, OPTIONS_PATH,
    PgTransferOptionsReadPort, SQL_STOCK_AVAILABLE, SQL_WAREHOUSES_ACTIVE, STOCK_KIND,
    SystemTransferOptionsClock, TRANSFER_CAPABILITIES, TransferOptionsActor,
    TransferOptionsActorFuture, TransferOptionsActorPort, TransferOptionsCommerceData,
    TransferOptionsData, TransferOptionsHttpFuture, TransferOptionsHttpRequest,
    TransferOptionsReadPort, TransferOptionsTarget, UnavailableTransferOptionsActorPort,
    UnavailableTransferOptionsPurchasePort, UnavailableTransferOptionsReadPort, WAREHOUSES_KIND,
    access_changed_department, access_changed_permission, access_changed_stale, package_required,
    permission_required, read_transfer_options_pg, router, scope_required, stock_statement,
    unavailable, valid_id, valid_slug, warehouses_statement,
};
