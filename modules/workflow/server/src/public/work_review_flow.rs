//! Public Work review flow port for Work Projection F4
//! (`getWorkReview` flow branch).
//!
//! Composition binding contract: on the caller's Holding
//! connection, resolve the authorized actor facts
//! (`FlowResolutionActor` plus the policy instant), construct the
//! combined flow resolver with the People Payroll expense/leave
//! guards and expense/request route facts bound (the same binding
//! the Work Projection routing probe already constructs in
//! `platform/composition/src/work_probe.rs`), then call
//! [`read_work_review_flow`] with the review `flow_kind` and record
//! id. Map the returned facts 1:1 onto the work-projection
//! `FlowFact`/`FlowStepFact` for `WorkIntakeReviewBackend::flow`;
//! see `.scratch/dev/lanes/r11w10/REPORT.md` for the exact adapter
//! snippet. Unmatched kinds, missing and foreign records fail
//! NotFound (`FLOW_NOT_FOUND`) before mapping.
pub use crate::adapters::work_review_flow::read_work_review_flow;
pub use crate::domain::work_review_flow::{
    WorkReviewFlowFacts, WorkReviewFlowStepFacts, work_review_flow_facts, work_review_flow_kind,
};
