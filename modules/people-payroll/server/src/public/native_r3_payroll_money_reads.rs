//! Native R3 payroll money-reads owner port, sqlx execution and router.
//! Composition mounts `router`/`router_with_reader`; the retained Next
//! catch-all stays in place until the lead cuts over.

pub use crate::adapters::native_r3_payroll_money_reads::*;
