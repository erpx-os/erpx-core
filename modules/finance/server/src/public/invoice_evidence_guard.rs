//! Owner-local invoice evidence guard port (`invoiceEvidenceGuard`):
//! expense-authority snapshot first, editable invoice owner second,
//! then the two staged guard assertions (authority + invoice
//! version) for the caller's committing batch. Composition binds
//! the people-payroll snapshot read through
//! [`InvoiceEvidenceAuthorityPort`] and the invoice owner gates
//! through `InvoicePaymentOwnerPorts`.
pub use crate::adapters::invoice_evidence_guard::{
    EXPENSE_AUTHORITY_GUARD_KIND, ExpenseAuthorityCapture, INVOICE_PAYMENT_AUTHORITY_STEP,
    INVOICE_PAYMENT_VERSION_STEP, InvoiceEvidenceAuthorityPort, InvoiceEvidenceGuard,
    PlannedGuardAssertion, invoice_evidence_guard,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "finance.invoice-evidence-guard.v1";
