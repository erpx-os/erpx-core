//! Files-owned records-group attachment descriptor policy and
//! composition port (`maintenance_work`, `field_service_visit`,
//! `production_run`, `planning_scenario`).
//!
//! Pure decisions live in `domain::records_descriptor_policy`; the
//! owner fact reads are the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` per kind and retain the owner
//! freshness witness, the caller must still validate the
//! registered Files policy entry, and owner source/purchase hooks
//! remain composition's responsibility.
//! `authorize_records_descriptor_attachment_target` returns
//! `Ok(None)` outside the four kinds so composition can fall
//! through to the next branch, exactly as in TypeScript, and
//! refuses `field_service_visit` with the retained
//! `503 FIELD_FILES_NATIVE_REQUIRED` adapter guard.

use crate::application::records_descriptor_policy::{RecordsDescriptorFactsReadPort, RecordsDescriptorFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::records_descriptor_policy::{
    authorize_records_descriptor_attachment_target,
};
pub use crate::domain::quality_hold_policy::Operation as RecordsDescriptorOperation;
pub use crate::domain::records_descriptor_policy::{
    RecordsActor, RecordsDescriptorFacts, RecordsDescriptorScope, RecordsTargetKind,
    field_files_native_required, records_descriptor_required_permission, records_descriptor_scope,
    target_kind as records_target_kind,
};

pub trait RecordsDescriptorFactsPort: Sync {
    fn read_records_descriptor<'a>(
        &'a self,
        c: &'a mut PgConnection,
        kind: RecordsTargetKind,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<RecordsDescriptorFacts>, BusinessError>;
    fn bind_records_descriptor_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundRecordsDescriptorFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundRecordsDescriptorFacts { port: self, c }
    }

}

pub struct BoundRecordsDescriptorFacts<'c, T: RecordsDescriptorFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: RecordsDescriptorFactsPort> RecordsDescriptorFactsReadPort<PgTransactionError<BusinessError>> for BoundRecordsDescriptorFacts<'_, T> {
    fn read_records_descriptor<'a>(
        &'a mut self,
        kind: RecordsTargetKind,
        target_id: &'a str,
        company_id: &'a str,
    ) -> RecordsDescriptorFactsReadFuture<'a, Option<RecordsDescriptorFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_records_descriptor(connection, kind, target_id, company_id)
                .await
        })
    }
}
