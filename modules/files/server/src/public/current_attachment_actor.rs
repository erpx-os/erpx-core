//! Files-owned current-actor assembly for attachment
//! authorization (retained `currentAttachmentActor`), including
//! the synthetic external-customer exception.
//!
//! Pure projection lives in `domain::current_attachment_actor`;
//! the current-assignment row read is the application port below,
//! supplied by composition bound to the caller's connection. The
//! synthetic exception (`external_customer` +
//! `customer_access_binding` + `customer-portal:{target_id}`)
//! returns the actor unchanged without any assignment read, so
//! the downstream portal-collaboration branch can re-verify the
//! same predicate. Every other actor is rebuilt from the current
//! row (catalogue ∩ row ∩ request permissions; module
//! intersection) or refused with the retained 404.

use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

/// Current-assignment fact read (TypeScript `readCurrentAssignment`).
/// The implementation binds `(assignment_id, company_id, user_id,
/// role, now, now, branch_id, department_id)` in retained order and
/// returns `None` when no current assignment matches.
pub trait CurrentAssignmentFactsPort: Sync {
    fn read_current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError>;

    fn bind_current<'c>(&'c self, c: &'c mut PgConnection) -> BoundCurrentAssignment<'c, Self>
    where
        Self: Sized,
    {
        BoundCurrentAssignment { port: self, c }
    }
}

pub struct BoundCurrentAssignment<'c, T: CurrentAssignmentFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: CurrentAssignmentFactsPort> CurrentAssignmentReadPort
    for BoundCurrentAssignment<'_, T>
{
    fn read_current_assignment<'a>(
        &'a mut self,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> AttachmentActorFuture<'a, Option<CurrentAssignmentFacts>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_current_assignment(connection, actor, now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => backend_unavailable(),
                })
        })
    }
}

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CURRENT_ASSIGNMENT_BACKEND_UNAVAILABLE",
        "The current assignment backend is unavailable.",
    )
}

pub use crate::application::current_attachment_actor::{
    AttachmentActorFuture, CurrentActor, CurrentAssignmentReadPort,
    current_attachment_actor,
};
pub use crate::domain::current_attachment_actor::{
    AttachmentActorView, CurrentAssignmentFacts, current_modules, effective_attachment_actor,
    effective_permissions, is_synthetic_customer_actor,
};
