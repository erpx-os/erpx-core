//! Native R3 payroll-run writes owner port, sqlx execution and router.
//! Composition mounts `router` with the cross-owner ports (money,
//! journal, files, attachments, notifications, modules, benefits);
//! the retained Next catch-all stays in place until the lead cuts over.

pub use crate::adapters::native_r3_payroll_run_writes::*;
