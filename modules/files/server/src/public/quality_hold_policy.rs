//! Files-owned Quality-hold attachment policy and composition port.
//!
//! Pure decisions live in `domain::quality_hold_policy`; the owner
//! fact read is the application port below, supplied by composition
//! on the caller's connection. Nothing here grants authority by
//! itself: the port implementation must bind `(target_id,
//! company_id)` and retain the Quality visibility witness, the
//! caller must still validate the registered Files policy entry, and
//! the Quality purchase witness remains composition's
//! responsibility. `authorize_quality_hold_attachment_target`
//! returns `Ok(None)` outside `quality_hold` /
//! `inventory_quality_hold` so composition can fall through to the
//! next branch, exactly as in TypeScript.
use crate::application::quality_hold_policy::{QualityHoldFactsReadPort, QualityHoldFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::quality_hold_policy::{
    authorize_quality_hold_attachment_target,
};
pub use crate::domain::quality_hold_policy::Operation as QualityHoldOperation;
pub use crate::domain::quality_hold_policy::{
    QualityHoldActor, QualityHoldFacts, QualityHoldScope, QualityHoldTargetKind,
    quality_hold_required_permission, quality_hold_scope, target_kind,
};

pub trait QualityHoldFactsPort: Sync {
    fn read_quality_hold<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<QualityHoldFacts>, BusinessError>;

    /// Acquire the Quality owner source fence on the caller's unit
    /// before the descriptor row is read. The default is a no-op so
    /// existing facts ports keep their current behavior; the staff
    /// composition port overrides it with the Quality owner's SHARE
    /// table lock. Errors propagate fail-closed.
    fn lock_quality_hold_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
    fn bind_quality_hold_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundQualityHoldFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundQualityHoldFacts { port: self, c }
    }

}

pub struct BoundQualityHoldFacts<'c, T: QualityHoldFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: QualityHoldFactsPort> QualityHoldFactsReadPort<PgTransactionError<BusinessError>> for BoundQualityHoldFacts<'_, T> {
    fn read_quality_hold<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> QualityHoldFactsReadFuture<'a, Option<QualityHoldFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_quality_hold(connection, target_id, company_id)
                .await
        })
    }
    fn lock_quality_hold_sources<'a>(
        &'a mut self,
    ) -> QualityHoldFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.lock_quality_hold_sources(connection)
                .await
        })
    }
}
