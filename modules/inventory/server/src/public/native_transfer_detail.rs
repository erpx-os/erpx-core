//! Stable public export for the native stock-transfer detail owner slice.
//! Composition mounts `router_for_holdings`; no TypeScript fallback is exposed.

pub use crate::adapters::native_transfer_detail::{
    InventoryTransferDetailRead, OWNER_SQL, PgInventoryTransferDetailRead, READ_PATH,
    TransferDetailAuthority, TransferDetailAuthorityFuture, TransferDetailFuture,
    TransferDetailRequest, TransferDetailResponse, TransferDetailTarget, VALUE_COUNT, not_found,
    read_transfer_detail, router, router_for_holdings, router_for_holdings_with_authority,
    statement,
};
