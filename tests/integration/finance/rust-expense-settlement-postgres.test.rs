//! Finance expense settlement on migrated PostgreSQL: the post,
//! confirm and reverse fns take the money snapshot fences on the
//! caller's serializable unit themselves, so settlement succeeds
//! without any caller-side `lock_money_snapshot_sources` (N392: every
//! live confirm failed 503 unfenced). The control arm keeps the
//! established held=false denial; after each settlement fn the same
//! transaction proves held=true by quoting a fresh snapshot.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_finance_server::public::expense_settlement::{
    ConfirmExpensePaymentRequest, PostExpensePayableRequest, ReverseExpensePostingRequest,
    confirm_expense_payment, post_expense_payable, reverse_expense_posting,
};
use erpx_finance_server::public::money_snapshot::{MoneySnapshotInput, prepare_money_snapshot};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use sqlx::PgConnection;

const NOW: i64 = 1_800_000_000_000;

struct TestClock;
impl Clock for TestClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(NOW)
    }
}

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1);\
         INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) \
         VALUES('company','THB',2,'fixture',0);\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at) \
         VALUES('thb-rate','company','THB','2026-01-01',35,'fixture',10);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) \
         VALUES('chart','company','Primary','USD','user',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) \
         VALUES('period','company','January','2026-01-01','2026-01-31',0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) \
         VALUES('cash','company','chart','100','Cash','asset',0,0),\
         ('payable','company','chart','200','Payable','liability',0,0),\
         ('category','company','chart','300','Category','expense',0,0),\
         ('tax','company','chart','310','Input tax','asset',0,0);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) \
         VALUES('company','chart','THB','cash','payable','category','cash','cash','category','tax','tax','cash');\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) \
         VALUES('supplier-1','company','supplier','SUP-1','Supplier One','THB',0,0);\
         INSERT INTO finance_expenses(id,company_id,request_kind,payee_party_id,created_by,created_at,updated_at) \
         VALUES('expense-1','company','payment','supplier-1','user',0,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn serial(c: &mut PgConnection) {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(c)
        .await
        .unwrap();
}

fn probe(source_id: &str) -> MoneySnapshotInput {
    MoneySnapshotInput {
        source_type: "expense_settlement_probe".into(),
        source_id: source_id.into(),
        amount_kind: "probe".into(),
        transaction_date: "2026-01-20".into(),
        currency: "THB".into(),
        currency_scale: Some(2),
        amount_units: 1,
    }
}

/// `unit()` inside `prepare_money_snapshot` refuses an unfenced unit
/// with `MONEY_SNAPSHOT_LOCKS_REQUIRED`; quoting here proves the
/// settlement fn took the fences on this transaction (held=true).
async fn assert_money_held(tx: &mut PgConnection, source_id: &str) {
    prepare_money_snapshot(tx, &company(), probe(source_id), &TestClock)
        .await
        .unwrap();
}

async fn snapshot_amount(
    pool: &DatabasePool,
    source_type: &str,
    source_id: &str,
    kind: &str,
) -> String {
    sqlx::query_scalar(
        "SELECT amount_units::text FROM money_transaction_snapshots \
         WHERE company_id='company' AND source_type=$1 AND source_id=$2 AND amount_kind=$3",
    )
    .bind(source_type)
    .bind(source_id)
    .bind(kind)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn expense_post_confirm_reverse_take_money_fences_without_caller_lock() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping expense_settlement_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;

        // Control: a serializable unit without the fences is refused.
        let mut unfenced = pool.raw().begin().await.unwrap();
        serial(&mut unfenced).await;
        match prepare_money_snapshot(&mut unfenced, &company(), probe("control"), &TestClock).await
        {
            Err(PgTransactionError::Persistence(error)) => {
                assert_eq!(error.code, "MONEY_SNAPSHOT_LOCKS_REQUIRED")
            }
            _ => panic!("unfenced unit must be refused"),
        }
        unfenced.rollback().await.unwrap();

        // Post: no caller lock; the fn fences its two snapshots.
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let (journal_id, invoice_id) = post_expense_payable(
            &mut tx,
            &PostExpensePayableRequest {
                company_id: "company",
                holding_id: "holding",
                actor_user_id: "user",
                assignment_id: "assignment",
                expense_id: "expense-1",
                period_id: "period",
                entry_date: "2026-01-15",
                currency: "THB",
                net_minor: 10_000,
                tax_minor: 0,
                total_minor: 10_000,
                category_account_id: "category",
                person_id: "person-1",
                claimant_name: "Claimant One",
                merchant: "Merchant",
                prepared_by: "user",
                approved_by: None,
                command_id: "expense-post-cmd",
                now: NOW,
            },
        )
        .await
        .unwrap();
        assert_money_held(&mut tx, "after-post").await;
        tx.commit().await.unwrap();
        assert_eq!(
            snapshot_amount(&pool, "finance_journal", &journal_id, "debit_total").await,
            "10000"
        );
        assert_eq!(
            snapshot_amount(&pool, "finance_invoice", &invoice_id, "total").await,
            "10000"
        );

        // Confirm: the live N392 path, again with no caller lock.
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let (payment_id, outstanding) = confirm_expense_payment(
            &mut tx,
            &ConfirmExpensePaymentRequest {
                company_id: "company",
                holding_id: "holding",
                actor_user_id: "user",
                assignment_id: "assignment",
                expense_id: "expense-1",
                invoice_id: &invoice_id,
                payment_date: "2026-01-20",
                amount_minor: 4_000,
                reference: "ref-1",
                command_id: "expense-confirm-cmd",
                now: NOW,
            },
        )
        .await
        .unwrap();
        assert_eq!(payment_id, "payment-expense-confirm-cmd");
        assert_eq!(outstanding, 6_000);
        assert_money_held(&mut tx, "after-confirm").await;
        tx.commit().await.unwrap();
        assert_eq!(
            snapshot_amount(&pool, "finance_payment", &payment_id, "settled").await,
            "4000"
        );
        let invoice_outstanding: i64 =
            sqlx::query_scalar("SELECT outstanding_minor FROM finance_invoices WHERE id=$1")
                .bind(&invoice_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(invoice_outstanding, 6_000);

        // Reverse: captured-original money on the fenced unit.
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let reversal_id = reverse_expense_posting(
            &mut tx,
            &ReverseExpensePostingRequest {
                company_id: "company",
                expense_id: "expense-1",
                invoice_id: &invoice_id,
                journal_id: &journal_id,
                period_id: "period",
                entry_date: "2026-01-25",
                total_minor: 10_000,
                reason: "Correction",
                command_id: "expense-reverse-cmd",
                actor_id: "user",
                now: NOW,
            },
        )
        .await
        .unwrap();
        assert_eq!(reversal_id, "expense-reversal-expense-reverse-cmd");
        assert_money_held(&mut tx, "after-reverse").await;
        tx.commit().await.unwrap();
        assert_eq!(
            snapshot_amount(&pool, "finance_journal", &reversal_id, "debit_total").await,
            "-10000"
        );
        let original: String = sqlx::query_scalar(
            "SELECT original_source_id FROM money_transaction_snapshots \
             WHERE company_id='company' AND source_type='finance_journal' AND source_id=$1",
        )
        .bind(&reversal_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(original, journal_id);
        let (journal_status, invoice_status): (String, String) = sqlx::query_as(
            "SELECT (SELECT status FROM finance_journals WHERE id=$1),\
             (SELECT status FROM finance_invoices WHERE id=$2)",
        )
        .bind(&journal_id)
        .bind(&invoice_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journal_status, "reversed");
        assert_eq!(invoice_status, "voided");
    })
    .await;
}

async fn ledger_counts(pool: &DatabasePool) -> (i64, i64, i64, i64) {
    let journals: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_journals")
        .fetch_one(pool.raw())
        .await
        .unwrap();
    let invoices: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_invoices")
        .fetch_one(pool.raw())
        .await
        .unwrap();
    let payments: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_payments")
        .fetch_one(pool.raw())
        .await
        .unwrap();
    let snapshots: i64 =
        sqlx::query_scalar("SELECT count(*) FROM money_transaction_snapshots")
            .fetch_one(pool.raw())
            .await
            .unwrap();
    (journals, invoices, payments, snapshots)
}

async fn ledger_counts_tx(connection: &mut PgConnection) -> (i64, i64, i64, i64) {
    let journals: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_journals")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let invoices: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_invoices")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let payments: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_payments")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let snapshots: i64 =
        sqlx::query_scalar("SELECT count(*) FROM money_transaction_snapshots")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
    (journals, invoices, payments, snapshots)
}

async fn ledger_state_tx(
    connection: &mut PgConnection,
    journal_id: &str,
    invoice_id: &str,
) -> (String, String, i64) {
    sqlx::query_as(
        "SELECT (SELECT status FROM finance_journals WHERE id=$1),\
         (SELECT status FROM finance_invoices WHERE id=$2),\
         (SELECT outstanding_minor::bigint FROM finance_invoices WHERE id=$2)",
    )
    .bind(journal_id)
    .bind(invoice_id)
    .fetch_one(&mut *connection)
    .await
    .unwrap()
}

async fn savepoint(connection: &mut PgConnection, name: &str) {
    let sql = format!("SAVEPOINT {name}");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .unwrap();
}

async fn rollback_savepoint(connection: &mut PgConnection, name: &str) {
    let sql = format!("ROLLBACK TO SAVEPOINT {name}");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .unwrap();
    let sql = format!("RELEASE SAVEPOINT {name}");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .unwrap();
}

fn assert_denied<T>(result: Result<T, BusinessError>, code: &str) {
    match result {
        Ok(_) => panic!("canceled expense must not settle"),
        Err(error) => {
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, code);
        }
    }
}

#[tokio::test]
async fn canceled_expense_settlement_keeps_ledger_totals() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping expense_settlement_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let (journal_id, invoice_id) = post_expense_payable(
            &mut tx,
            &PostExpensePayableRequest {
                company_id: "company",
                holding_id: "holding",
                actor_user_id: "user",
                assignment_id: "assignment",
                expense_id: "expense-1",
                period_id: "period",
                entry_date: "2026-01-15",
                currency: "THB",
                net_minor: 10_000,
                tax_minor: 0,
                total_minor: 10_000,
                category_account_id: "category",
                person_id: "person-1",
                claimant_name: "Claimant One",
                merchant: "Merchant",
                prepared_by: "user",
                approved_by: None,
                command_id: "expense-post-cmd",
                now: NOW,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let (payment_id, outstanding) = confirm_expense_payment(
            &mut tx,
            &ConfirmExpensePaymentRequest {
                company_id: "company",
                holding_id: "holding",
                actor_user_id: "user",
                assignment_id: "assignment",
                expense_id: "expense-1",
                invoice_id: &invoice_id,
                payment_date: "2026-01-20",
                amount_minor: 4_000,
                reference: "ref-1",
                command_id: "expense-confirm-cmd",
                now: NOW,
            },
        )
        .await
        .unwrap();
        assert_eq!(payment_id, "payment-expense-confirm-cmd");
        assert_eq!(outstanding, 6_000);
        tx.commit().await.unwrap();
        let baseline = ledger_counts(&pool).await;
        assert_eq!(baseline, (2, 1, 1, 4));
        sqlx::query(
            "UPDATE finance_expenses \
             SET status='rejected',workflow_stage='cancelled',cancelled_at=1 \
             WHERE id='expense-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        let state = ledger_state_tx(&mut tx, &journal_id, &invoice_id).await;
        assert_eq!(state.2, 6_000);
        savepoint(&mut tx, "cancelled_post").await;
        assert_denied(
            post_expense_payable(
                &mut tx,
                &PostExpensePayableRequest {
                    company_id: "company",
                    holding_id: "holding",
                    actor_user_id: "user",
                    assignment_id: "assignment",
                    expense_id: "expense-1",
                    period_id: "period",
                    entry_date: "2026-01-15",
                    currency: "THB",
                    net_minor: 10_000,
                    tax_minor: 0,
                    total_minor: 10_000,
                    category_account_id: "category",
                    person_id: "person-1",
                    claimant_name: "Claimant One",
                    merchant: "Merchant",
                    prepared_by: "user",
                    approved_by: None,
                    command_id: "expense-cancelled-post-cmd",
                    now: NOW,
                },
            )
            .await,
            "EXPENSE_CHANGED",
        );
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        assert_eq!(
            ledger_state_tx(&mut tx, &journal_id, &invoice_id).await,
            state
        );
        rollback_savepoint(&mut tx, "cancelled_post").await;
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        savepoint(&mut tx, "cancelled_confirm").await;
        assert_denied(
            confirm_expense_payment(
                &mut tx,
                &ConfirmExpensePaymentRequest {
                    company_id: "company",
                    holding_id: "holding",
                    actor_user_id: "user",
                    assignment_id: "assignment",
                    expense_id: "expense-1",
                    invoice_id: &invoice_id,
                    payment_date: "2026-01-20",
                    amount_minor: 1_000,
                    reference: "ref-cancelled",
                    command_id: "expense-cancelled-confirm-cmd",
                    now: NOW,
                },
            )
            .await,
            "EXPENSE_PAYMENT_CHANGED",
        );
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        assert_eq!(
            ledger_state_tx(&mut tx, &journal_id, &invoice_id).await,
            state
        );
        rollback_savepoint(&mut tx, "cancelled_confirm").await;
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        savepoint(&mut tx, "cancelled_reverse").await;
        assert_denied(
            reverse_expense_posting(
                &mut tx,
                &ReverseExpensePostingRequest {
                    company_id: "company",
                    expense_id: "expense-1",
                    invoice_id: &invoice_id,
                    journal_id: &journal_id,
                    period_id: "period",
                    entry_date: "2026-01-25",
                    total_minor: 10_000,
                    reason: "Correction",
                    command_id: "expense-cancelled-reverse-cmd",
                    actor_id: "user",
                    now: NOW,
                },
            )
            .await,
            "EXPENSE_CHANGED",
        );
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        assert_eq!(
            ledger_state_tx(&mut tx, &journal_id, &invoice_id).await,
            state
        );
        rollback_savepoint(&mut tx, "cancelled_reverse").await;
        assert_eq!(ledger_counts_tx(&mut tx).await, baseline);
        tx.rollback().await.unwrap();
        assert_eq!(ledger_counts(&pool).await, baseline);
        let after: (String, String, i64) = sqlx::query_as(
            "SELECT (SELECT status FROM finance_journals WHERE id=$1),\
             (SELECT status FROM finance_invoices WHERE id=$2),\
             (SELECT outstanding_minor::bigint FROM finance_invoices WHERE id=$2)",
        )
        .bind(&journal_id)
        .bind(&invoice_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(after, state);
    })
    .await;
}
