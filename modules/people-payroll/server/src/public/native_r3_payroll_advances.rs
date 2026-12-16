//! Native R3 payroll advance write slice
//! (`POST people/payroll/advances`,
//! `POST people/payroll/advances/{id}/decide`): Pg owner
//! reads/units, collaboration notice port and router.
//! Composition mounts `router_with_notice_port`;
//! `FailClosedAdvanceNotice` answers 503 until bound. No
//! TypeScript SQL remains here.

pub use crate::adapters::native_r3_payroll_advances::*;
