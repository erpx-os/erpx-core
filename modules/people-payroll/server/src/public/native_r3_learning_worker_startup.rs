//! Native R3 Learning worker-startup owner port, sqlx execution and
//! router for the workspace/accounts/prepare/preview/submit/cancel
//! subpaths. Composition mounts `router`/`router_with_ports`; no
//! TypeScript SQL remains in this slice.

pub use crate::adapters::native_r3_learning_worker_startup::*;
