//! Native R3 people directory-access slice
//! (`POST people/directory/{person}/invite|grant|revoke`,
//! `POST people/directory/{person}/invitations/{id}/retry|revoke`):
//! Pg owner reads/invitation writes, IAM composition ports and
//! router. Composition mounts `router_with_ports_external`.

pub use crate::adapters::native_r3_people_directory_access::*;
