//! Native R3 overtime-requests owner ports, sqlx reads and router.
//! Composition mounts `router`/`router_with_reader` with its own
//! `OvertimeApprovalPort`; no TypeScript SQL remains in this slice.

pub use crate::adapters::native_r3_overtime_requests::*;
