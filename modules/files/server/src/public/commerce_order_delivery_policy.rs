//! Files-owned commerce-order-delivery attachment policy and port.
//!
//! Pure decisions live in
//! `domain::commerce_order_delivery_policy`; the owner fact read is
//! the application port below, supplied by composition on the
//! caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Commerce
//! plan `RD_POLICY_SALES_DELIVERY` verbatim binding
//! `(target_id, company_id)`, the caller must still validate the
//! registered Files policy entry, and the warehouse gate
//! (`inventory.prepare` + `inventory` module for writes) runs
//! before the owner read exactly as in TypeScript.
//! `authorize_commerce_order_delivery_attachment_target` returns
//! `Ok(None)` outside `commerce_order_delivery` so composition can
//! fall through to the next branch, exactly as in TypeScript.
use crate::application::commerce_order_delivery_policy::{CommerceOrderDeliveryFactsReadPort, CommerceOrderDeliveryFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::commerce_order_delivery_policy::{
    authorize_commerce_order_delivery_attachment_target,
};
pub use crate::domain::commerce_order_delivery_policy::Operation as CommerceOrderDeliveryOperation;
pub use crate::domain::commerce_order_delivery_policy::{
    CommerceOrderDeliveryActor, CommerceOrderDeliveryFacts, CommerceOrderDeliveryScope,
    CommerceOrderDeliveryTargetKind, commerce_order_delivery_allowed,
    commerce_order_delivery_precheck, commerce_order_delivery_required_permission,
    commerce_order_delivery_scope, target_kind,
};

pub trait CommerceOrderDeliveryFactsPort: Sync {
    fn read_sales_delivery<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<CommerceOrderDeliveryFacts>, BusinessError>;
    fn bind_commerce_order_delivery_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundCommerceOrderDeliveryFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundCommerceOrderDeliveryFacts { port: self, c }
    }

}

pub struct BoundCommerceOrderDeliveryFacts<'c, T: CommerceOrderDeliveryFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: CommerceOrderDeliveryFactsPort> CommerceOrderDeliveryFactsReadPort<PgTransactionError<BusinessError>> for BoundCommerceOrderDeliveryFacts<'_, T> {
    fn read_sales_delivery<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderDeliveryFactsReadFuture<'a, Option<CommerceOrderDeliveryFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_sales_delivery(connection, target_id, company_id)
                .await
        })
    }
}
