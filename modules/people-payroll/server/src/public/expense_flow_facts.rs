//! Owner-local expense flow facts for Workflow flow resolution.
//!
//! Composition binds [`PgExpenseFlowFacts`] behind the workflow
//! `ExpenseFlowFactsPort` trait: `expense_route` /
//! `expense_pool_candidates` / `expense_spending_users` are inherent
//! reads with identical inputs/outputs to the trait (own fact
//! structs mirroring the workflow fields, local actor mirroring
//! `FlowResolutionActor`), mapped 1:1 by composition — the
//! `PgCommerceOrderFlowFacts` precedent. Route/pool reads execute
//! the landed `expense_route` / `expense_pool_candidates` owner
//! fns verbatim with the PG department/identity ports.
pub use crate::adapters::expense_flow_facts::{
    ExpenseApprovalClosePort, ExpenseApprovalOpenPort, ExpenseApprovalOpenStep,
    ExpenseApprovalPreparePort, ExpenseCancelDecision, ExpenseCancelOutcome, ExpenseCloseRequest,
    ExpenseDecisionApplication, ExpenseDecisionArm, ExpenseDecisionEvidenceActor,
    ExpenseDecisionPre, ExpenseFlowFactsActor, ExpenseFlowRouteFact, ExpenseFlowRouteRequest,
    ExpenseFlowRouteStepFact,
    ExpensePoolEvidenceInput, ExpensePrepareOutcome, ExpensePrepareRequest,
    ExpenseSubmissionOpenRequest, ExpenseSubmitDecision, ExpenseSubmitError, ExpenseSubmitOutcome,
    ExpenseSubmitStaffFacts, NoExpenseApprovalClosePort, NoExpenseApprovalOpenPort,
    NoExpenseApprovalPreparePort, PgExpenseFlowFacts, expense_cancel_decision,
    expense_decision_person, expense_decision_pre_gates, expense_pool_evidence_json,
    expense_submission_open_request, expense_submit_decision, override_decision_evidence_json,
    plain_decision_evidence_json,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-flow-facts.v1";
