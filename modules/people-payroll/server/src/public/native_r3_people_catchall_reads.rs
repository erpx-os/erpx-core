//! Native R3 catch-all reads owner ports, sqlx execution and router
//! (`GET people/hire-handoffs`, `GET people/templates`). Composition
//! mounts `router`/`router_with_readers`; no TypeScript SQL remains in
//! this slice.

pub use crate::adapters::native_r3_people_catchall_reads::*;
