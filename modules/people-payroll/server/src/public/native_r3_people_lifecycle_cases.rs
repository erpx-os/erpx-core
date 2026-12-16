//! Native R3 people lifecycle case slice
//! (`POST people/lifecycle/{placements,cases}/{preview,draft,submit}`,
//! `POST people/lifecycle/placements/batch/{preview,submit}`,
//! `POST people/lifecycle/tasks/{id}/complete`): Pg owner
//! reads/units, Organization/Calendar/Collaboration composition
//! ports and router. Composition mounts `router_with_case_ports`;
//! no TypeScript SQL remains here.

pub use crate::adapters::native_r3_people_lifecycle_cases::*;
