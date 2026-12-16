//! Public shim for the purchase-row projection (r25) successor: the
//! byte-identical Rust renderer and the account purchase-source handler
//! over the mounted native read registry. Only these items are exposed
//! from the private adapter module.
pub use crate::adapters::purchase_row_projection::{
    PurchaseSourceRow, crm_purchase_row_projection, read_purchase_source_account, select_body_sql,
};
