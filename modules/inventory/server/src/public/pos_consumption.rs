//! Inventory-owned POS consumption on the caller's owner transaction.
pub use crate::adapters::pos_consumption::{
    PosConsumptionPart, consume_pos_parts, require_pos_consumption_date, return_pos_parts,
};
