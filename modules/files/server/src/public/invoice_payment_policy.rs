//! Files-owned invoice-payment attachment policy and composition port.
//!
//! Pure decisions live in `domain::invoice_payment_policy`; the
//! thick Finance owner authority is the application port below,
//! supplied by composition on the caller's connection. Nothing here
//! grants authority by itself: the port implementation must run
//! the exact `invoicePaymentOwner` semantics (native marker
//! routing, `getInvoice` visibility, `payable` kind check, and the
//! editable treasury gate) propagating every owner error
//! unchanged, and the caller must still validate the registered
//! Files policy entry. `authorize_invoice_payment_attachment_target`
//! returns `Ok(None)` outside `invoice_payment` so composition can
//! fall through to the next branch, exactly as in TypeScript.
pub use crate::application::invoice_payment_policy::{
    InvoicePaymentFactsPort, authorize_invoice_payment_attachment_target,
};
pub use crate::domain::invoice_payment_policy::Operation as InvoicePaymentOperation;
pub use crate::domain::invoice_payment_policy::{
    InvoicePaymentActor, InvoicePaymentOwnerFacts, InvoicePaymentScope, InvoicePaymentTargetKind,
    invoice_payment_editable, invoice_payment_scope, target_kind,
};
