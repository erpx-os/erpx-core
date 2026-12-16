//! Native R3 people lifecycle extras slice
//! (`POST people/templates/{publish,preview,adopt}`,
//! `POST people/lifecycle/packages/{preview,draft,publish}`,
//! `POST people/lifecycle/position/{preview,bind}`,
//! `POST people/lifecycle/cases/{id}/request-access`,
//! `POST people/lifecycle/tasks/{id}/final-pay`): Pg owner
//! reads/units, Identity-Access attributes/IAM/MFA, readiness and
//! Thai-pack composition ports and router. Composition mounts
//! `router_with_extras_ports`; no TypeScript SQL remains here.

pub use crate::adapters::native_r3_people_lifecycle_extras::*;
