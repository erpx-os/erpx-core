//! Files-owned employee-request attachment policy and composition ports.
//!
//! Pure decisions live in `domain::employee_request_policy`; the
//! owner detail reads are the application ports below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementations must execute the
//! retained Records detail visibility and upload-policy reads on
//! the caller's unit (the landed Records facade:
//! `read_employee_request_attachment_facts` plus
//! `require_upload_purpose` on the proven facts), retain the
//! evidence-guard revalidation, and the caller must still validate
//! the registered Files policy entry.
//! `authorize_employee_request_attachment_target` returns `Ok(None)`
//! outside `employee_request` so composition can fall through to
//! the next branch, exactly as in TypeScript.
use crate::application::employee_request_policy::{EmployeeRequestFactsReadPort, EmployeeRequestFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::employee_request_policy::{
    EmployeeRequestQuery, authorize_employee_request_attachment_target,
    employee_request_query,
};
pub use crate::domain::employee_request_policy::Operation as EmployeeRequestOperation;
pub use crate::domain::employee_request_policy::{
    EmployeeRequestActor, EmployeeRequestFacts, EmployeeRequestScope, EmployeeRequestTargetKind,
    employee_request_scope, target_kind,
};

pub trait EmployeeRequestFactsPort: Sync {
    fn read_employee_request<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a EmployeeRequestQuery,
    ) -> PgWorkFuture<'a, EmployeeRequestFacts, BusinessError>;

    fn require_employee_request_upload<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a EmployeeRequestQuery,
    ) -> PgWorkFuture<'a, (), BusinessError>;
    fn bind_employee_request_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundEmployeeRequestFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundEmployeeRequestFacts { port: self, c }
    }

}

pub struct BoundEmployeeRequestFacts<'c, T: EmployeeRequestFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: EmployeeRequestFactsPort> EmployeeRequestFactsReadPort<PgTransactionError<BusinessError>> for BoundEmployeeRequestFacts<'_, T> {
    fn read_employee_request<'a>(
        &'a mut self,
        query: &'a EmployeeRequestQuery,
    ) -> EmployeeRequestFactsReadFuture<'a, EmployeeRequestFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_employee_request(connection, query)
                .await
        })
    }
    fn require_employee_request_upload<'a>(
        &'a mut self,
        query: &'a EmployeeRequestQuery,
    ) -> EmployeeRequestFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.require_employee_request_upload(connection, query)
                .await
        })
    }
}
