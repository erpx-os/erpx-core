//! PostgreSQL full overtime approval port.
//!
//! Composition binds [`PgOvertimeApprovalFull`] to
//! `OvertimeApprovalPort` for exact retained
//! `approvalView('overtime', …)` parity on the caller's Holding
//! connection (shared core in `expense_approval`); the narrow
//! `PgOvertimeApproval` remains the `_pg` convenience fallback.
//! The OvertimeWorkActor projection gains `role` + `permissions`
//! (assignment role + effective permissions) like the
//! expense/leave work actors.
pub use crate::adapters::overtime_approval::{CONTRACT_VERSION, PgOvertimeApprovalFull};
