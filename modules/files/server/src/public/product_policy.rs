//! Files-owned generic product attachment policy and composition port.
//!
//! Pure decisions live in `domain::product_policy`; the owner fact
//! read is the application port below, supplied by composition on
//! the caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Commerce
//! product read (`RD_POLICY_PRODUCT` via `read_statement` in
//! `erpx_commerce_server::public::native_commerce_read_sql`) with
//! binds `[target_id, company_id]`, and the caller must still
//! validate the registered Files policy entry and try the POS
//! fallback first. `authorize_product_attachment_target` returns
//! `Ok(None)` outside `product` so composition can fall through to
//! the descriptor fallback, exactly as in TypeScript.
use crate::application::product_policy::{ProductFactsReadPort, ProductFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::product_policy::{
    authorize_product_attachment_target,
};
pub use crate::domain::product_policy::Operation as ProductOperation;
pub use crate::domain::product_policy::{
    ProductActor, ProductFacts, ProductScope, ProductTargetKind, product_permission_allowed,
    product_scope, target_kind,
};

pub trait ProductFactsPort: Sync {
    fn read_product<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<ProductFacts>, BusinessError>;
    fn bind_product_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundProductFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundProductFacts { port: self, c }
    }

}

pub struct BoundProductFacts<'c, T: ProductFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: ProductFactsPort> ProductFactsReadPort<PgTransactionError<BusinessError>> for BoundProductFacts<'_, T> {
    fn read_product<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ProductFactsReadFuture<'a, Option<ProductFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_product(connection, target_id, company_id)
                .await
        })
    }
}
