//! Owner-local legacy-invoice fence and workflow journal/record reads.
//!
//! Composition binds `require_invoice_flow_read` against the Workflow
//! invoice pre-guard and the journal/record reads against the invoice
//! definitions branch for `invoice` records.
pub use crate::adapters::invoice_flow::{
    WorkflowInvoiceRecord, WorkflowJournalRef, read_workflow_invoice_record,
    read_workflow_journal_posted_by, read_workflow_journals, require_invoice_flow_read,
};
