//! Owner-local invoice payment-flow facade for the Files content
//! authority: the full retained `invoiceFlow` outcome
//! (`invoicePaymentOwner`'s editable gate in
//! `adapters/invoice-payment-evidence.ts`).
//!
//! Census of the retained TypeScript:
//!
//! ```text
//! invoiceFlow = createNativeFlowReader('invoice',
//!   { requireHistory: async () => {}, decorate: view => view })
//! flow = await invoiceFlow(db, actor, id)
//! if (!["posted","partially_paid"].includes(invoice.status) || !flow.canAct)
//!   throw 403 TREASURY_REQUIRED (flow.blocker ?? default)
//! ```
//!
//! `createNativeFlowReader` is `resolveFlow(actor, 'invoice', id)`
//! with no decoration. The view's retained derivation
//! (`application/flow-routing.ts` `readFlow` + invoice
//! `definitions()` branch) is:
//!
//! - steps `draft` (finance_approver pool; strict spending pool
//!   only for a `commerce_fulfillment` source with a saved
//!   spendingPolicy approval) and `posted` (treasury pool —
//!   `spendingUsers(scope, "treasury")` for payable invoices,
//!   else role pool — minus excluded payers: creator, approver,
//!   linked-request requester/creator, approval deciders, and the
//!   linked journal's `posted_by`);
//! - current remapped `in_review -> draft`, `partially_paid ->
//!   posted`; terminal when paid/settled/voided/no-charge, or
//!   `posted` with zero outstanding;
//! - `canAct = !blocker && current.primary.userId === actor.userId
//!   && flowRoleAllowed(actor, current)`;
//! - `blocker = terminal ? null : blocked_reason ||
//!   current.blocker || (!current ? repair : null)`.
//!
//! The landed Workflow resolver already computes exactly this: the
//! enriched `PgInvoiceFlowResolver` path folds
//! `flow_can_act`/`flow_blocker` with `manage_blocked = false` for
//! `invoice` (no document decoration), i.e. `can_act` is the exact
//! retained `canAct`. This facade binds its Finance-owned pieces
//! (the legacy-invoice fence as the workflow `InvoiceFlowGuard`,
//! the linked-journal `posted_by` read) and leaves the two
//! facts Finance cannot read — the Records linked request and the
//! People `spendingUsers` pools (Finance has no
//! records/people-payroll dependency) — behind
//! [`InvoicePaymentExternalFactsPort`], which composition binds.
//! All reads run on the caller's already-open connection inside its
//! transaction; no transaction is opened or committed here, and no
//! statement text is retyped (the fence and journal reads execute
//! the registered plans in `invoice_flow`).
use crate::adapters::invoice_flow::{read_workflow_journal_posted_by, require_invoice_flow_read};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use erpx_workflow_server::public::flow_resolution::{
    EnrichedFlowItemResolver, FlowResolutionActor, InvoiceFlowFactsPort, InvoiceFlowGuard,
    InvoiceRequestFact, PgInvoiceFlowResolver, PurchasedAccess,
};
use erpx_workflow_server::public::flow_work::EnrichedFlowFact;
use erpx_workflow_server::public::routing_attention::FlowKind;
use sqlx::PgConnection;

/// The retained invoice flow outcome the Files `invoicePaymentOwner`
/// editable gate consumes, field-for-field the `FlowView` subset:
/// `canAct`, `blocker`, the current step's presence/action/primary,
/// and `canManage`. `can_manage` is the enriched producer's
/// pre-authority value (`!manage_blocked`, always true for
/// `invoice` — there is no decoration); the retained view ANDs the
/// live `companyAuthority(actor)` fact, which stays composition's
/// (see the workflow `EnrichedFlowFact` docs).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvoicePaymentFlowOutcome {
    pub can_act: bool,
    pub blocker: Option<String>,
    pub has_current: bool,
    pub current_action: Option<String>,
    pub current_team_name: Option<String>,
    pub current_primary_user_id: Option<String>,
    pub current_primary_name: Option<String>,
    pub can_manage: bool,
}

impl From<EnrichedFlowFact> for InvoicePaymentFlowOutcome {
    fn from(fact: EnrichedFlowFact) -> Self {
        let primary = fact.current_primary;
        Self {
            can_act: fact.can_act,
            blocker: fact.blocker,
            has_current: fact.has_current,
            current_action: fact.current_action,
            current_team_name: fact.current_team_name,
            current_primary_user_id: primary.as_ref().map(|primary| primary.user_id.clone()),
            current_primary_name: primary.map(|primary| primary.name),
            can_manage: fact.can_manage,
        }
    }
}

/// External invoice facts Finance cannot read itself, mirroring the
/// workflow `InvoiceFlowFactsPort` subsets with identical
/// inputs/outputs (the expense-flow facts precedent): the Records
/// linked-request fact (only for `commerce_fulfillment` sources)
/// and the People Payroll `spendingUsers` pools (strict snapshots
/// and payable invoices). Composition binds the Records and People
/// ports here on the same connection.
pub trait InvoicePaymentExternalFactsPort: Send + Sync {
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        source_id: Option<&'a str>,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError>;

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError>;
}

impl<T: InvoicePaymentExternalFactsPort + ?Sized> InvoicePaymentExternalFactsPort for &T {
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        source_id: Option<&'a str>,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
        (**self).invoice_request(connection, actor, source_id, now)
    }

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        (**self).invoice_spending_users(connection, actor, branch_id, department_id, role, now)
    }
}

/// Workflow `InvoiceFlowGuard` binding: the landed Finance
/// legacy-invoice fence (`require_invoice_flow_read`). A passed
/// fence admits with `None` access (no purchase fact, no
/// decoration), exactly as the workflow trait documents; a
/// `field_service` source is refused `Unavailable`
/// (`NATIVE_SERVICE_INVOICE_FLOW_REQUIRED`) before any flow read.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgFinanceInvoiceFlowGuard;

impl InvoiceFlowGuard for PgFinanceInvoiceFlowGuard {
    fn invoice_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
        Box::pin(async move {
            require_invoice_flow_read(connection, &actor.company_id, id).await?;
            Ok(None)
        })
    }
}

/// Workflow `InvoiceFlowFactsPort` binding: the linked-journal
/// `posted_by` read is Finance's own registered plan; the linked
/// request and spending pools delegate to the external port.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PgFinanceInvoiceFlowFacts<F>(pub F);

impl<F: InvoicePaymentExternalFactsPort> InvoiceFlowFactsPort for PgFinanceInvoiceFlowFacts<F> {
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        source_id: Option<&'a str>,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
        self.0.invoice_request(connection, actor, source_id, now)
    }

    fn invoice_journal_posted_by<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        journal_id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            read_workflow_journal_posted_by(connection, &actor.company_id, journal_id).await
        })
    }

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        self.0
            .invoice_spending_users(connection, actor, branch_id, department_id, role, now)
    }
}

/// Resolve the retained invoice flow outcome for one invoice on the
/// caller's connection: the legacy-invoice fence, then the enriched
/// workflow invoice resolution (`can_act`/`blocker` field-identical
/// to the retained `FlowView` subset). A missing/foreign invoice is
/// the workflow document read's `404 FLOW_NOT_FOUND`; a
/// `field_service` source is the fence's `503
/// NATIVE_SERVICE_INVOICE_FLOW_REQUIRED`. All other errors
/// propagate unchanged.
pub async fn resolve_invoice_payment_flow<F>(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    id: &str,
    now: TimestampMillis,
    external: &F,
) -> Result<InvoicePaymentFlowOutcome, PgTransactionError<BusinessError>>
where
    F: InvoicePaymentExternalFactsPort,
{
    let resolver = PgInvoiceFlowResolver::new(
        PgFinanceInvoiceFlowGuard,
        PgFinanceInvoiceFlowFacts(external),
    );
    let fact = resolver
        .resolve_enriched_item(connection, actor, FlowKind::Invoice, id, now)
        .await?;
    Ok(fact.into())
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor(user_id: &str, company_id: &str) -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: user_id.into(),
            company_id: company_id.into(),
            assignment_id: "a-mgr".into(),
            role: "mgr-role".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
            has_commerce_read: true,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: Some(vec!["workflow.treasury".into()]),
            display_name: None,
        }
    }

    /// Scripted external facts: the treasury pool is the seeded
    /// manager in `company`, empty in `empty-co` (the blocker
    /// population); linked requests never resolve here because no
    /// seeded invoice is a `commerce_fulfillment` source.
    struct FakeExternal;

    impl InvoicePaymentExternalFactsPort for FakeExternal {
        fn invoice_request<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _source_id: Option<&'a str>,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
            Box::pin(async move { Ok(None) })
        }

        fn invoice_spending_users<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            actor: &'a FlowResolutionActor,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            let users = if role == "treasury" && actor.company_id == "company" {
                vec!["mgr-user".to_owned()]
            } else {
                Vec::new()
            };
            Box::pin(async move { Ok(users) })
        }
    }

    #[test]
    fn outcome_projection_carries_enriched_fields() {
        let outcome = InvoicePaymentFlowOutcome::from(EnrichedFlowFact {
            can_act: true,
            has_current: true,
            current_action: Some("Record payment and attach bank slip".into()),
            current_team_name: Some("Company".into()),
            current_primary: Some(erpx_workflow_server::public::flow_work::EnrichedPrimary {
                user_id: "mgr-user".into(),
                name: "Manager User".into(),
            }),
            blocker: None,
            step_primary_user_ids: vec!["mgr-user".into()],
            history_actor_names: vec![],
            history_actor_user_ids: vec![],
            can_manage: true,
            current_key: Some("invoicing".into()),
            state: Some("posted".into()),
            route_blocked_reason: None,
        });
        assert!(outcome.can_act);
        assert_eq!(outcome.blocker, None);
        assert!(outcome.has_current);
        assert_eq!(outcome.current_primary_user_id.as_deref(), Some("mgr-user"));
        assert!(outcome.can_manage);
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
             ('*','mgr-role','Manager',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','mgr-role',1,'[\"workflow.treasury\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-mgr','mgr-user','company','Manager User','TH','active',1,'system',0,0),\
             ('p-creator','creator-user','company','Creator User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-mgr','p-mgr','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-mgr','mgr-user','mgr-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0),\
             ('chart-2','empty-co','Main chart','THB','system',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1),\
             ('period-2','empty-co','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-cash','chart-1','company','1000','Cash','asset',NULL,'THB',0,0),\
             ('acct-ar2','chart-2','empty-co','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev2','chart-2','empty-co','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-cash2','chart-2','empty-co','1000','Cash','asset',NULL,'THB',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','supplier','SUP1','Supplier One','THB',1,1),\
             ('party-2','empty-co','supplier','SUP2','Supplier Two','THB',1,1);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,journal_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('invoice-payable','company','party-1','payable','INV-Y','2026-01-10','2026-02-10','THB',3000,3000,3000,'acct-rev','acct-cash',NULL,NULL,'posted',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-zero','company','party-1','payable','INV-Z','2026-01-10','2026-02-10','THB',3000,3000,0,'acct-rev','acct-cash',NULL,NULL,'posted',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-paid','company','party-1','payable','INV-P','2026-01-10','2026-02-10','THB',3000,3000,0,'acct-rev','acct-cash',NULL,NULL,'paid',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-field','company','party-1','payable','INV-F','2026-01-10','2026-02-10','THB',3000,3000,3000,'acct-rev','acct-cash','field_service','order-9','posted',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-empty-co','empty-co','party-2','payable','INV-E','2026-01-10','2026-02-10','THB',3000,3000,3000,'acct-rev2','acct-cash2',NULL,NULL,'posted',NULL,1,'creator-user',NULL,1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn invoice_payment_flow_outcomes() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let external = FakeExternal;
            let mgr = actor("mgr-user", "company");

            // Eligible current primary: the seeded treasury payer is
            // the posted step's sole candidate and the actor.
            let outcome = resolve_invoice_payment_flow(
                &mut transaction,
                &mgr,
                "invoice-payable",
                now(),
                &external,
            )
            .await
            .unwrap();
            assert!(outcome.can_act, "{outcome:?}");
            assert_eq!(outcome.blocker, None);
            assert!(outcome.has_current);
            assert_eq!(outcome.current_primary_user_id.as_deref(), Some("mgr-user"));

            // Same invoice, different actor: current step stands
            // with no blocker, but can_act is false (not primary).
            let outsider = actor("outsider-user", "company");
            let outcome = resolve_invoice_payment_flow(
                &mut transaction,
                &outsider,
                "invoice-payable",
                now(),
                &external,
            )
            .await
            .unwrap();
            assert!(!outcome.can_act, "{outcome:?}");
            assert_eq!(outcome.blocker, None);
            assert!(outcome.has_current);

            // No eligible payer in the company: the step blocker is
            // the retained no-eligible-staff message and can_act is
            // false.
            let empty_actor = actor("mgr-user", "empty-co");
            let outcome = resolve_invoice_payment_flow(
                &mut transaction,
                &empty_actor,
                "invoice-empty-co",
                now(),
                &external,
            )
            .await
            .unwrap();
            assert!(!outcome.can_act, "{outcome:?}");
            assert!(outcome.has_current);
            assert_eq!(
                outcome.blocker.as_deref(),
                Some("No eligible staff member. Configure active staff and role coverage.")
            );

            // Terminal invoices: no current step, no blocker.
            for id in ["invoice-zero", "invoice-paid"] {
                let outcome =
                    resolve_invoice_payment_flow(&mut transaction, &mgr, id, now(), &external)
                        .await
                        .unwrap();
                assert!(!outcome.can_act, "{id}: {outcome:?}");
                assert!(!outcome.has_current, "{id}: {outcome:?}");
                assert_eq!(outcome.blocker, None, "{id}: {outcome:?}");
            }

            // Field-service source: the fence refuses before any
            // flow read.
            let error = resolve_invoice_payment_flow(
                &mut transaction,
                &mgr,
                "invoice-field",
                now(),
                &external,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "NATIVE_SERVICE_INVOICE_FLOW_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Missing invoice: the workflow document read 404s.
            let error = resolve_invoice_payment_flow(
                &mut transaction,
                &mgr,
                "invoice-missing",
                now(),
                &external,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "FLOW_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
