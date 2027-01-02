//! Composition port for Project attachment authorization.
//!
//! Files owns the permission/operation/owner/lifecycle/scope
//! decision in `crate::domain::project_policy`; the Projects owner
//! owns the fact read. The port is called on the caller's already-open
//! connection inside its transaction — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, delegating to the registered Projects
//! owner read (`RD_ATTACHMENT_PROJECT_OWNER` via `read_statement` in
//! `erpx_projects_server::public::native_read_sql`) so no Projects
//! statement is duplicated here; this module never depends on
//! composition types. The Project version guard/step
//! (`GUARD_ATTACHMENT_PROJECT_VERSION`) stays composition's
//! responsibility, as in TypeScript.
use crate::domain::project_policy::{
    Operation, ProjectActor, ProjectFacts, ProjectScope, project_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Project fact read (TypeScript `readProject`). The implementation
/// binds `[user_id, target_id, company_id, user_id, user_id]` (the
/// registered `RD_ATTACHMENT_PROJECT_OWNER` arity and order) and
/// returns `None` when the project is not found in that Company or
/// is not visible to the actor (same-person owner or member); a
/// returned row is data, not a grant.
pub type ProjectFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ProjectFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_project<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> ProjectFactsReadFuture<'a, Option<ProjectFacts>, E>;
}

/// Authorize one Project attachment target, mirroring the Project
/// branch of the TypeScript `authorizeAttachmentTarget`. Returns
/// `Ok(None)` for any target type outside `project` so the caller
/// can fall through to the next branch. The owner row is read first,
/// exactly where the TypeScript branch reads it; owner read errors
/// propagate unchanged and domain denials keep their exact
/// codes/messages. `purpose_key` is not consulted: the branch is
/// purpose-independent (the caller has already validated the
/// registered Files policy entry).
pub async fn authorize_project_attachment_target<E, F>(
    facts: &mut F,
    actor: &ProjectActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<ProjectScope>, E>
where
    E: From<BusinessError>,
    F: ProjectFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts
        .read_project(target_id, &actor.company_id, &actor.user_id)
        .await?;
    Ok(Some(project_scope(actor, operation, row.as_ref())?))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::project_policy::{ProjectFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing and
    /// the row-first order without a database.
    struct Stub {
        row: Option<ProjectFacts>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn present() -> Self {
            Self {
                row: Some(ProjectFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: None,
                    version: 9,
                    is_owner: 1,
                    lifecycle_status: "active".into(),
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl ProjectFactsPort for Stub {
        fn read_project<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
            user_id: &'a str,
        ) -> PgWorkFuture<'a, Option<ProjectFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "project-1");
                assert_eq!(company_id, "company");
                assert_eq!(user_id, "user-1");
                Ok(self.row.clone())
            })
        }
    }

    fn actor(permissions: &[&str]) -> ProjectActor {
        ProjectActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    // The stub port never touches the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every other
    // DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_row_first_and_happy_path_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::present();

            // Outside the family: falls through without any read.
            let scope = authorize_project_attachment_target(&mut stub.bind_project_facts(&mut connection),
                &actor(&[]),
                "crm_account",
                "brief",
                "project-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Row-first: a present row is read before the permission
            // denial (403 under the not-found code), unlike CRM.
            let error = authorize_project_attachment_target(&mut stub.bind_project_facts(&mut connection),
                &actor(&[]),
                "project",
                "deliverable",
                "project-1",
                Operation::Read,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, erpx_platform_shared_server::public::FailureKind::Forbidden);
                    assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);

            // Happy path: owner write on an active project.
            let scope = authorize_project_attachment_target(&mut stub.bind_project_facts(&mut connection),
                &actor(&["records.write"]),
                "project",
                "handoff",
                "project-1",
                Operation::Write,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.version, 9);
            assert!(scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 2);
        })
        .await;
    }
}
