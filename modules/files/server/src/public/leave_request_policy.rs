//! Files-owned leave-request attachment policy and port.
//!
//! Pure decisions live in `domain::leave_request_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must delegate to
//! the people-payroll facade
//! (`authorize_leave_attachment_access_pg`, target via plan
//! `people_payroll_rd_leave_evidence_target`) with the full
//! retained actor and composition approval port, return
//! `leave_request_adapter_unavailable()` when that facade is
//! unavailable (the TS `503` stays composition-side), and the
//! caller must still validate the registered Files policy entry.
//! `authorize_leave_request_attachment_target` returns `Ok(None)`
//! outside `leave_request` so composition can fall through to the
//! next branch, exactly as in TypeScript.
use crate::application::leave_request_policy::{LeaveRequestFactsReadPort, LeaveRequestFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::leave_request_policy::{
    LeaveRequestQuery, authorize_leave_request_attachment_target,
    leave_request_query,
};
pub use crate::domain::leave_request_policy::Operation as LeaveRequestOperation;
pub use crate::domain::leave_request_policy::{
    LeaveAccessOperation, LeaveRequestActor, LeaveRequestFacts, LeaveRequestScope,
    LeaveRequestTargetKind, leave_request_adapter_unavailable, leave_request_scope, target_kind,
};

pub trait LeaveRequestFactsPort: Sync {
    fn read_leave_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a LeaveRequestQuery,
    ) -> PgWorkFuture<'a, LeaveRequestFacts, BusinessError>;
    fn bind_leave_request_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundLeaveRequestFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundLeaveRequestFacts { port: self, c }
    }

}

pub struct BoundLeaveRequestFacts<'c, T: LeaveRequestFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: LeaveRequestFactsPort> LeaveRequestFactsReadPort<PgTransactionError<BusinessError>> for BoundLeaveRequestFacts<'_, T> {
    fn read_leave_access<'a>(
        &'a mut self,
        query: &'a LeaveRequestQuery,
    ) -> LeaveRequestFactsReadFuture<'a, LeaveRequestFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_leave_access(connection, query)
                .await
        })
    }
}
