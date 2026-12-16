//! Native R3 people organization drafts slice
//! (`POST people/organization/drafts`,
//! `POST people/organization/drafts/{id}/save|discard|rebase|preview|submit|continue`):
//! Pg owner store/data/recommendation ports, relocation/GPO/
//! cancel composition ports and router. Composition mounts
//! `router_with_ports_external`.

pub use crate::adapters::native_r3_people_org_drafts::*;
