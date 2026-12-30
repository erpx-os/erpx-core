//! Files-owned Project attachment policy and composition port.
//!
//! Pure decisions live in `domain::project_policy`; the owner fact
//! read is the application port below, supplied by composition on
//! the caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Projects owner
//! read (`RD_ATTACHMENT_PROJECT_OWNER`) with its exact binds and
//! retain the owner/member visibility predicate, and the caller must
//! still validate the registered Files policy entry.
//! `authorize_project_attachment_target` returns `Ok(None)` outside
//! `project` so composition can fall through to the next branch,
//! exactly as in TypeScript.
use crate::application::project_policy::{ProjectFactsReadPort, ProjectFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::project_policy::{
    authorize_project_attachment_target,
};
pub use crate::domain::project_policy::Operation as ProjectOperation;
pub use crate::domain::project_policy::{
    ProjectActor, ProjectFacts, ProjectScope, ProjectTargetKind, project_required_permission,
    project_scope, target_kind,
};

pub trait ProjectFactsPort: Sync {
    fn read_project<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<ProjectFacts>, BusinessError>;
    fn bind_project_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundProjectFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundProjectFacts { port: self, c }
    }

}

pub struct BoundProjectFacts<'c, T: ProjectFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: ProjectFactsPort> ProjectFactsReadPort<PgTransactionError<BusinessError>> for BoundProjectFacts<'_, T> {
    fn read_project<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> ProjectFactsReadFuture<'a, Option<ProjectFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_project(connection, target_id, company_id, user_id)
                .await
        })
    }
}
