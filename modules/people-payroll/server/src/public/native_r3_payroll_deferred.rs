//! Native R3 deferred payroll reads owner port, sqlx execution and router.
//! Composition mounts `router`/`router_with_reader` with the cross-owner
//! ports (benefits, finance, purchase); the retained Next catch-all stays
//! in place until the lead cuts over.

pub use crate::adapters::native_r3_payroll_deferred::*;
