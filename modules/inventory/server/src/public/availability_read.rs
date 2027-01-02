//! Current stock-availability projection and its source fence.
pub use crate::adapters::availability_read::{
    lock_availability_sources, read_availability, read_availability_by_id,
};
pub use crate::domain::availability::{AvailabilityRow, MAX_ROWS, not_found, validate_row};
