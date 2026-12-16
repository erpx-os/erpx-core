//! Payroll `otherFlowWork` rows for the Work Projection snapshot.
//!
//! [`read_payroll_other_flow_work_rows_pg`] executes the registered
//! owner work-rows read on the caller's serializable Holding
//! transaction and maps each row onto the Work Projection
//! `otherFlowWork` payroll shape (`PayrollOtherFlowWorkRow`):
//! `title` is the run `pay_date`, `archived_at`/`source_type` are
//! always `None` (the native row carries neither, so both retained
//! skip predicates stay inert for payroll), and `created_by` binds
//! the retained own gate. Composition binds this as the payroll arm
//! of its other-flow rows probe; no HTTP transport is involved.
pub use crate::adapters::payroll_work_rows::{
    PayrollOtherFlowWorkRow, payroll_other_flow_work_row, read_payroll_other_flow_work_rows_pg,
};
