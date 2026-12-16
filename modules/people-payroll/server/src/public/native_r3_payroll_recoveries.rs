//! Native R3 payroll recovery write slice
//! (`POST people/payroll/runs/{id}/recoveries`,
//! `POST people/payroll/recoveries/{id}/consent|review|recognize`):
//! Pg owner reads/units, finance money/journal and PMS module
//! composition ports and router. Composition mounts
//! `router_with_ports_external`; no TypeScript SQL remains here.

pub use crate::adapters::native_r3_payroll_recoveries::*;
