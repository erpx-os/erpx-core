//! Public approval-decision guard staging ports.
//!
//! Composition stages guards around the landed decision ports in
//! the same unit: [`stage_decision_guards`] (conditions bound from
//! owner registries), the landed decide writes, then
//! [`plan_decision_notifications`] executed via
//! [`execute_decision_notifications`] (or the combined
//! [`plan_and_execute_decision_notifications`]) on the caller's
//! connection in retained order.
pub use crate::adapters::approval_decision_guards::{
    ApprovalDecisionGuardConditions, ApprovalDecisionGuardFacts, ApprovalDecisionGuardPort,
    execute_decision_notifications, plan_and_execute_decision_notifications, plan_decision_guards,
    plan_decision_notifications, stage_and_execute_decision_guards, stage_decision_guards,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "workflow.approval-decision-guards.v1";
