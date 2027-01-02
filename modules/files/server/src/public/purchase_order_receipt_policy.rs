//! Files-owned dedicated purchase-order receipt attachment policy
//! and composition port.
//!
//! Pure decisions live in `domain::purchase_order_receipt_policy`;
//! the owner fact read is the application port below, supplied by
//! composition on the caller's connection over the specialized
//! `RD_POLICY_PURCHASE_ORDER` plan (real department — never the
//! generic descriptor plan). Nothing here grants authority by
//! itself: the port implementation must bind `(target_id,
//! company_id)`, the caller must still validate the registered
//! Files policy entry, and Commerce source/purchase hooks remain
//! composition's responsibility.
//! `authorize_purchase_order_receipt_attachment_target` returns
//! `Ok(None)` outside the receipt purposes so composition keeps
//! the TypeScript branch order (remaining-operational claims
//! earlier, generic fallback later).

use crate::application::purchase_order_receipt_policy::{PurchaseOrderReceiptFactsReadPort, PurchaseOrderReceiptFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::purchase_order_receipt_policy::{
    authorize_purchase_order_receipt_attachment_target,
};
pub use crate::domain::purchase_order_receipt_policy::{
    PurchaseOrderReceiptActor, PurchaseOrderReceiptFacts, PurchaseOrderReceiptScope,
    PurchaseOrderReceiptTargetKind, purchase_order_receipt_allowed, purchase_order_receipt_scope,
    target_kind as purchase_order_receipt_target_kind,
};
pub use crate::domain::quality_hold_policy::Operation as PurchaseOrderReceiptOperation;

pub trait PurchaseOrderReceiptFactsPort: Sync {
    fn read_purchase_order<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<PurchaseOrderReceiptFacts>, BusinessError>;
    fn bind_purchase_order_receipt_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundPurchaseOrderReceiptFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundPurchaseOrderReceiptFacts { port: self, c }
    }

}

pub struct BoundPurchaseOrderReceiptFacts<'c, T: PurchaseOrderReceiptFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: PurchaseOrderReceiptFactsPort> PurchaseOrderReceiptFactsReadPort<PgTransactionError<BusinessError>> for BoundPurchaseOrderReceiptFacts<'_, T> {
    fn read_purchase_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PurchaseOrderReceiptFactsReadFuture<'a, Option<PurchaseOrderReceiptFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_purchase_order(connection, target_id, company_id)
                .await
        })
    }
}
