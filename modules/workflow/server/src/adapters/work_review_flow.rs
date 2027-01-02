//! PostgreSQL adapter for the Work review flow read.
//!
//! The retained `getWorkReview` flow branch is workflow-owned:
//! `resolveFlow(db, actor, kind, id)` in
//! `modules/workflow/server/src/adapters/flow-routing.ts:39` runs the
//! per-kind purchase guard, then the application `readFlow`, then the
//! expense/leave document decoration (which only folds `canAct`/
//! `canManage` and, for leave, re-proves the source — neither changes
//! the projected steps/record version). This read binds the same
//! machinery through [`PgCombinedFlowResolver::resolve_view_parts`]
//! (the full-view parts sibling) and projects them onto the review
//! flow facts in `domain::work_review_flow`.
//!
//! Visibility is the retained one: the guard runs before the record
//! read, and the record read is company-scoped (`SELECT *` by
//! company + id, the owner table per kind). Missing, foreign and
//! unmatched-kind rows fail closed with `FLOW_NOT_FOUND` (NotFound,
//! the retained `flowRecord` refusal). The expense/leave purchase
//! guards and the expense/request route facts stay composition
//! ports (People Payroll owned), exactly as the TS adapter binds
//! them; there is no `()` default for those ports, so an unbound
//! composition cannot compile this read.
use crate::adapters::flow_resolution::PgCombinedFlowResolver;
use crate::application::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, ExpenseFlowFactsPort, ExpenseFlowGuard,
    InventoryFlowPurchaseGuard, InvoiceFlowFactsPort, InvoiceFlowGuard, JournalFlowGuard,
    MarkedCountAuthorityPort, RequestFlowFactsPort, WorkforceFlowPurchaseGuard,
};
use crate::domain::flow_resolution::FlowResolutionActor;
use crate::domain::work_review_flow::{
    WorkReviewFlowFacts, work_review_flow_facts, work_review_flow_kind,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::PgConnection;

fn flow_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "FLOW_NOT_FOUND",
        "Workflow document not found in this company.",
    )
}

/// Read the Work review flow facts for one record on the caller's
/// Holding connection.
///
/// `resolver` is the composition-bound combined flow resolver (the
/// same binding the Work Projection routing probe constructs);
/// `actor` carries the authorized context facts (user, company,
/// assignment, role and projected permission facts) and `now` the
/// retained policy instant. `flow_kind` accepts only the four
/// review kinds (`expense`, `leave`, `staff_task`, `request`); any
/// other value refuses with Business `FLOW_NOT_FOUND` before any
/// SQL runs. Guard refusals and missing/foreign records surface
/// unchanged from the bound resolver.
#[allow(clippy::too_many_arguments)]
pub async fn read_work_review_flow<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
>(
    connection: &mut PgConnection,
    resolver: &PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>,
    actor: &FlowResolutionActor,
    flow_kind: &str,
    id: &str,
    now: TimestampMillis,
) -> Result<WorkReviewFlowFacts, PgTransactionError<BusinessError>> {
    let Some(kind) = work_review_flow_kind(flow_kind) else {
        return Err(flow_not_found().into());
    };
    let (_fact, steps, view) = resolver
        .resolve_view_parts(connection, actor, kind, id, now)
        .await?;
    Ok(work_review_flow_facts(kind, &steps, &view))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::flow_resolution::{
        PgCombinedFlowResolvers, PgExpenseFlowResolver, PgInventoryFlowResolver,
        PgInvoiceFlowResolver, PgJournalFlowResolver, PgLeaveFlowResolver, PgOrderFlowResolver,
        PgPayrollFlowResolver, PgRequestFlowResolver,
    };
    use crate::application::flow_resolution::{ExpenseRouteInput, RequestSpendingStepInput};
    use crate::domain::flow_resolution::{
        ExpenseRouteFact, FlowResolutionActor, InvoiceRequestFact, MarkedCountKind, OrderFlowFacts,
        PurchasedAccess,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgWorkFuture, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Admitting/empty stubs: this suite exercises the unguarded
    // staff_task read and the kind fence, so no stub is ever called.
    struct Stub;
    static CALLS: AtomicUsize = AtomicUsize::new(0);

    type AccessFuture<'a> = PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;

    macro_rules! admit {
        () => {{
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(None) })
        }};
    }

    impl InventoryFlowPurchaseGuard for Stub {
        fn count_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _auth: &'a dyn MarkedCountAuthorityPort,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
        fn transfer_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
    }

    impl WorkforceFlowPurchaseGuard for Stub {
        fn payroll_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
        fn leave_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
    }

    impl JournalFlowGuard for Stub {
        fn journal_guard<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(()) })
        }
    }

    impl CommerceFlowPurchaseGuard for Stub {
        fn order_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
    }

    impl CommerceOrderFlowFactsPort for Stub {
        fn order_facts<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<OrderFlowFacts>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(None) })
        }
    }

    impl InvoiceFlowGuard for Stub {
        fn invoice_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
    }

    impl InvoiceFlowFactsPort for Stub {
        fn invoice_request<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _source_id: Option<&'a str>,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(None) })
        }
        fn invoice_journal_posted_by<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _journal_id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(None) })
        }
        fn invoice_spending_users<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            _role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    impl ExpenseFlowGuard for Stub {
        fn expense_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> AccessFuture<'a> {
            admit!()
        }
    }

    impl ExpenseFlowFactsPort for Stub {
        fn expense_route<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _input: &'a ExpenseRouteInput<'a>,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(ExpenseRouteFact {
                    steps: Vec::new(),
                    blocked_reason: None,
                })
            })
        }
        fn expense_pool_candidates<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _record_id: &'a str,
            _ordinal: i64,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn expense_spending_users<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            _role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    impl RequestFlowFactsPort for Stub {
        fn request_purchase_route<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _company: &'a str,
            _owner: &'a str,
            _excluded: &'a [&'a str],
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(ExpenseRouteFact {
                    steps: Vec::new(),
                    blocked_reason: None,
                })
            })
        }
        fn request_department_route<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _company: &'a str,
            _owner: &'a str,
            _excluded: &'a [&'a str],
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(ExpenseRouteFact {
                    steps: Vec::new(),
                    blocked_reason: None,
                })
            })
        }
        fn request_spending_step_candidates<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _input: &'a RequestSpendingStepInput<'a>,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    impl MarkedCountAuthorityPort for Stub {
        fn require_marked_authority<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _kind: MarkedCountKind,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(()) })
        }
    }

    fn resolver()
    -> PgCombinedFlowResolver<Stub, Stub, Stub, Stub, Stub, Stub, Stub, Stub, Stub, Stub, Stub>
    {
        PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
            inventory: PgInventoryFlowResolver::with_authority(Stub, Stub),
            leave: PgLeaveFlowResolver::new(Stub),
            journal: PgJournalFlowResolver::new(Stub),
            order: PgOrderFlowResolver::new(Stub, Stub),
            invoice: PgInvoiceFlowResolver::new(Stub, Stub),
            expense: PgExpenseFlowResolver::new(Stub, Stub),
            payroll: PgPayrollFlowResolver::new(Stub),
            request: PgRequestFlowResolver::new(Stub),
        })
    }

    fn actor(company_id: &str) -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "owner-user".into(),
            company_id: company_id.into(),
            assignment_id: "a-owner".into(),
            role: "owner".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: None,
            display_name: None,
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','owner','Owner',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','owner',1,'[\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-creator','creator-user','company','Creator User','TH','active',1,'system',0,0),\
             ('p-assignee','assignee-user','company','Assignee User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-creator','p-creator','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-assignee','p-assignee','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-creator','creator-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-assignee','assignee-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO staff_tasks(id,company_id,title,creator_user_id,assignee_user_id,due_at,state,blocked_reason,start_approvers_json,created_at,updated_at) VALUES \
             ('task-ready','company','Ready task','creator-user','assignee-user',1,'ready',NULL,'[]',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn work_review_flow_over_postgres() {
        // DB-gated like the sibling flow suites: absent locally, the
        // fixture's administrator URL filters this test out.
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(1_700_000_000_000);
            let resolver = resolver();

            // staff_task ready: draft (creator) then work (assignee).
            let facts = read_work_review_flow(
                &mut transaction,
                &resolver,
                &actor("company"),
                "staff_task",
                "task-ready",
                now,
            )
            .await
            .unwrap();
            assert_eq!(facts.record_version, 1);
            assert_eq!(facts.steps.len(), 2);
            assert_eq!(facts.steps[0].action, "Prepare and submit");
            assert_eq!(facts.steps[0].primary_name.as_deref(), Some("Creator User"));
            assert_eq!(facts.steps[1].action, "Start / complete assigned work");
            assert_eq!(
                facts.steps[1].primary_name.as_deref(),
                Some("Assignee User")
            );
            assert_eq!(facts.steps[1].status, "current");
            assert_eq!(
                facts.current_action.as_deref(),
                Some("Start / complete assigned work")
            );
            assert_eq!(facts.next, None);

            let replayed = read_work_review_flow(
                &mut transaction,
                &resolver,
                &actor("company"),
                "staff_task",
                "task-ready",
                now,
            )
            .await
            .unwrap();
            assert_eq!(replayed, facts);

            // Missing and foreign-company records stay FLOW_NOT_FOUND.
            for (company, id) in [("company", "task-missing"), ("other-company", "task-ready")] {
                let error = read_work_review_flow(
                    &mut transaction,
                    &resolver,
                    &actor(company),
                    "staff_task",
                    id,
                    now,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::NotFound, "{company} {id}");
                        assert_eq!(error.code, "FLOW_NOT_FOUND");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }

            // Unmatched kinds fail closed before any guard/record read:
            // the stub ports must never have been called.
            for kind in ["order", "payroll", "bogus", ""] {
                let error = read_work_review_flow(
                    &mut transaction,
                    &resolver,
                    &actor("company"),
                    kind,
                    "task-ready",
                    now,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::NotFound, "{kind}");
                        assert_eq!(error.code, "FLOW_NOT_FOUND");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }
            assert_eq!(
                CALLS.load(Ordering::SeqCst),
                0,
                "kind fence must run no SQL"
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
