//! Files-owned POS product-image attachment policy and composition port.
//!
//! Pure decisions live in `domain::pos_product_image_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must execute the
//! registered POS product statement with the query's binds in the
//! retired order and retain its assignment/register witness, and
//! the caller must still validate the registered Files policy entry.
//! `authorize_pos_product_image_attachment_target` returns `Ok(None)`
//! outside `product` / `product_image` and whenever the
//! permission-negative branch condition does not hold, so
//! composition falls through to the generic product branch exactly
//! as in TypeScript.
use crate::application::pos_product_image_policy::{PosProductImageFactsReadPort, PosProductImageFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::pos_product_image_policy::{
    PosProductImageQuery, authorize_pos_product_image_attachment_target,
    pos_product_image_query,
};
pub use crate::domain::pos_product_image_policy::Operation as PosProductImageOperation;
pub use crate::domain::pos_product_image_policy::{
    PosProductImageActor, PosProductImageFacts, PosProductImageScope, PosProductImageTargetKind,
    pos_product_image_applies, pos_product_image_commerce_permission,
    pos_product_image_required_permission, pos_product_image_scope, target_kind,
};

pub trait PosProductImageFactsPort: Sync {
    fn read_pos_product<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PosProductImageQuery,
    ) -> PgWorkFuture<'a, Option<PosProductImageFacts>, BusinessError>;
    fn bind_pos_product_image_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundPosProductImageFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundPosProductImageFacts { port: self, c }
    }

}

pub struct BoundPosProductImageFacts<'c, T: PosProductImageFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: PosProductImageFactsPort> PosProductImageFactsReadPort<PgTransactionError<BusinessError>> for BoundPosProductImageFacts<'_, T> {
    fn read_pos_product<'a>(
        &'a mut self,
        query: &'a PosProductImageQuery,
    ) -> PosProductImageFactsReadFuture<'a, Option<PosProductImageFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_pos_product(connection, query)
                .await
        })
    }
}
