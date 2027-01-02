//! Native Workflow approval vertical for owner record kinds.
//!
//! Owner-local counterparts of every retained TS
//! `approval-planning` export except `staffOverrideGuards`:
//! direct-SQL ports for expense, leave, leave_cancellation and
//! overtime approval cycles on the caller's transaction
//! (`open_owner_approval`, `owner_approval_view`,
//! `current_approval`, `expense_approval_batch_views`,
//! `prepare_owner_decision{,_override,_with_evidence}`,
//! `close_owner_approvals`, `approval_step_block`), the dedicated
//! task branch (`*_staff_*`), `can_override_staff_step`,
//! `task_route`, and `initialize_legacy_approval`. They own the
//! Workflow `approval_instances`/`approval_steps`/
//! `approval_decisions` rows and the idempotency/stale/blocked/
//! self-approval guards. Route computation, live
//! assignment/department/HR authority, expense pool eligibility
//! and notification rows stay with the owning crate and
//! composition; that split is the boundary the cross-owner
//! caller switches must respect.
//!
//! Task approvals keep the dedicated `staff_approval` ports.
//! Legal approvals keep the Legal owner endpoint with document
//! and signer checks; only the read-only `current_approval`
//! serves `legal` here, exactly as the retained TS reader did.
//! `staffOverrideGuards` staging (guard3/4/5 owner condition
//! texts) and the rich TS `ApprovalView` composition
//! (`canOverride`, eligible ids, history, legacy init on blocked
//! reads) remain composition-side duties.
pub use crate::adapters::legacy_approval_init::{
    LegacyApprovalGuardConditions, LegacyApprovalRoute, LegacyApprovalRouteStep, LegacyRouteCheck,
    WorkflowLegacyApprovalInitOutcome, WorkflowLegacyApprovalInitRequest,
    initialize_legacy_approval,
};
pub use crate::adapters::staff_approval::{
    ApprovalInstance, ApprovalStepInfo, CloseOwnerApprovals, DecisionOverride,
    ExpenseApprovalBatchViews, OpenOwnerApproval, PrepareOwnerDecision, StaffApprovalStep,
    StaffApprovalView, StaffDecision, StepBlockFacts, ViewOwnerApproval, approval_step_block,
    close_owner_approvals, current_approval, expense_approval_batch_views, open_owner_approval,
    owner_approval_view, prepare_owner_decision,
    prepare_owner_decision_guarded_with_evidence_and_next_recipients,
    prepare_owner_decision_override, prepare_owner_decision_override_with_next_recipients,
    prepare_owner_decision_with_evidence, prepare_owner_decision_with_evidence_and_next_recipients,
    route_blocked,
};
pub use crate::adapters::staff_override::can_override_staff_step;
pub use crate::adapters::task_route::{
    TaskDepartmentRouteFact, TaskDepartmentRoutePort, TaskRoute, TaskRouteScope, task_route,
};
pub use crate::domain::staff_override::{
    StaffOverridePersonFact, StaffStepOverrideActor, StaffStepOverrideContext,
};
