//! Workflow-side legacy approval initialization write.
//!
//! [`initialize_legacy_approval`] executes the retained
//! `initializeLegacyApproval` batch (guards, step inserts,
//! instance/record scope+state+version stamps, decision, audit,
//! outbox, notification, assertion cleanup) inside a savepoint on
//! the caller's connection, with the retained constraint-race
//! swallow-and-re-read exit. Request/outcome shapes are
//! field-identical to people-payroll's `legacy_approval_init`
//! port contract; route computation and guard condition texts are
//! composition-supplied (see the adapter module for the binding
//! contract and remaining duties).
pub use crate::adapters::legacy_approval_init::{
    LegacyApprovalGuardConditions, LegacyApprovalRoute, LegacyApprovalRouteStep, LegacyRouteCheck,
    WorkflowLegacyApprovalInitOutcome, WorkflowLegacyApprovalInitRequest,
    initialize_legacy_approval,
};
