//! Native stock-transfer list slice.
//!
//! Owner-local native execution of the holding-scoped `listTransfers` read.
//! The axum route owns the SQL, the bind order, the Holding/Company isolation,
//! the complete row projection and the response envelope. No TypeScript reader
//! or fallback is behind this route.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{InventoryTransferListRead, TransferListFuture, envelope};
pub use domain::{
    READ_PATH, TransferListRequest, TransferListResponse, VALUE_COUNT, valid_id, valid_slug,
};
pub use http::{
    TransferListAuthority, TransferListAuthorityFuture, TransferTarget, router,
    router_for_holdings, router_for_holdings_with_authority, router_with_reader,
};
pub use postgres::{OWNER_SQL, PgInventoryTransferListRead, statement};
