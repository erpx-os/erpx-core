//! Files-owned Staff-task attachment policy and composition port.
//!
//! Pure decisions live in `domain::staff_task_policy`; the thick
//! owner read is the application port below, supplied by composition
//! on the caller's connection. Nothing here grants authority by
//! itself: the port implementation must retain the Operations
//! visibility, purchase and readable-post witnesses and the exact
//! `canAttachTask` verdict (mirroring that port's documentation),
//! and the caller must still validate the registered Files policy
//! entry. `authorize_staff_task_attachment_target` returns `Ok(None)`
//! outside `staff_task` so composition can fall through to the next
//! branch, exactly as in TypeScript.
use crate::application::staff_task_policy::{StaffTaskOwnerReadPort, StaffTaskOwnerReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::staff_task_policy::{
    authorize_staff_task_attachment_target,
};
pub use crate::domain::staff_task_policy::Operation as StaffTaskOperation;
pub use crate::domain::staff_task_policy::{
    StaffTaskActor, StaffTaskOwnerFacts, StaffTaskScope, StaffTaskTargetKind, staff_task_scope,
    target_kind,
};

pub trait StaffTaskOwnerPort: Sync {
    fn staff_task_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a StaffTaskActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, StaffTaskOwnerFacts, BusinessError>;
    fn bind_staff_task_owner<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundStaffTaskOwner<'c, Self>
    where
        Self: Sized,
    {
        BoundStaffTaskOwner { port: self, c }
    }

}

pub struct BoundStaffTaskOwner<'c, T: StaffTaskOwnerPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: StaffTaskOwnerPort> StaffTaskOwnerReadPort<PgTransactionError<BusinessError>> for BoundStaffTaskOwner<'_, T> {
    fn staff_task_owner<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        target_id: &'a str,
    ) -> StaffTaskOwnerReadFuture<'a, StaffTaskOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.staff_task_owner(connection, actor, target_id)
                .await
        })
    }
}
