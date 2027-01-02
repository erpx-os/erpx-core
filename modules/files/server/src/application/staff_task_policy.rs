//! Composition port for Staff-task attachment authorization.
//!
//! Files owns the remaining write-gate/scope decision in
//! `crate::domain::staff_task_policy`; Operations owns the thick
//! owner read. The port mirrors the TypeScript `taskOwner` hook
//! exactly: called on the caller's already-open connection inside
//! its transaction, it opens no pool and commits nothing.
//! Composition (platform/composition) supplies the implementation,
//! reproducing Operations `getTask` composition — project/work
//! purchase witnesses, the project+work read-scope fragment spliced
//! into the registered `RD_STAFF_TASK_READ_ROW_FRAG` row read
//! (binds `[target_id, company_id, user_id ×8, …work-scope binds]`),
//! the readable-post witness when the task hangs from a post, the
//! `404 TASK_NOT_FOUND` failure when no row is visible — and then
//! the pure `can_attach` verdict from Operations domain facts. No
//! Operations statement is duplicated here; this module never
//! depends on composition types.
use crate::domain::staff_task_policy::{
    Operation, StaffTaskActor, StaffTaskOwnerFacts, StaffTaskScope, staff_task_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Staff-task owner read (TypeScript `taskOwner`). The implementation
/// must retain the Operations visibility, purchase and readable-post
/// witnesses and answer with an error — never a widened row — when
/// the task is unavailable to this actor; that owner error propagates
/// unchanged. A returned value carries the scope row fields plus the
/// computed `can_attach` verdict; it is data, not a grant.
pub type StaffTaskOwnerReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait StaffTaskOwnerReadPort<E>: Send where E: From<BusinessError> {
    fn staff_task_owner<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        target_id: &'a str,
    ) -> StaffTaskOwnerReadFuture<'a, StaffTaskOwnerFacts, E>;
}

/// Authorize one Staff-task attachment target, mirroring the
/// Staff-task branch of the TypeScript `authorizeAttachmentTarget`.
/// Returns `Ok(None)` for any target type outside `staff_task` so
/// the caller can fall through to the next branch. The thick owner
/// read runs first, exactly where the TypeScript branch calls
/// `taskOwner`; its errors propagate unchanged and the domain denial
/// keeps its exact code/message. `purpose_key` is not consulted:
/// the branch is purpose-independent (the caller has already
/// validated the registered Files policy entry).
pub async fn authorize_staff_task_attachment_target<E, P>(
    owner_port: &mut P,
    actor: &StaffTaskActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<StaffTaskScope>, E>
where
    E: From<BusinessError>,
    P: StaffTaskOwnerReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let owner = owner_port.staff_task_owner(actor, target_id).await?;
    Ok(Some(staff_task_scope(operation, &owner)?))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::staff_task_policy::{StaffTaskOwnerPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing and
    /// the owner-first order without a database.
    struct Stub {
        owner: StaffTaskOwnerFacts,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new(can_attach: bool) -> Self {
            Self {
                owner: StaffTaskOwnerFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: None,
                    version: 8,
                    can_attach,
                },
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl StaffTaskOwnerPort for Stub {
        fn staff_task_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            actor: &'a StaffTaskActor,
            target_id: &'a str,
        ) -> PgWorkFuture<'a, StaffTaskOwnerFacts, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "task-1");
                assert_eq!(actor.company_id, "company");
                assert_eq!(actor.user_id, "user-1");
                Ok(self.owner.clone())
            })
        }
    }

    fn actor() -> StaffTaskActor {
        StaffTaskActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "employee".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            permissions: vec!["records.read".into()],
            modules: vec!["operations".into()],
            holding_id: "holding-1".into(),
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    // The stub port never touches the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every other
    // DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_owner_first_and_both_gates_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();

            // Outside the family: falls through without any read.
            let stub = Stub::new(true);
            let scope = authorize_staff_task_attachment_target(&mut stub.bind_staff_task_owner(&mut connection),
                &actor(),
                "project",
                "deliverable",
                "task-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Reads allow even when the task accepts no more evidence.
            let scope = authorize_staff_task_attachment_target(&mut stub.bind_staff_task_owner(&mut connection),
                &actor(),
                "staff_task",
                "task_evidence",
                "task-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 8);
            assert!(!scope.editable);

            // Writes deny after the owner read when can_attach is false.
            let denying = Stub::new(false);
            let error = authorize_staff_task_attachment_target(&mut denying.bind_staff_task_owner(&mut connection),
                &actor(),
                "staff_task",
                "task_evidence",
                "task-1",
                Operation::Write,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
                    assert_eq!(
                        error.message,
                        "This task no longer accepts evidence from your assignment."
                    );
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(denying.reads.load(Ordering::SeqCst), 1);

            // Writes allow when can_attach is true.
            let scope = authorize_staff_task_attachment_target(&mut stub.bind_staff_task_owner(&mut connection),
                &actor(),
                "staff_task",
                "task_evidence",
                "task-1",
                Operation::Bind,
                )
            .await
            .unwrap()
            .unwrap();
            assert!(scope.editable);
        })
        .await;
    }
}
