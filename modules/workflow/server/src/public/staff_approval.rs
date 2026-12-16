//! Native Workflow approval ports for Staff Work.
pub use crate::adapters::staff_approval::{
    DecisionOverride, OpenStaffApproval, StaffApprovalStep, StaffApprovalView, StaffDecision,
    close_staff_approvals, open_staff_approval, prepare_staff_decision,
    prepare_staff_decision_override, prepare_staff_decision_with_evidence, staff_approval_view,
};
