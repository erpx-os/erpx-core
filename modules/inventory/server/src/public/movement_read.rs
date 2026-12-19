//! Current inventory movement-history projection and its source fence.
pub use crate::adapters::movement_read::{
    lock_movement_sources, read_movement_by_id, read_movements,
};
pub use crate::domain::movement::{
    MAX_ROWS, MovementRow, encode_cursor, not_found, parse_cursor, validate_row,
};
