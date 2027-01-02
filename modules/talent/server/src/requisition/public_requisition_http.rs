//! Owner-local Talent requisition HTTP router.
pub use crate::requisition::adapters_requisition_http::{
    PgTalentPlanBackend, TalentPlanExecuteFuture, TalentPlanExecutePort, TalentPlanExecuteRequest,
    TalentPlanOnlyBackend,
    TalentRequisitionHttpBackend, TalentRequisitionHttpCommand, TalentRequisitionHttpFuture,
    TalentRequisitionHttpRequest, TalentRequisitionHttpResponse, TalentRequisitionHttpTarget,
    TalentRequisitionPlanRequest, talent_requisition_http_router,
    talent_requisition_http_router_for_holdings,
    talent_requisition_http_router_with_plan_executors,
};
