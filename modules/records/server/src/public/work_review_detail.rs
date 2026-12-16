//! Public Work review detail ports for Work Projection F4
//! (`getWorkReview` request/task branches).
//!
//! Composition binding contract: on the caller's serializable
//! Holding transaction, resolve the actor's selected-work scope and
//! run the retained visibility reads (`requestAccess` for requests;
//! the task row's own SQL visibility arms for tasks), then call
//! [`read_work_review_request_detail`] with the resolved
//! [`EmployeeRequestWorkAccess`] facts, or
//! [`read_work_review_task_detail`] with the Workflow approval view,
//! decision flag and start/completion route blockers. Map the
//! returned facts 1:1 onto the work-projection `RequestDetailFact` /
//! `TaskDetailFact` for `WorkIntakeReviewBackend::request_detail` /
//! `task_detail`; see `.scratch/dev/lanes/r11w04/REPORT.md` for the
//! exact adapter snippet. Invisible or missing rows fail NotFound
//! (`REQUEST_NOT_FOUND` / `TASK_NOT_FOUND`) before mapping.
pub use crate::adapters::work_review_detail::{
    read_work_review_request_detail, read_work_review_task_detail,
};
pub use crate::domain::work_review_detail::{
    ApprovalStepFacts, ApprovalViewFacts, AttachmentFacts, CONTRACT_VERSION, RequestDetailFacts,
    RequestDetailRow, RequestItemFacts, TaskApprovalFacts, TaskDetailAccess, TaskDetailFacts,
    TaskDetailRow, request_detail, request_items, task_detail,
};
