//! Files-owned generic attachment descriptor fallback and port.
//!
//! Pure decisions live in `domain::generic_descriptor_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` per owner, retain every owner
//! source/purchase witness, the caller must still validate the
//! registered Files policy entry, and this fallback must be reached
//! only after the specialized TypeScript branches decline.
//! `authorize_generic_descriptor_attachment_target` returns
//! `Ok(None)` outside the residual set so composition can fall
//! through, exactly as in TypeScript.
use crate::application::generic_descriptor_policy::{GenericDescriptorFactsReadPort, GenericDescriptorFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::generic_descriptor_policy::{
    authorize_generic_descriptor_attachment_target,
};
pub use crate::domain::generic_descriptor_policy::{
    GenericDescriptorActor, GenericDescriptorFacts, GenericDescriptorScope,
    GenericDescriptorTargetKind, generic_descriptor_precheck,
    generic_descriptor_required_permission, generic_descriptor_scope,
    target_kind as generic_descriptor_target_kind,
};
pub use crate::domain::quality_hold_policy::Operation as GenericDescriptorOperation;

pub trait GenericDescriptorFactsPort: Sync {
    fn read_generic_descriptor<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<GenericDescriptorFacts>, BusinessError>;
    fn bind_generic_descriptor_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundGenericDescriptorFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundGenericDescriptorFacts { port: self, c }
    }

}

pub struct BoundGenericDescriptorFacts<'c, T: GenericDescriptorFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: GenericDescriptorFactsPort> GenericDescriptorFactsReadPort<PgTransactionError<BusinessError>> for BoundGenericDescriptorFacts<'_, T> {
    fn read_generic_descriptor<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> GenericDescriptorFactsReadFuture<'a, Option<GenericDescriptorFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_generic_descriptor(connection, target_type, target_id, company_id)
                .await
        })
    }
}
