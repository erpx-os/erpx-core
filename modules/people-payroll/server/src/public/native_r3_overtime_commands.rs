//! Native R3 overtime-requests command ports, sqlx writes and router.
//! Composition mounts `router`/`router_with_ports` with its own
//! preview/command ports; no TypeScript SQL remains in this slice.

pub use crate::adapters::native_r3_overtime_commands::*;
