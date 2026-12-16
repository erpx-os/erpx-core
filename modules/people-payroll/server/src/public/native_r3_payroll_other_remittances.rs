//! Native R3 payroll other-remittance write slice
//! (`POST people/payroll/runs/{id}/other-remittances`,
//! `.../bank-evidence`, `.../bank-evidence/ignore`,
//! `POST people/payroll/runs/{id}/remit`): Pg owner reads/units,
//! finance journal/money/bank ports and router. Composition
//! mounts `router_with_ports_external`; `router` answers 503
//! from the fail-closed ports until bound. No TypeScript SQL
//! remains here.

pub use crate::adapters::native_r3_payroll_other_remittances::*;
