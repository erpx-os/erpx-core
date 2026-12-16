//! Owner-local leave flow facts for Workflow flow resolution.
//!
//! Composition binds [`PgLeaveFlowFacts`] behind a workflow leave
//! facts trait (to be added shaped like `ExpenseFlowFactsPort`):
//! `leave_route_steps` is the fresh people route (named manager or
//! top-level holding owner, then independent HR) and
//! `leave_pool_candidates` the saved-step singleton — inherent
//! reads with identical inputs/outputs to the workflow facts,
//! mapped 1:1 by composition (the `PgExpenseFlowFacts` precedent).
pub use crate::adapters::leave_flow_facts::{
    LeaveFlowFactsActor, LeaveFlowRouteStepFact, PgLeaveFlowFacts,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.leave-flow-facts.v1";
