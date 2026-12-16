//! Owner-local PG port of the Finance attachment command
//! boundary (`financeAttachmentCommandBoundary`).
//!
//! Composition calls `finance_attachment_boundary_begin` at the
//! start of its Files unit (no handle ⇒ no boundary work), runs
//! its business writes, then `finance_attachment_boundary_after`
//! before commit — supplying one
//! `FinanceAttachmentCommandBoundaryPorts` binding (Commercial
//! purchase boundaries, Identity/Workflow authority guards and
//! assertions, per-owner source locks). Trait defaults fail
//! loud. Finance-owned lock plans, source-guard assertions
//! (via the ports), deferred-effects flush, and assertion
//! clearing execute in retained TS order.
pub use crate::adapters::attachment_command_boundary::{
    FinanceAssertionPlan, FinanceAttachmentBoundary, FinanceAttachmentCommandBoundaryPorts,
    FinanceSourceLockGroup, document_owner_guard_kind, finance_attachment_boundary_after,
    finance_attachment_boundary_begin,
};
