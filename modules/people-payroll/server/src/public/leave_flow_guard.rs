//! Owner-local workforce purchase guard for Workflow flow reads.
//!
//! Composition binds `require_leave_flow_read` against the Workflow
//! `WorkforceFlowPurchaseGuard` port for `leave` records.
pub use crate::adapters::leave_flow_guard::{
    WorkforceFlowActor, WorkforcePurchasedAccess, require_leave_flow_read,
    require_payroll_flow_access,
};
