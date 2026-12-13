//! Owner-local leave work-rows port for Work Projection.
//!
//! Composition/WP binding skips the job for beta actors and applies
//! the production `people_payroll` module gate itself, projects the
//! authorized context onto [`LeaveWorkActor`], resolves the
//! `people.leave` purchase fact on the caller's connection, binds
//! [`LeaveApprovalPort`] to the full Workflow `approvalView` +
//! `getLeave` reads (or [`PgLeaveApproval`] for the narrow
//! owner-local fallback), and calls [`read_leave_work_rows`] on
//! the Holding transaction; the retained presentation is the WP
//! `leave_items` mapper over [`LeaveWorkRow`].
pub use crate::adapters::leave_work::{
    CONTRACT_VERSION, LEAVE_WORK_TYPE, LeaveApprovalFacts, LeaveApprovalFuture, LeaveApprovalPort,
    LeaveWorkActor, LeaveWorkPurchase, LeaveWorkRow, LeaveWorkSourceRow, NoLeaveApprovalPort,
    PgLeaveApproval, purchase_visible, read_leave_work_rows, read_leave_work_rows_pg,
};
