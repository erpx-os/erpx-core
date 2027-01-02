//! Native Agent owner lock public facade.
//!
//! Registry for the mounted caller-unit `agent/lock-plan` route. The route
//! returns the fixed statement for the caller to execute on its own unit; the
//! owner never opens or holds the lock itself.
pub use crate::owner_write::native_lock_sql::{
    AG_LOCK_APPROVED_ASSIGNMENT, AG_LOCK_ASSIGNED_POOL, AG_LOCK_GATEWAY_HOLDING,
    AG_LOCK_PRIVATE_SESSION, AG_LOCK_PROVIDER_SOURCES, AG_LOCK_REQUEST_BUDGET,
    NativeLockStatement, is_lock, lock_statement,
};
