//! Full-parity owner-local expense approval port (see the adapter
//! module docs for provenance and the precise remaining flow
//! narrowing).
//!
//! Binding: composition constructs [`PgExpenseApprovalFull`] with
//! an [`ExpenseFlowPort`] adapter over the workflow
//! `PgExpenseFlowResolver` (its `ExpenseFlowFactsPort` surface is
//! implemented from the landed people-payroll route/pool fns) and
//! the files attachment-feature verdict, then passes it to
//! `read_expense_work_rows`. [`NarrowExpenseFlow`] retains the
//! previous narrow step read for fallback/tests. For the native
//! R3 receipt view arm, composition calls
//! [`PgExpenseApprovalView::view_on`] (or [`approval_view_value`]
//! directly) inside its own unit.

pub use crate::adapters::expense_approval::{
    CONTRACT_VERSION, ExpenseFlowPort, NarrowExpenseFlow, PgExpenseApprovalFull,
    PgExpenseApprovalView, approval_view_value, has_workflow_permission, policy_step,
    workflow_role_for_step,
};
