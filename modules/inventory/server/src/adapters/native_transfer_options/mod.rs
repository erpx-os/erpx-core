//! Native owner slice for the warehouse-transfer options GET read.
//!
//! `application` owns the retained gate order and SQL binds;
//! `postgres` owns the Commerce options port statements;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount, the account proof, actor projection,
//! enforcement mode and every port binding. The retained TypeScript
//! presenter chain stays live until composition mounts this router
//! behind a gateway entry.

pub mod application;
pub mod backend;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    TransferOptionsActor, TransferOptionsCommerceData, TransferOptionsData,
    TransferOptionsReadPort, UnavailableTransferOptionsReadPort, read_transfer_options_pg,
};
pub use backend::{
    LocalTransferOptionsBackend, SystemTransferOptionsClock, TransferOptionsActorFuture,
    TransferOptionsActorPort, UnavailableTransferOptionsActorPort,
    UnavailableTransferOptionsPurchasePort,
};
pub use domain::{
    OPTIONS_PATH, TRANSFER_CAPABILITIES, access_changed_department, access_changed_permission,
    access_changed_stale, package_required, permission_required, scope_required, unavailable,
    valid_id, valid_slug,
};
pub use http::{
    InventoryTransferOptionsHttpBackend, TransferOptionsHttpFuture, TransferOptionsHttpRequest,
    TransferOptionsTarget, router,
};
#[allow(unused_imports)]
pub use postgres::{
    PgTransferOptionsReadPort, SQL_STOCK_AVAILABLE, SQL_WAREHOUSES_ACTIVE, STOCK_KIND,
    WAREHOUSES_KIND, stock_statement, warehouses_statement,
};
