//! Native R3 people organization writes slice
//! (`POST people/organization/levels/{id}/default-leave`,
//! `POST people/organization/acceptance/submit|review|revoke`):
//! Pg owner reads/units and router. Composition mounts `router`;
//! no TypeScript SQL remains here.

pub use crate::adapters::native_r3_people_org_writes::*;
