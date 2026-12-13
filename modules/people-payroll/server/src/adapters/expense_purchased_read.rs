//! Owner-local purchased-read wrapper prep for expense reads:
//! Rust port of the retained `withExpensePurchasedRead` composition
//! (`expense-purchases.ts` `owned(read=true)` +
//! `expensePresentationRows` decoration + legacy approval
//! initialization triggers from `application/expense-reads.ts`), on
//! the caller's already-open connection.
//!
//! Retained order (non-disabled), preserved exactly:
//! 1. `people.expenses` **history** purchase check (enforced throws
//!    the catalogue denial code; shadow observes and admits) — via
//!    the landed [`expense_purchased_access`];
//! 2. current-assignment authority image captured
//!    ([`expense_purchase_authority_image`]; unresolved is
//!    `403 EXPENSE_ACCESS_CHANGED`);
//! 3. the caller's read runs (visibility + legacy initialization +
//!    decoration stay inside the read, as retained);
//! 4. deferred-effects flush (composition-bound finance flush);
//! 5. authority image rechecked (changed is the same 403);
//! 6. history purpose rechecked (the read unit's only purpose).
//!
//! Disabled enforcement skips every gate and runs the read
//! directly, exactly as TS `owned()` does. Unit borrowing/nesting,
//! purchase-lock acquisition, the purchase-boundary before/after
//! assertions, final-guard registry, and transaction ownership
//! remain composition duties (the TS `Unit` WeakMap registry is
//! the caller's unit bookkeeping, not this crate's).
//!
//! Legacy approval initialization (`approvalView` on the workflow
//! owner) stays behind [`ExpensePurchasedReadPorts`]: this module
//! executes only the trigger reads (`RD_EXPENSE_LEGACY_IDS` /
//! `RD_EXPENSE_LEGACY_VERSION_ROW`, registered plans verbatim) and
//! the retained trigger predicates — list initializes **every**
//! legacy id before the visible read; get initializes only when
//! the row is legacy. The workflow init write itself is
//! composition/workflow-owned and never invented here.
use crate::adapters::expense_route::{
    ExpensePurchaseAuthorityActor, ExpensePurchasedAccess, expense_purchase_authority_image,
    expense_purchased_access,
};
use crate::adapters::expense_work::ExpenseWorkRow;
use crate::adapters::leave_flow_guard::people_enforcement_mode;
use crate::adapters::native_read_sql::{
    RD_EXPENSE_LEGACY_IDS, RD_EXPENSE_LEGACY_VERSION_ROW, read_statement,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};
use std::future::Future;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Purchased-read capability (retained `people.expenses`).
pub const EXPENSE_PURCHASE_CAPABILITY: &str = "people.expenses";

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXPENSE_ACCESS_CHANGED",
        "The original Expense assignment or session is no longer current.",
    )
}

fn wrapper_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_PURCHASED_READ_UNAVAILABLE",
        "The expense purchased-read composition is unavailable.",
    )
}

/// Pure history-gate decision mirroring retained
/// `checkPurchasedCapability` for the read purpose: disabled and
/// shadow admit (shadow observes only); enforced admits only an
/// allowed decision, otherwise throws the catalogue denial code.
pub fn expense_purchased_history_gate(
    mode: PackageEnforcementMode,
    history_allowed: bool,
    denial_code: &'static str,
) -> Result<(), BusinessError> {
    match mode {
        PackageEnforcementMode::Disabled | PackageEnforcementMode::Shadow => Ok(()),
        PackageEnforcementMode::Enforced if history_allowed => Ok(()),
        PackageEnforcementMode::Enforced => Err(BusinessError::new(
            FailureKind::Forbidden,
            denial_code,
            "This package does not permit the requested work.",
        )),
    }
}

/// Presentation decoration flags mirroring retained
/// `expensePresentationRows`: disabled leaves rows untouched
/// (`None`); otherwise the row gains purchase new-work /
/// settle-existing markers, and a denied settle-existing also
/// zeroes decide/post/pay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpensePresentationFlags {
    pub purchase_new_work: bool,
    pub purchase_settle_existing: bool,
    pub zero_decide_post_pay: bool,
}

pub fn expense_presentation_flags(
    mode: PackageEnforcementMode,
    access: Option<&ExpensePurchasedAccess>,
) -> Option<ExpensePresentationFlags> {
    if mode == PackageEnforcementMode::Disabled {
        return None;
    }
    let access = access?;
    Some(ExpensePresentationFlags {
        purchase_new_work: access.new_work,
        purchase_settle_existing: access.settle_existing,
        zero_decide_post_pay: !access.settle_existing,
    })
}

/// Retained list trigger: initialize approval for **every** legacy
/// id (in returned order) before the visible read.
pub fn legacy_init_ids_for_list(legacy_ids: &[String]) -> Vec<String> {
    legacy_ids.to_vec()
}

/// Retained get trigger: initialize only when the row is legacy.
pub fn legacy_init_needed_for_get(is_legacy: bool) -> bool {
    is_legacy
}

/// Composition-bound companion hooks for the purchased read. Every
/// default fails loud: an unbound flush or legacy-init write can
/// never pass silently or be fabricated here.
pub trait ExpensePurchasedReadPorts: Sync {
    /// Retained `flushFinanceDeferredEffects(transaction)` after the
    /// read, before the authority recheck. Composition binds the
    /// finance owner flush (`flush_finance_deferred_effects`).
    fn flush_deferred_effects<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(wrapper_unavailable().into()) })
    }

    /// Retained legacy approval initialization
    /// (`approvalView(db, "expense", id, actor)` workflow write).
    /// Composition binds the workflow owner init; this crate never
    /// writes approval rows itself.
    fn initialize_legacy_approval<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a ExpensePurchaseAuthorityActor,
        _id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(wrapper_unavailable().into()) })
    }
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("expense purchased-read plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    numbered(statement.sql)
}

/// Retained `legacyIds` read (`RD_EXPENSE_LEGACY_IDS`, bind
/// `[company_id]`): in-flight legacy expenses awaiting approval
/// initialization, in plan order.
pub async fn expense_legacy_ids(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<Vec<String>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_EXPENSE_LEGACY_IDS)))
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows
        .iter()
        .map(|row| row.try_get::<String, _>("id"))
        .collect::<Result<Vec<_>, _>>()?)
}

/// Retained `isLegacy` read (`RD_EXPENSE_LEGACY_VERSION_ROW`,
/// binds `[id, company_id]`): true when the row exists at
/// `workflow_version=1`.
pub async fn expense_is_legacy(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<bool> {
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_EXPENSE_LEGACY_VERSION_ROW)))
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.is_some())
}

/// List-path legacy initialization: read legacy ids owner-side, then
/// run the composition init hook for each, in order, before the
/// caller's visible read.
pub async fn initialize_legacy_approvals_for_list<P: ExpensePurchasedReadPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    company_id: &str,
) -> TxResult<()> {
    let ids = expense_legacy_ids(connection, company_id).await?;
    for id in legacy_init_ids_for_list(&ids) {
        ports
            .initialize_legacy_approval(connection, actor, &id)
            .await
            .map_err(PgTransactionError::from)?;
    }
    Ok(())
}

/// Get-path legacy initialization: hook runs only when the row is
/// legacy (`workflow_version=1` in this company).
pub async fn initialize_legacy_approval_for_get<P: ExpensePurchasedReadPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    company_id: &str,
    id: &str,
) -> TxResult<()> {
    if legacy_init_needed_for_get(expense_is_legacy(connection, company_id, id).await?) {
        ports
            .initialize_legacy_approval(connection, actor, id)
            .await
            .map_err(PgTransactionError::from)?;
    }
    Ok(())
}

/// The caller's visibility read, bound by composition as a port
/// (trait-object precedent: the closure shape cannot reborrow the
/// caller connection across the awaited run). Errors propagate
/// unchanged as transaction errors.
pub trait ExpensePurchasedReadRun<R>: Sync {
    fn run_expense_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, R, BusinessError>;
}

/// Retained `withExpensePurchasedRead` order on the caller's
/// connection (see module docs).
pub async fn with_expense_purchased_read_pg<R, P: ExpensePurchasedReadPorts>(
    connection: &mut PgConnection,
    ports: &P,
    run: &dyn ExpensePurchasedReadRun<R>,
    actor: &ExpensePurchaseAuthorityActor,
    now: TimestampMillis,
) -> TxResult<R> {
    let mode = people_enforcement_mode().map_err(PgTransactionError::from)?;
    with_expense_purchased_read_with_mode(connection, ports, run, actor, now, mode).await
}

pub(crate) async fn with_expense_purchased_read_with_mode<R, P: ExpensePurchasedReadPorts>(
    connection: &mut PgConnection,
    ports: &P,
    run: &dyn ExpensePurchasedReadRun<R>,
    actor: &ExpensePurchaseAuthorityActor,
    now: TimestampMillis,
    mode: PackageEnforcementMode,
) -> TxResult<R> {
    if mode == PackageEnforcementMode::Disabled {
        return run.run_expense_read(connection).await;
    }
    // 1+2. History purchase check, then authority capture (retained order).
    let _access = expense_purchased_access(connection, &actor.company_id, now).await?;
    let before = expense_purchase_authority_image(connection, actor)
        .await?
        .ok_or_else(|| PgTransactionError::from(access_changed()))?;
    // 3. Caller read.
    let result = run.run_expense_read(connection).await?;
    // 4. Deferred-effects flush (composition-bound finance flush).
    ports
        .flush_deferred_effects(connection)
        .await
        .map_err(PgTransactionError::from)?;
    // 5. Authority recheck.
    let after = expense_purchase_authority_image(connection, actor).await?;
    if after.as_deref() != Some(before.as_str()) {
        return Err(access_changed().into());
    }
    // 6. History purpose recheck (the read unit's only purpose).
    expense_purchased_access(connection, &actor.company_id, now).await?;
    Ok(result)
}

// ---------------------------------------------------------------------------
// Presentation decoration execution (retained `expensePresentationRows` +
// `canEditExpense`/`canReviewExpense` purchase terms)
// ---------------------------------------------------------------------------

/// Apply purchased-read presentation flags to one decorated work
/// row (`ExpenseWorkRow`, the WP transport shape): disabled
/// (`flags == None`) leaves the row byte-unchanged; otherwise the
/// purchase markers are stamped and a denied settle-existing
/// zeroes decide/post/pay, exactly as retained. (The expense-work
/// read path carries an inline copy of this post-map; this fn is
/// the shared owner-local form for composition-assembled reads.)
pub fn decorate_expense_work_row(
    row: &mut ExpenseWorkRow,
    flags: Option<ExpensePresentationFlags>,
) {
    let Some(flags) = flags else {
        return;
    };
    row.expense_purchase_new_work = Some(i64::from(flags.purchase_new_work));
    row.expense_purchase_settle_existing = Some(i64::from(flags.purchase_settle_existing));
    if flags.zero_decide_post_pay {
        row.can_decide = 0;
        row.can_post = 0;
        row.can_pay = 0;
    }
}

/// Batch form of [`decorate_expense_work_row`].
pub fn decorate_expense_work_rows(
    rows: &mut [ExpenseWorkRow],
    flags: Option<ExpensePresentationFlags>,
) {
    for row in rows.iter_mut() {
        decorate_expense_work_row(row, flags);
    }
}

/// Generic JSON-row form (retained TS `ExpenseRow` record): stamps
/// `expense_purchase_new_work` / `expense_purchase_settle_existing`
/// (1/0) and, when settle-existing is denied, zeroes `can_decide` /
/// `can_post` / `can_pay`. Disabled (`flags == None`) adds nothing.
pub fn decorate_expense_row_map(
    row: &mut serde_json::Map<String, serde_json::Value>,
    flags: Option<ExpensePresentationFlags>,
) {
    let Some(flags) = flags else {
        return;
    };
    row.insert(
        "expense_purchase_new_work".into(),
        serde_json::Value::from(i64::from(flags.purchase_new_work)),
    );
    row.insert(
        "expense_purchase_settle_existing".into(),
        serde_json::Value::from(i64::from(flags.purchase_settle_existing)),
    );
    if flags.zero_decide_post_pay {
        row.insert("can_decide".into(), serde_json::Value::from(0));
        row.insert("can_post".into(), serde_json::Value::from(0));
        row.insert("can_pay".into(), serde_json::Value::from(0));
    }
}

/// Retained `canEditExpense` purchase term: `row field !== 0`
/// (absent/under disabled decoration counts as permitted) AND the
/// caller's retained `mayEditExpense` outcome.
pub fn expense_can_edit(purchase_new_work: Option<i64>, may_edit: bool) -> bool {
    purchase_new_work != Some(0) && may_edit
}

/// Retained `canReviewExpense` purchase term, settle-existing form.
pub fn expense_can_review(purchase_settle_existing: Option<i64>, may_review: bool) -> bool {
    purchase_settle_existing != Some(0) && may_review
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::expense_route::expense_purchase_authority_image;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection as _;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    const NOW: i64 = 1_768_478_400_000;

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor() -> ExpensePurchaseAuthorityActor {
        ExpensePurchaseAuthorityActor {
            user_id: "expense-user".into(),
            assignment_id: "a-expense".into(),
            role: "expense_actor".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
        }
    }

    #[derive(Default)]
    struct StubPorts {
        flush_calls: AtomicUsize,
        init_calls: Arc<Mutex<Vec<String>>>,
        fail_flush: bool,
    }

    impl ExpensePurchasedReadPorts for StubPorts {
        fn flush_deferred_effects<'a>(
            &'a self,
            _c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.flush_calls.fetch_add(1, Ordering::SeqCst);
                if self.fail_flush {
                    Err(wrapper_unavailable().into())
                } else {
                    Ok(())
                }
            })
        }

        fn initialize_legacy_approval<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a ExpensePurchaseAuthorityActor,
            id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.init_calls.lock().unwrap().push(id.to_owned());
                Ok(())
            })
        }
    }

    struct DefaultPorts;

    impl ExpensePurchasedReadPorts for DefaultPorts {}

    struct ValueRun(i32);

    impl ExpensePurchasedReadRun<i32> for ValueRun {
        fn run_expense_read<'a>(
            &'a self,
            _c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, i32, BusinessError> {
            Box::pin(async move { Ok(self.0) })
        }
    }

    struct MutateRun;

    impl ExpensePurchasedReadRun<i32> for MutateRun {
        fn run_expense_read<'a>(
            &'a self,
            c: &'a mut PgConnection,
        ) -> PgWorkFuture<'a, i32, BusinessError> {
            Box::pin(async move {
                sqlx::query("UPDATE assignments SET version=2 WHERE id='a-expense'")
                    .execute(&mut *c)
                    .await?;
                Ok(42)
            })
        }
    }

    #[test]
    fn gate_matrix_matches_retained_check_semantics() {
        // Disabled and shadow admit regardless of the decision.
        for mode in [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
        ] {
            assert!(expense_purchased_history_gate(mode, false, "PACKAGE_REQUIRED").is_ok());
            assert!(expense_purchased_history_gate(mode, true, "PACKAGE_REQUIRED").is_ok());
        }
        // Enforced admits only allowed; denial keeps the catalogue code.
        assert!(
            expense_purchased_history_gate(
                PackageEnforcementMode::Enforced,
                true,
                "PACKAGE_REQUIRED"
            )
            .is_ok()
        );
        let error = expense_purchased_history_gate(
            PackageEnforcementMode::Enforced,
            false,
            "PACKAGE_REQUIRED",
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(
            error.message,
            "This package does not permit the requested work."
        );
    }

    #[test]
    fn presentation_and_legacy_trigger_predicates_match_retained() {
        // Disabled: rows untouched (no decoration).
        assert_eq!(
            expense_presentation_flags(PackageEnforcementMode::Disabled, None),
            None
        );
        let access = ExpensePurchasedAccess {
            new_work: true,
            settle_existing: false,
            history: true,
        };
        assert_eq!(
            expense_presentation_flags(PackageEnforcementMode::Enforced, Some(&access)),
            Some(ExpensePresentationFlags {
                purchase_new_work: true,
                purchase_settle_existing: false,
                zero_decide_post_pay: true,
            })
        );
        let granted = ExpensePurchasedAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        assert_eq!(
            expense_presentation_flags(PackageEnforcementMode::Shadow, Some(&granted)),
            Some(ExpensePresentationFlags {
                purchase_new_work: false,
                purchase_settle_existing: true,
                zero_decide_post_pay: false,
            })
        );

        assert_eq!(
            legacy_init_ids_for_list(&["a".into(), "b".into()]),
            ["a", "b"]
        );
        assert!(!legacy_init_needed_for_get(false));
        assert!(legacy_init_needed_for_get(true));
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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','expense_actor','Expense Actor',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','expense_actor',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-expense','expense-user','company','Expense User','TH','active',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-expense','expense-user','expense_actor','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-exp','p-expense','company','branch-1','dept-a','employee','salaried','active','2020-01-01',NULL,NULL,'Claimant','THB',1,'system',0,0,NULL,NULL);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart','company','Chart','THB','system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct','chart','company','5100','Expense','expense','THB',0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,status,workflow_version,workflow_stage,version,created_by,created_at,updated_at,accounting_json) VALUES \
             ('exp-legacy','company','p-expense','e-exp','branch-1','dept-a','expense-user','Expense User','2026-01-10','Shop','THB',1000,0,'acct','R1','Purpose','expense-user','in_review',1,'department_approval',1,'expense-user',0,0,'{}'),\
             ('exp-modern','company','p-expense','e-exp','branch-1','dept-a','expense-user','Expense User','2026-01-10','Shop','THB',1000,0,'acct','R2','Purpose','expense-user','in_review',2,'department_approval',1,'expense-user',0,0,'{}');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[tokio::test]
    async fn purchased_read_modes_and_legacy_triggers_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            // Disabled: run executes directly; flush port never called
            // (default fail-loud ports prove no gate ran).
            let mut tx = connection.begin().await.unwrap();
            struct TextRun;
            impl ExpensePurchasedReadRun<&'static str> for TextRun {
                fn run_expense_read<'a>(
                    &'a self,
                    _c: &'a mut PgConnection,
                ) -> PgWorkFuture<'a, &'static str, BusinessError> {
                    Box::pin(async move { Ok("read-ok") })
                }
            }
            let result = with_expense_purchased_read_with_mode(
                &mut tx,
                &DefaultPorts,
                &TextRun,
                &actor(),
                now(),
                PackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            assert_eq!(result, "read-ok");
            tx.rollback().await.unwrap();

            // Shadow: purchase admits, authority captured, flush runs,
            // recheck passes.
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts::default();
            let result = with_expense_purchased_read_with_mode(
                &mut tx,
                &ports,
                &ValueRun(42),
                &actor(),
                now(),
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap();
            assert_eq!(result, 42);
            assert_eq!(ports.flush_calls.load(Ordering::SeqCst), 1);
            tx.rollback().await.unwrap();

            // Shadow with authority mutation inside run: recheck
            // catches the changed image (403 EXPENSE_ACCESS_CHANGED).
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts::default();
            let error = business(
                with_expense_purchased_read_with_mode(
                    &mut tx,
                    &ports,
                    &MutateRun,
                    &actor(),
                    now(),
                    PackageEnforcementMode::Shadow,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "EXPENSE_ACCESS_CHANGED");
            tx.rollback().await.unwrap();

            // Enforced happy path: with no catalogue grants the
            // history decision admits (observed catalogue semantics),
            // so the read runs and flushes exactly once. The denied
            // branch is pinned by the pure gate test above.
            let mut tx = connection.begin().await.unwrap();
            let ports = StubPorts::default();
            let result = with_expense_purchased_read_with_mode(
                &mut tx,
                &ports,
                &ValueRun(42),
                &actor(),
                now(),
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap();
            assert_eq!(result, 42);
            assert_eq!(ports.flush_calls.load(Ordering::SeqCst), 1);
            tx.rollback().await.unwrap();

            // Legacy triggers over the registered plans.
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                expense_legacy_ids(&mut tx, "company").await.unwrap(),
                ["exp-legacy"]
            );
            assert!(
                expense_is_legacy(&mut tx, "company", "exp-legacy")
                    .await
                    .unwrap()
            );
            assert!(
                !expense_is_legacy(&mut tx, "company", "exp-modern")
                    .await
                    .unwrap()
            );
            assert!(
                !expense_is_legacy(&mut tx, "other-company", "exp-legacy")
                    .await
                    .unwrap()
            );

            let ports = StubPorts::default();
            initialize_legacy_approvals_for_list(&mut tx, &ports, &actor(), "company")
                .await
                .unwrap();
            assert_eq!(ports.init_calls.lock().unwrap().as_slice(), ["exp-legacy"]);
            initialize_legacy_approval_for_get(&mut tx, &ports, &actor(), "company", "exp-modern")
                .await
                .unwrap();
            assert_eq!(ports.init_calls.lock().unwrap().as_slice(), ["exp-legacy"]);
            initialize_legacy_approval_for_get(&mut tx, &ports, &actor(), "company", "exp-legacy")
                .await
                .unwrap();
            assert_eq!(
                ports.init_calls.lock().unwrap().as_slice(),
                ["exp-legacy", "exp-legacy"]
            );

            // Unbound legacy-init port fails loud when a trigger fires.
            let error = business(
                initialize_legacy_approval_for_get(
                    &mut tx,
                    &DefaultPorts,
                    &actor(),
                    "company",
                    "exp-legacy",
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "EXPENSE_PURCHASED_READ_UNAVAILABLE");

            // Sanity: authority image helper agrees the seeded actor resolves.
            assert!(
                expense_purchase_authority_image(&mut tx, &actor())
                    .await
                    .unwrap()
                    .is_some()
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }
    fn work_row() -> ExpenseWorkRow {
        ExpenseWorkRow {
            id: "exp-1".into(),
            legal_name: "Expense User".into(),
            merchant: None,
            currency: Some("THB".into()),
            amount_minor: Some(1000),
            tax_minor: 0,
            outstanding_minor: Some(1000),
            status: "in_review".into(),
            workflow_version: 2,
            workflow_stage: Some("gl_posting".into()),
            created_by: "creator".into(),
            prepared_by: None,
            claimant_user_id: Some("expense-user".into()),
            approved_by: None,
            cancelled_at: None,
            current_approver_id: None,
            can_decide: 1,
            can_post: 1,
            can_pay: 1,
            approval_blocked_reason: None,
            expense_purchase_new_work: None,
            expense_purchase_settle_existing: None,
            updated_at: NOW,
        }
    }

    #[test]
    fn decoration_matrix_matches_retained_presentation() {
        // Disabled: passthrough, byte-unchanged.
        let mut row = work_row();
        decorate_expense_work_row(&mut row, None);
        assert_eq!(row, work_row());

        // Granted: markers stamped, decide/post/pay preserved.
        let mut row = work_row();
        decorate_expense_work_row(
            &mut row,
            expense_presentation_flags(
                PackageEnforcementMode::Enforced,
                Some(&ExpensePurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                }),
            ),
        );
        assert_eq!(row.expense_purchase_new_work, Some(1));
        assert_eq!(row.expense_purchase_settle_existing, Some(1));
        assert_eq!((row.can_decide, row.can_post, row.can_pay), (1, 1, 1));

        // Settle denied: markers stamped, decide/post/pay zeroed.
        let mut row = work_row();
        decorate_expense_work_rows(
            std::slice::from_mut(&mut row),
            expense_presentation_flags(
                PackageEnforcementMode::Enforced,
                Some(&ExpensePurchasedAccess {
                    new_work: true,
                    settle_existing: false,
                    history: true,
                }),
            ),
        );
        assert_eq!(row.expense_purchase_new_work, Some(1));
        assert_eq!(row.expense_purchase_settle_existing, Some(0));
        assert_eq!((row.can_decide, row.can_post, row.can_pay), (0, 0, 0));

        // Generic map row: disabled adds nothing; settle denial
        // stamps markers and zeroes existing can_* fields only.
        let mut map = serde_json::Map::new();
        map.insert("can_decide".into(), serde_json::json!(1));
        decorate_expense_row_map(&mut map, None);
        assert_eq!(map.len(), 1);
        decorate_expense_row_map(
            &mut map,
            expense_presentation_flags(
                PackageEnforcementMode::Shadow,
                Some(&ExpensePurchasedAccess {
                    new_work: false,
                    settle_existing: false,
                    history: true,
                }),
            ),
        );
        assert_eq!(map["expense_purchase_new_work"], serde_json::json!(0));
        assert_eq!(
            map["expense_purchase_settle_existing"],
            serde_json::json!(0)
        );
        assert_eq!(map["can_decide"], serde_json::json!(0));
        assert_eq!(map["can_post"], serde_json::json!(0));
        assert_eq!(map["can_pay"], serde_json::json!(0));

        // Purchase terms: absent (disabled) permits, explicit 0 denies.
        assert!(expense_can_edit(None, true));
        assert!(expense_can_edit(Some(1), true));
        assert!(!expense_can_edit(Some(0), true));
        assert!(!expense_can_edit(Some(1), false));
        assert!(expense_can_review(None, true));
        assert!(!expense_can_review(Some(0), true));
        assert!(expense_can_review(Some(1), true));
    }

    #[tokio::test]
    async fn decoration_after_wrapper_run_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();

            // Shadow wrapper run returns the row; decoration with the
            // shadow flags (all granted) stamps purchase markers and
            // preserves decide/post/pay.
            struct OneRow;
            impl ExpensePurchasedReadRun<Vec<ExpenseWorkRow>> for OneRow {
                fn run_expense_read<'a>(
                    &'a self,
                    _c: &'a mut PgConnection,
                ) -> PgWorkFuture<'a, Vec<ExpenseWorkRow>, BusinessError> {
                    Box::pin(async move { Ok(vec![work_row()]) })
                }
            }
            let ports = StubPorts::default();
            let mut rows = with_expense_purchased_read_with_mode(
                &mut tx,
                &ports,
                &OneRow,
                &actor(),
                now(),
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap();
            let flags = expense_presentation_flags(
                PackageEnforcementMode::Shadow,
                Some(&ExpensePurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                }),
            );
            decorate_expense_work_rows(&mut rows, flags);
            assert_eq!(rows[0].expense_purchase_new_work, Some(1));
            assert_eq!(rows[0].expense_purchase_settle_existing, Some(1));
            assert_eq!(rows[0].can_decide, 1);

            // Disabled mode: decoration is a passthrough even though
            // the wrapper ran (flags None).
            let mut rows = with_expense_purchased_read_with_mode(
                &mut tx,
                &ports,
                &OneRow,
                &actor(),
                now(),
                PackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            decorate_expense_work_rows(
                &mut rows,
                expense_presentation_flags(PackageEnforcementMode::Disabled, None),
            );
            assert_eq!(rows[0], work_row());
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
