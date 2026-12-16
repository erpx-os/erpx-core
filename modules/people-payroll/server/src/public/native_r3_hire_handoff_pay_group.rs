//! Native R3 hire-handoff pay-group owner port, sqlx execution and
//! router for `POST .../people/hire-handoffs/{id}/pay-groups`.
//! Composition mounts `router`/`router_with_ports`; no TypeScript SQL
//! remains in this slice.

pub use crate::adapters::native_r3_hire_handoff_pay_group::*;
