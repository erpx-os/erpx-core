//! Owner-local PG facade for the invoice-payment evidence owner
//! read (`invoicePaymentOwner`).
//!
//! Composition calls `invoice_payment_owner` on its caller-held
//! connection with an actor projection and an
//! `InvoicePaymentOwnerPorts` binding for the three companion
//! gates this crate does not own yet (document-history authority,
//! native field-service rejection, workflow flow outcome). The
//! trait defaults fail loud, so an unbound gate can never pass or
//! fabricate an outcome. Marker and invoice-snapshot reads execute
//! the registered plans (`FINANCE_RD_INVOICE_PAYMENT_NATIVE_MARKER`,
//! `RD_INVOICE2_INVOICE_SNAPSHOT`) verbatim.
pub use crate::adapters::invoice_payment_owner::{
    InvoiceFlowOutcome, InvoicePaymentActor, InvoicePaymentFacts, InvoicePaymentOwnerPorts,
    invoice_payment_owner,
};
