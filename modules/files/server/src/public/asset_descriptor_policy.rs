//! Files-owned Asset attachment descriptor policy and composition port.
//!
//! Pure decisions live in `domain::asset_descriptor_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` and retain the Assets freshness
//! witness, the caller must still validate the registered Files
//! policy entry, and Asset source/purchase hooks remain
//! composition's responsibility.
//! `authorize_asset_descriptor_attachment_target` returns `Ok(None)`
//! outside `asset` so composition can fall through to the next
//! branch, exactly as in TypeScript. The legacy read-only
//! projection (`domain::attachment_read::asset_descriptor_read_scope`
//! via `asset_descriptor_binding`) is retained unchanged for its
//! existing consumer.

use crate::application::asset_descriptor_policy::{AssetDescriptorFactsReadPort, AssetDescriptorFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::asset_descriptor_policy::{
    authorize_asset_descriptor_attachment_target,
};
pub use crate::domain::asset_descriptor_policy::{
    AssetActor, AssetDescriptorFacts, AssetDescriptorScope, AssetTargetKind,
    asset_descriptor_required_permission, asset_descriptor_scope, target_kind as asset_target_kind,
};
pub use crate::domain::quality_hold_policy::Operation as AssetDescriptorOperation;

pub trait AssetDescriptorFactsPort: Sync {
    fn read_asset_descriptor<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<AssetDescriptorFacts>, BusinessError>;
    fn bind_asset_descriptor_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundAssetDescriptorFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundAssetDescriptorFacts { port: self, c }
    }

}

pub struct BoundAssetDescriptorFacts<'c, T: AssetDescriptorFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: AssetDescriptorFactsPort> AssetDescriptorFactsReadPort<PgTransactionError<BusinessError>> for BoundAssetDescriptorFacts<'_, T> {
    fn read_asset_descriptor<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> AssetDescriptorFactsReadFuture<'a, Option<AssetDescriptorFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_asset_descriptor(connection, target_id, company_id)
                .await
        })
    }
}
