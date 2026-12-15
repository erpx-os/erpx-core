//! Owner-local Work review detail reads (expense / leave /
//! leave evidence) for Work Projection composition.
//!
//! Composition projects the trait request headers and the
//! authorized Work context onto [`DetailActor`], resolves the
//! purchase/feature facts into [`DetailScope`], opens the
//! Holding transaction, and calls [`expense_detail`],
//! [`leave_detail`] and [`leave_evidence`] branch-for-branch;
//! the returned facts mirror the Work Projection
//! `ExpenseDetailFact` / `LeaveDetailFact` / `AttachmentFact`
//! shapes field-for-field (see the adapter module docs for the
//! retained-semantics map and the remaining composition duties).

pub use crate::adapters::work_review_detail::{
    ApprovalStepFact, ApprovalViewFact, AttachmentFact, CONTRACT_VERSION, DetailActor, DetailScope,
    ExpenseDetailFact, LeaveDetailFact, SQL_LEAVE_EVIDENCE_LEGACY, SQL_LEAVE_EVIDENCE_SETS,
    SQL_LEAVE_EVIDENCE_SETS_READ_ONLY, expense_detail, expense_detail_with_port, leave_detail,
    leave_evidence,
};
