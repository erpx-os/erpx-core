//! Full-parity owner-local leave approval port (see the adapter
//! module docs for provenance and the precise remaining narrowing
//! around write-side legacy initialization).
//!
//! Binding: composition constructs [`PgLeaveApprovalFull`] (unit
//! struct — no bool selection inputs; leave work facts carry no
//! requirements/attachment selection) and passes it to
//! `read_leave_work_rows` in place of the narrow `PgLeaveApproval`
//! fallback. `read_leave_work_rows_pg` keeps binding the narrow
//! fallback, exactly as the expense `_pg` convenience kept
//! `PgExpenseApproval`; composition switches explicitly.

pub use crate::adapters::expense_approval::{policy_step, workflow_role_for_step};
pub use crate::adapters::leave_approval::{
    CONTRACT_VERSION, PgLeaveApprovalFull, has_workflow_permission, independent_of_request,
    superior_by_level,
};
