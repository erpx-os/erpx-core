//! Composition-facing surface for the executing Commerce owner read route.
//! The lead mounts `router`/`router_for_holdings` in platform/composition;
//! the pool-backed route runs the allow-listed planner statement in Rust
//! and returns typed JSON rows. `PgCommerceRead` serves composition units
//! that already hold a caller connection.
pub use crate::adapters::native_commerce_read_exec::{
    CommerceReadTarget, PgCommerceRead, READ_EXECUTE_PATH, command_plan_executes, resolve_read,
    router, router_for_holdings, run_lock_on_pool, run_on_pool, sql_with_dollar_binds,
};
