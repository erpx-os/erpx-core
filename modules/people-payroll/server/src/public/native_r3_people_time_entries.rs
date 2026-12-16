//! Native R3 people time-entry write slice
//! (`POST people/time-entries`,
//! `POST people/time-entries/{id}`,
//! `POST people/time-entries/{id}/reject|approve`): Pg owner
//! reads/units, files attachment-binding composition port and
//! router. Composition mounts `router_with_attachment_port`; no
//! TypeScript SQL remains here.

pub use crate::adapters::native_r3_people_time_entries::*;
