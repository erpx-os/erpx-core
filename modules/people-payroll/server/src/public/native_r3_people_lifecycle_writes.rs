//! Native R3 people lifecycle write slice
//! (`POST people/lifecycle/settings`, `POST people/lifecycle/rehire`,
//! `POST people/lifecycle/{placements,cases}/{id}/cancel`): Pg owner
//! reads/units, org-graph composition port and router. Composition
//! mounts `router_with_org_guard`; no TypeScript SQL remains here.

pub use crate::adapters::native_r3_people_lifecycle_writes::*;
