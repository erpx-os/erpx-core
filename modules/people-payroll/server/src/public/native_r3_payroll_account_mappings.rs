//! Native R3 payroll account-mapping / cost-assignment write
//! slice (`POST people/payroll/pay-groups/{id}/account-mappings`,
//! `POST people/payroll/cost-assignments/{id}/verify`,
//! `POST people/payroll/account-mappings/{id}/approve`): Pg owner
//! reads/units and router. Composition mounts `router`; no
//! TypeScript SQL remains here.

pub use crate::adapters::native_r3_payroll_account_mappings::*;
