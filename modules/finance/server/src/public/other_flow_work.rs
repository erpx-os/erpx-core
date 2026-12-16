//! Finance invoice/journal rows for the Work Projection
//! `otherFlowWork` source.
//!
//! [`read_invoice_other_flow_work_rows_pg`] (non-reference,
//! finance-read + purchase-history gated to empty),
//! [`read_reference_invoice_other_flow_work_rows_pg`] (reference,
//! ungated at read time), and
//! [`read_journal_other_flow_work_rows_pg`] (both modes, purchase
//! gate only) execute the registered Finance work-rows /
//! workflow-reference plans verbatim on the caller's connection
//! and map rows onto `FinanceOtherFlowWorkRow`: invoice title is
//! `invoice_number` at `updated_at`, journal title is
//! `journal_number` at `created_at`, `source_type` passes through
//! (the expense-claim invoice skip reads it), and `archived_at` is
//! always `None` (neither table carries an archive column).
/// Composition binds these as the invoice/journal arms of its
/// other-flow rows probe.
pub use crate::adapters::other_flow_work::{
    FINANCE_INVOICE_WORK_ROWS_KIND, FINANCE_WORKFLOW_REFERENCE_INVOICE_KIND,
    FINANCE_WORKFLOW_REFERENCE_JOURNAL_KIND, FinanceOtherFlowPurchaseAccess,
    FinanceOtherFlowWorkActor, FinanceOtherFlowWorkRow, finance_invoice_other_flow_row,
    finance_journal_other_flow_row, read_invoice_other_flow_work_rows_pg,
    read_journal_other_flow_work_rows_pg, read_reference_invoice_other_flow_work_rows_pg,
};
