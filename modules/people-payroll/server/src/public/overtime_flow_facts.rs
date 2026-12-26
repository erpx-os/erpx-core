//! Owner-local overtime flow facts (route + saved-step pool).
//!
//! Composition binds [`PgOvertimeFlowFacts`] wherever the
//! retained overtime facts are consumed (setup/preview/submit
//! route, approvalView eligible-seed expansion): inherent reads
//! mirroring the TS `ApprovalRoute` step shape, mapped 1:1 —
//! the expense/leave `*_flow_facts` precedent. Overtime is
//! exempt from workflow flow enrichment and has no workflow
//! flow kind, so there is no workflow trait to bind yet.
pub use crate::adapters::overtime_flow_facts::{
    OvertimeActualsError, OvertimeActualsOutcome, OvertimeApprovalClosePort,
    OvertimeApprovalOpenPort, OvertimeApprovalOpenStep, OvertimeApprovalPreparePort,
    OvertimeCloseRequest, OvertimeDecisionApplication, OvertimeDecisionRowFacts,
    OvertimeFlowFactsActor, OvertimeFlowRouteFact, OvertimeFlowRouteStepFact,
    OvertimePrepareOutcome, OvertimePrepareRequest, OvertimePreviewInput, OvertimePreviewOutcome,
    OvertimePreviewStaffFacts, OvertimeReviewerFact, OvertimeSubmissionOpenInput,
    OvertimeSubmissionOpenRequest, OvertimeSubmitDecision, OvertimeSubmitRowFacts,
    OvertimeSubmitVerdict, OvertimeWithdrawalClose, PgOvertimeFlowFacts,
    overtime_actuals_decision, overtime_decision_next_state, overtime_minutes,
    overtime_preview_snapshot_json, overtime_setup_blockers, overtime_submission_open_request,
    overtime_submit_decision,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.overtime-flow-facts.v1";
