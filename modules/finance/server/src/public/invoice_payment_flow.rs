//! Owner-local invoice payment-flow facade for the Files content
//! authority (`invoicePaymentOwner`'s editable gate).
//!
//! `resolve_invoice_payment_flow` returns the retained invoice
//! flow outcome (`can_act`/`blocker` field-identical to the
//! TypeScript `FlowView` subset) on the caller's connection: the
//! Finance legacy-invoice fence plus the enriched Workflow invoice
//! resolution. Finance binds its own fence and linked-journal
//! reads; the Records linked-request and People `spendingUsers`
//! facts stay behind [`InvoicePaymentExternalFactsPort`], bound by
//! composition (the expense-flow facts precedent). Nothing here
//! grants authority by itself: the Files invoice-payment port must
//! still apply the marker/visibility/`payable`/status gates around
//! this flow outcome exactly as the retained `invoicePaymentOwner`
//! does.
pub use crate::adapters::invoice_payment_flow::{
    InvoicePaymentExternalFactsPort, InvoicePaymentFlowOutcome, PgFinanceInvoiceFlowFacts,
    PgFinanceInvoiceFlowGuard, resolve_invoice_payment_flow,
};

/// Contract version of this owner-local facade.
pub const CONTRACT_VERSION: &str = "finance.invoice-payment-flow.v1";
