use crate::application::current_attachment_actor::{
    AttachmentActorFuture, CurrentAssignmentReadPort,
};
use crate::domain::current_attachment_actor::{AttachmentActorView, CurrentAssignmentFacts};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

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
        BoundCurrentAssignment::new(self, c)
    }
}

pub struct BoundCurrentAssignment<'c, T: CurrentAssignmentFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<'c, T: CurrentAssignmentFactsPort> BoundCurrentAssignment<'c, T> {
    pub fn new(port: &'c T, c: &'c mut PgConnection) -> Self {
        Self { port, c }
    }
}

pub(crate) fn current_assignment_error(
    error: PgTransactionError<BusinessError>,
) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "CURRENT_ASSIGNMENT_BACKEND_UNAVAILABLE",
            "The current assignment backend is unavailable.",
        ),
    }
}

impl<T: CurrentAssignmentFactsPort> CurrentAssignmentReadPort for BoundCurrentAssignment<'_, T> {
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
                .map_err(current_assignment_error)
        })
    }
}
