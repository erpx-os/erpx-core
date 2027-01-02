//! Files-owned commerce-fulfillment attachment policy and composition port.
//!
//! Pure decisions live in `domain::commerce_fulfillment_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must execute the
//! registered Commerce fulfillment read (`RD_POLICY_FULFILLMENT`
//! via `read_statement` in
//! `erpx_commerce_server::public::native_commerce_read_sql`) with
//! binds `[target_id, company_id]`, and the caller must still
//! validate the registered Files policy entry.
//! `authorize_commerce_fulfillment_attachment_target` returns
//! `Ok(None)` outside `commerce_fulfillment` so composition can
//! fall through to the next branch, exactly as in TypeScript.
use crate::application::commerce_fulfillment_policy::{CommerceFulfillmentFactsReadPort, CommerceFulfillmentFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::commerce_fulfillment_policy::{
    authorize_commerce_fulfillment_attachment_target,
};
pub use crate::domain::commerce_fulfillment_policy::Operation as CommerceFulfillmentOperation;
pub use crate::domain::commerce_fulfillment_policy::{
    CommerceFulfillmentActor, CommerceFulfillmentFacts, CommerceFulfillmentScope,
    CommerceFulfillmentTargetKind, commerce_fulfillment_required_permission,
    commerce_fulfillment_scope, target_kind,
};

pub trait CommerceFulfillmentFactsPort: Sync {
    fn read_fulfillment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<CommerceFulfillmentFacts>, BusinessError>;
    fn bind_commerce_fulfillment_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundCommerceFulfillmentFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundCommerceFulfillmentFacts { port: self, c }
    }

}

pub struct BoundCommerceFulfillmentFacts<'c, T: CommerceFulfillmentFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: CommerceFulfillmentFactsPort> CommerceFulfillmentFactsReadPort<PgTransactionError<BusinessError>> for BoundCommerceFulfillmentFacts<'_, T> {
    fn read_fulfillment<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceFulfillmentFactsReadFuture<'a, Option<CommerceFulfillmentFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_fulfillment(connection, target_id, company_id)
                .await
        })
    }
}
