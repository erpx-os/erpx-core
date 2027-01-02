//! Files-owned Brand attachment policy and composition port.
//!
//! Pure decisions live in `domain::brand_policy`; the owner fact
//! reads are the application port below, supplied by composition on
//! the caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Brand guard
//! plans verbatim (`BRANCH_GUARD_SQL` / `COMPANY_GUARD_SQL` in
//! `erpx_brand_server::public::management_guards`) and the caller must
//! still validate the registered Files policy entry. `authorize_brand_attachment_target`
//! returns `Ok(None)` outside the three Brand types so composition
//! can fall through to the descriptor fallback, exactly as in
//! TypeScript.
use crate::application::brand_policy::{BrandFactsReadPort, BrandFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::brand_policy::{authorize_brand_attachment_target};
pub use crate::domain::brand_policy::Operation as BrandOperation;
pub use crate::domain::brand_policy::{
    BrandActor, BrandScope, BrandTargetKind, brand_management_precheck,
    brand_management_required_permission, brand_read_scope, brand_write_scope, target_kind,
};

pub trait BrandFactsPort: Sync {
    fn read_active_branch<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
    fn read_active_company<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
    fn bind_brand_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundBrandFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundBrandFacts { port: self, c }
    }

}

pub struct BoundBrandFacts<'c, T: BrandFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: BrandFactsPort> BrandFactsReadPort<PgTransactionError<BusinessError>> for BoundBrandFacts<'_, T> {
    fn read_active_branch<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> BrandFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_active_branch(connection, target_id, company_id)
                .await
        })
    }
    fn read_active_company<'a>(
        &'a mut self,
        target_id: &'a str,
    ) -> BrandFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_active_company(connection, target_id)
                .await
        })
    }
}
