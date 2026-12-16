//! Composition port for Support ticket attachment authorization.
//!
//! Files owns the permission/operation/purpose/evidence decision
//! in `crate::domain::support_ticket_policy`; the Support owner
//! owns the ticket read, the eligibility witness and the evidence
//! guard statement. The port is called on the caller's
//! already-open connection inside its transaction — it opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation: the ticket
//! read delegates to the registered
//! `SUPPORT_RD_TICKET_BY_ID` plan (binds `[id, company, branch,
//! branch, department, department, assignment, user, role]`) or
//! the landed Support `read_ticket_detail`, projecting
//! `owner_eligible` from its computed counter and the linked
//! source visibility from the Records owner rule; eligibility
//! delegates to `SUPPORT_RD_EVIDENCE_ELIGIBILITY` (or the landed
//! `read_ticket_actor_eligible`); the guard executes the
//! `GD_EVIDENCE_MANAGER` / `GD_EVIDENCE_OWNER` assertion condition
//! from `guard_statement` in
//! `erpx_support_server::public::native_support_read_sql` on this
//! same connection, which rechecks ticket version, active status,
//! scope and assignment at execution exactly as retained. This
//! module never depends on composition types.
use crate::domain::support_ticket_policy::{
    Operation, SupportTicketActor, SupportTicketFacts, SupportTicketScope,
    support_evidence_guard_decision, support_ticket_scope, target_kind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

/// Support ticket fact reads (TypeScript `supportTicket` /
/// `supportEvidenceGuard` ports). `read_ticket` returns `None`
/// when the ticket is absent in the actor's scope; a present row
/// carries its linked-source visibility verdict. `evidence_guard`
/// runs the retained guard statement for `manager` against
/// `expected_version` under `key` (`attachment-policy-<id>` in
/// the Files branch) on the caller's connection; a false guard
/// condition fails that statement exactly as the retained
/// assertion insert does.
pub trait SupportTicketFactsPort: Sync {
    fn read_ticket<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, Option<SupportTicketFacts>, BusinessError>;

    fn evidence_eligible<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;

    fn evidence_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
        expected_version: i64,
        key: &'a str,
        manager: bool,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Exact D1 refusal for the unresolved Support ticket context
/// (code and message mirror the drafted composition bind,
/// `support_ticket_files_bind::context_unresolved`).
pub fn support_ticket_context_unresolved() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED",
        "Support Ticket Files facts require the resolved Ticket context, which composition has not mounted.",
    )
}

/// Fail-closed Support ticket facts port until composition mounts
/// the D1 bind (`resolve_ticket_context`): every method refuses
/// with [`support_ticket_context_unresolved`] — never a grant and
/// never fabricated facts. This owner-side seam has no Support
/// delegate, so it refuses `evidence_eligible` too; the drafted
/// composition bind delegates that one live. The authorize entry
/// below never reaches eligibility here because `read_ticket`
/// refuses first.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnresolvedSupportTicketFacts;

impl SupportTicketFactsPort for UnresolvedSupportTicketFacts {
    fn read_ticket<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a SupportTicketActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, Option<SupportTicketFacts>, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(
                support_ticket_context_unresolved(),
            ))
        })
    }

    fn evidence_eligible<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _user_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(
                support_ticket_context_unresolved(),
            ))
        })
    }

    fn evidence_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a SupportTicketActor,
        _target_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
        _manager: bool,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(
                support_ticket_context_unresolved(),
            ))
        })
    }
}

/// Authorize one Support ticket attachment target, mirroring the
/// `support_ticket` branch of the TypeScript
/// `authorizeAttachmentTarget` plus its evidence guard. Returns
/// `Ok(None)` for any target type outside `support_ticket` so
/// the caller can fall through to the next branch. Read errors
/// and guard errors propagate unchanged; the guard port is only
/// consulted on writes, after the pure guard decision passes.
pub async fn authorize_support_ticket_attachment_target<F>(
    c: &mut PgConnection,
    facts: &F,
    actor: &SupportTicketActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<SupportTicketScope>, PgTransactionError<BusinessError>>
where
    F: SupportTicketFactsPort,
{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts.read_ticket(c, actor, target_id).await?;
    let scope = support_ticket_scope(actor, operation, purpose_key, row.as_ref())?;
    if !operation.is_read() {
        let row = row.as_ref().expect("scope implies a present row");
        let eligible = facts
            .evidence_eligible(c, target_id, &actor.user_id)
            .await?;
        let manager = support_evidence_guard_decision(actor, row, row.version, eligible)?;
        let key = format!("attachment-policy-{target_id}");
        facts
            .evidence_guard(c, actor, target_id, row.version, &key, manager)
            .await?;
    }
    Ok(Some(scope))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::domain::support_ticket_policy::support_ticket_scope;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every call so tests can prove routing,
    /// read order and guard sequencing without a database.
    struct Stub {
        row: Option<SupportTicketFacts>,
        eligible: bool,
        reads: AtomicUsize,
        eligible_calls: AtomicUsize,
        guard_calls: AtomicUsize,
        last_guard: std::sync::Mutex<Option<(i64, String, bool)>>,
    }

    impl Stub {
        fn present() -> Self {
            Self {
                row: Some(SupportTicketFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: Some("dept-1".into()),
                    version: 9,
                    owner_id: Some("user-1".into()),
                    owner_eligible: true,
                    source_kind: "sales_order".into(),
                    status: "open".into(),
                    source_visible: true,
                }),
                eligible: true,
                reads: AtomicUsize::new(0),
                eligible_calls: AtomicUsize::new(0),
                guard_calls: AtomicUsize::new(0),
                last_guard: std::sync::Mutex::new(None),
            }
        }
    }

    impl SupportTicketFactsPort for Stub {
        fn read_ticket<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a SupportTicketActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, Option<SupportTicketFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                Ok(self.row.clone())
            })
        }

        fn evidence_eligible<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _user_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move {
                self.eligible_calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.eligible)
            })
        }

        fn evidence_guard<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a SupportTicketActor,
            _target_id: &'a str,
            expected_version: i64,
            key: &'a str,
            manager: bool,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.guard_calls.fetch_add(1, Ordering::SeqCst);
                *self.last_guard.lock().unwrap() =
                    Some((expected_version, key.to_owned(), manager));
                Ok(())
            })
        }
    }

    fn actor(permissions: &[&str]) -> SupportTicketActor {
        SupportTicketActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    async fn authorize<F: SupportTicketFactsPort>(
        c: &mut PgConnection,
        facts: &F,
        permissions: &[&str],
        purpose: &str,
        operation: Operation,
    ) -> Result<Option<SupportTicketScope>, PgTransactionError<BusinessError>> {
        let actor = actor(permissions);
        authorize_support_ticket_attachment_target(
            c,
            facts,
            &actor,
            "support_ticket",
            purpose,
            "ticket-1",
            operation,
        )
        .await
    }

    // The stub port never touches the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every
    // other DB-gated proof in this crate).
    #[tokio::test]
    async fn authorize_routing_reads_and_guard_order_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::present();

            // Outside the family: falls through without any read.
            let nobody = actor(&[]);
            let scope = authorize_support_ticket_attachment_target(
                &mut connection,
                &stub,
                &nobody,
                "employee_request",
                "support_evidence",
                "ticket-1",
                Operation::Read,
            )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);
            assert_eq!(stub.guard_calls.load(Ordering::SeqCst), 0);

            // Reads never consult eligibility or the guard.
            let scope = authorize(
                &mut connection,
                &stub,
                &["support.read"],
                "support_evidence",
                Operation::Read,
            )
            .await
            .unwrap()
            .unwrap();
            assert!(!scope.editable);
            assert_eq!(scope.version, 9);
            assert_eq!(stub.eligible_calls.load(Ordering::SeqCst), 0);
            assert_eq!(stub.guard_calls.load(Ordering::SeqCst), 0);

            // Writes: eligibility witness, pure guard decision,
            // then the guard statement under the retained key.
            let scope = authorize(
                &mut connection,
                &stub,
                &["support.read", "support.work"],
                "support_evidence",
                Operation::Write,
            )
            .await
            .unwrap()
            .unwrap();
            assert!(scope.editable);
            assert_eq!(stub.eligible_calls.load(Ordering::SeqCst), 1);
            assert_eq!(stub.guard_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                stub.last_guard.lock().unwrap().clone(),
                Some((9, "attachment-policy-ticket-1".to_owned(), false))
            );

            // Manager writes carry manager=true into the guard kind.
            authorize(
                &mut connection,
                &stub,
                &["support.read", "support.manage"],
                "customer_shareable",
                Operation::Bind,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(
                stub.last_guard.lock().unwrap().clone(),
                Some((9, "attachment-policy-ticket-1".to_owned(), true))
            );

            // A locked status refuses in the pure guard decision,
            // before the guard statement runs.
            let mut locked = Stub::present();
            locked.row.as_mut().unwrap().status = "resolved".into();
            let error = authorize(
                &mut connection,
                &locked,
                &["support.read", "support.manage"],
                "support_evidence",
                Operation::Write,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "SUPPORT_EVIDENCE_LOCKED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(locked.guard_calls.load(Ordering::SeqCst), 0);

            // The pure scope decision alone must not run the guard
            // for reads (documents the layering the authorize fn
            // relies on).
            let row = stub.row.clone().unwrap();
            assert!(
                support_ticket_scope(
                    &actor(&["support.read"]),
                    Operation::Read,
                    "support_evidence",
                    Some(&row),
                )
                .is_ok()
            );
        })
        .await;
    }

    // The unresolved D1 seam refuses every port method with the
    // exact bind code and never grants, even for a manager write;
    // non-Support targets still fall through without a read.
    #[tokio::test]
    async fn unresolved_facts_refuse_every_method_with_d1_code() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let facts = UnresolvedSupportTicketFacts;
            let manager = actor(&["support.read", "support.manage", "support.work"]);

            let read = facts
                .read_ticket(&mut connection, &manager, "ticket-1")
                .await
                .unwrap_err();
            let eligible = facts
                .evidence_eligible(&mut connection, "ticket-1", "user-1")
                .await
                .unwrap_err();
            let guard = facts
                .evidence_guard(&mut connection, &manager, "ticket-1", 9, "k", true)
                .await
                .unwrap_err();
            for error in [read, eligible, guard] {
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::Unavailable);
                        assert_eq!(error.code, "SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }

            // Authorize refuses before any grant, read or write.
            for operation in [Operation::Read, Operation::Write] {
                let error = authorize(
                    &mut connection,
                    &facts,
                    &["support.read", "support.manage", "support.work"],
                    "support_evidence",
                    operation,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }

            // Outside the family: falls through, no refusal.
            let scope = authorize_support_ticket_attachment_target(
                &mut connection,
                &facts,
                &manager,
                "employee_request",
                "support_evidence",
                "ticket-1",
                Operation::Read,
            )
            .await
            .unwrap();
            assert_eq!(scope, None);
        })
        .await;
    }
}
