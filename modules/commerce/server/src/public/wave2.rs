//! Native Commerce wave2 warehouse-master command public facade.
pub use crate::adapters::wave2_postgres::PgWarehouseSave;
pub use crate::warehouses::save::{
    StoredWarehouseReceipt, WarehouseLedgerEntry, WarehouseSaveFuture, WarehouseSaveRepository,
    WarehouseWriteKind, save_warehouse,
};
pub use crate::warehouses::domain::{
    WAREHOUSE_RECORD_TYPE, WAREHOUSE_SAVE_OPERATION, WarehouseSaveInput, WarehouseSavePlan,
};
