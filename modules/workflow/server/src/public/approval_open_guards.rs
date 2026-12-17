//! Public approval-open guard staging ports.
//!
//! Composition stages guards before/around the landed open ports
//! in the same unit: [`stage_open_approval_guards`] (conditions
//! bound from owner registries), [`plan_open_approval_notifications`]
//! (first-step recipients), then
//! [`execute_approval_open_statements`] in unit order.
pub use crate::adapters::approval_open_guards::{
    ApprovalGuardConditions, ApprovalOpenGuardFacts, ApprovalOpenGuardPort, PgApprovalOpenGuards,
    RouteGuardCheck, approval_open_guard_conditions, execute_approval_open_guards,
    execute_approval_open_statements, guard_denied, map_guard_error, plan_open_approval_guards,
    plan_open_approval_notifications, stage_and_execute_open_guards, stage_open_approval_guards,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "workflow.approval-open-guards.v1";
