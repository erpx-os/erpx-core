//! Files-owned purchase-receipt attachment policy and composition port.
//!
//! Pure decisions live in `domain::purchase_receipt_policy`; the owner
//! fact read is the application port below, supplied by composition
//! on the caller's connection. Nothing here grants authority by
//! itself: the port implementation must bind `(target_id,
//! company_id)` against the registered Commerce plan
//! `RD_POLICY_PURCHASE_RECEIPT` (`commerce_rd_policy_purchase_receipt`),
//! the caller must still validate the registered Files policy entry,
//! and the dual-permission precedence quirk (`primary ||
//! commerce.purchase` for reads and writes alike) is preserved
//! exactly as in TypeScript. `authorize_purchase_receipt_attachment_target`
//! returns `Ok(None)` outside `purchase_receipt` so composition can
//! fall through to the next branch, exactly as in TypeScript.
use crate::application::purchase_receipt_policy::{PurchaseReceiptFactsReadPort, PurchaseReceiptFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::purchase_receipt_policy::{
    authorize_purchase_receipt_attachment_target,
};
pub use crate::domain::purchase_receipt_policy::Operation as PurchaseReceiptOperation;
pub use crate::domain::purchase_receipt_policy::{
    PurchaseReceiptActor, PurchaseReceiptFacts, PurchaseReceiptScope, PurchaseReceiptTargetKind,
    purchase_receipt_allowed, purchase_receipt_primary_permission, purchase_receipt_scope,
    target_kind,
};

pub trait PurchaseReceiptFactsPort: Sync {
    fn read_purchase_receipt<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<PurchaseReceiptFacts>, BusinessError>;
    fn bind_purchase_receipt_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundPurchaseReceiptFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundPurchaseReceiptFacts { port: self, c }
    }

}

pub struct BoundPurchaseReceiptFacts<'c, T: PurchaseReceiptFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: PurchaseReceiptFactsPort> PurchaseReceiptFactsReadPort<PgTransactionError<BusinessError>> for BoundPurchaseReceiptFacts<'_, T> {
    fn read_purchase_receipt<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PurchaseReceiptFactsReadFuture<'a, Option<PurchaseReceiptFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_purchase_receipt(connection, target_id, company_id)
                .await
        })
    }
}
