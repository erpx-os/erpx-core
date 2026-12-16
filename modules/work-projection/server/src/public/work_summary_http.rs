//! Native Work Projection summary HTTP ingress contract.
pub use crate::adapters::work_summary_http::{
    WorkSummaryActorContext, WorkSummaryBackend, WorkSummaryHttpFuture, WorkSummaryHttpRequest,
    WorkSummaryHttpState, WorkSummaryHttpTarget, WorkSummarySnapshotFacts, work_summary_router,
};
pub use crate::domain::work_summary::{
    WorkDestinationFact, WorkPageQuery, assemble_work_summary, expand_capabilities,
    project_work_page,
};
