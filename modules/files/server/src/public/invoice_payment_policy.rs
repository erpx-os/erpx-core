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
use crate::application::invoice_payment_policy::{InvoicePaymentFactsReadPort, InvoicePaymentFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::invoice_payment_policy::{
    authorize_invoice_payment_attachment_target,
};
pub use crate::domain::invoice_payment_policy::Operation as InvoicePaymentOperation;
pub use crate::domain::invoice_payment_policy::{
    InvoicePaymentActor, InvoicePaymentOwnerFacts, InvoicePaymentScope, InvoicePaymentTargetKind,
    invoice_payment_editable, invoice_payment_scope, target_kind,
};

pub trait InvoicePaymentFactsPort: Sync {
    fn read_invoice_payment_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a InvoicePaymentActor,
        target_id: &'a str,
        editable: bool,
    ) -> PgWorkFuture<'a, InvoicePaymentOwnerFacts, BusinessError>;
    fn bind_invoice_payment_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundInvoicePaymentFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundInvoicePaymentFacts { port: self, c }
    }

}

pub struct BoundInvoicePaymentFacts<'c, T: InvoicePaymentFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: InvoicePaymentFactsPort> InvoicePaymentFactsReadPort<PgTransactionError<BusinessError>> for BoundInvoicePaymentFacts<'_, T> {
    fn read_invoice_payment_owner<'a>(
        &'a mut self,
        actor: &'a InvoicePaymentActor,
        target_id: &'a str,
        editable: bool,
    ) -> InvoicePaymentFactsReadFuture<'a, InvoicePaymentOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_invoice_payment_owner(connection, actor, target_id, editable)
                .await
        })
    }
}
