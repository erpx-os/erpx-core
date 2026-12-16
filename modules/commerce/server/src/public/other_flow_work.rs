//! Order rows for the Work Projection `otherFlowWork` source.
//!
//! [`read_order_other_flow_work_rows_pg`] requires `commerce.read`
//! (403 `PERMISSION_REQUIRED` otherwise, before any read), then
//! executes the registered sales-order work-rows plan
//! (`RD_SALES_ORDER_WORK_ROWS`) verbatim on the caller's connection
//! with the retained scope binds `[company, branch, branch,
//! department, department]`, mapping each row onto
//! `CommerceOtherFlowWorkRow`: title is the order `number`,
//! `updated_at` is the row `updated_at`, `archived_at`/`source_type`
//! are always `None` (orders carry neither column, so both retained
//! skip predicates stay inert), and `created_by` binds the retained
//! own gate. Composition binds this as the order arm of its
//! other-flow rows probe and applies the retained per-id
//! purchase-history filter (`commerceWorkAccess`) around it.
pub use crate::adapters::other_flow_work::{
    CommerceOtherFlowWorkActor, CommerceOtherFlowWorkRow, SALES_ORDER_WORK_ROWS_KIND,
    commerce_order_other_flow_row, read_order_other_flow_work_rows_pg,
};
