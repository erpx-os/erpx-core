//! Native migration slice for the Inventory stock-transfer detail read.
//!
//! The axum owner route owns the SQL, the bind order, the Company/branch scope,
//! the full TransferRow projection and the response envelope. The retained
//! TypeScript adapter is a strict, fail-closed transport only; no SQL fallback
//! exists for this operation.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    InventoryTransferDetailRead, TransferDetailFuture, not_found, read_transfer_detail,
};
pub use domain::{
    READ_PATH, TransferDetailRequest, TransferDetailResponse, VALUE_COUNT,
};
pub use http::{
    TransferDetailAuthority, TransferDetailAuthorityFuture, TransferDetailTarget, router,
    router_for_holdings, router_for_holdings_with_authority,
};
pub use postgres::{OWNER_SQL, PgInventoryTransferDetailRead, statement};
