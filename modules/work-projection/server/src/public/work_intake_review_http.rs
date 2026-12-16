//! Native Work Projection intake/review HTTP ingress contract.
pub use crate::adapters::work_intake_review_http::{
    query_param, work_intake_review_router, WorkIntakeReviewActorContext, WorkIntakeReviewBackend,
    WorkIntakeReviewHttpRequest, WorkIntakeReviewHttpState, WorkIntakeReviewHttpTarget,
};
pub use crate::domain::work_intake_review::{IntakeBranch, ReviewKind, WorkforcePresentationFacts};
