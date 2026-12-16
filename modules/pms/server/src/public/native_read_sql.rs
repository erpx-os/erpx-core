//! Stable PMS owner exports for the native read-plan registry.
//!
//! Composition executes the selected statement on its own open unit
//! with the statement's positional company binds; the owner crate
//! mints no authority or session through this port.

pub use crate::adapters::native_read_sql::{
    NativeReadStatement, PMS_RD_ROLLOUT_SETUP_READY, read_statement,
};
