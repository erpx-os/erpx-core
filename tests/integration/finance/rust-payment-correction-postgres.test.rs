//! Native Finance payment allocation and independent reversal over leased
//! PostgreSQL. The composition receipt/IAM/HTTP ingress is a separate gate.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use erpx_finance_server::public::payment_correction::*;
use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
use facts::{account, setup};

fn actor(user: &str) -> erpx_finance_server::public::FinanceActor {
    erpx_finance_server::public::FinanceActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        assignment_id: AssignmentId::new("assignment-a").unwrap(),
    }
}

async fn seed(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    seed_inner(pool, true).await;
}

async fn seed_inner(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    pay_lines: bool,
) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart','company','Primary','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('ap','company','chart','2100','Trade payables','liability','THB',1,'payable','active',1,0,0),\
         ('ar','company','chart','1200','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('income','company','chart','4000','Income','revenue','THB',0,'none','active',1,0,0),\
         ('bank','company','chart','1000','Bank','asset','THB',0,'bank','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('supplier','company','supplier','SUP-1','Synthetic Supplier','THB','active',1,0,0),\
         ('customer','company','customer','CUS-1','Synthetic Customer','THB','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at)VALUES\
         ('period','company','January','2026-01-01','2026-01-31','open',0),\
         ('closed','company','December','2025-12-01','2025-12-31','closed',0)\
         ON CONFLICT (id) DO UPDATE SET state=EXCLUDED.state;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at)VALUES\
         ('journal-invoice','company','chart','period','J-INV','2026-01-01','THB',1000000,'supplier_bill','bill-open','Invoice','posted','fixture-a','fixture-a',0,0,0),\
         ('journal-alloc','company','chart','period','J-ALLOC','2026-01-10','THB',1000000,'payment','pay-alloc','Payment','posted','fixture-a','fixture-a',0,0,0),\
         ('journal-pay','company','chart','period','J-PAY','2026-01-10','THB',1000000,'payment','pay-settled','Payment','posted','fixture-a','fixture-a',0,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES\
         ('jl-inv-1','journal-invoice','bank','Invoice',1000,0,1000,0,'{}',1),\
         ('jl-inv-2','journal-invoice','ap','Invoice',0,1000,0,1000,'{}',2),\
         ('jl-alloc-1','journal-alloc','ap','Payment',1000,0,1000,0,'{}',1),\
         ('jl-alloc-2','journal-alloc','bank','Payment',0,1000,0,1000,'{}',2)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,debit_account_id,credit_account_id,fx_rate_micros,journal_id,status,version,created_by,created_at,updated_at,source_type)VALUES\
         ('bill-open','company','supplier','payable','BILL-1','2026-01-02','2026-01-31','THB',1000,0,1000,1000,1000,1000,'bank','ap',1000000,'journal-invoice','posted',1,'fixture-a',0,0,'supplier_bill'),\
         ('bill-settled','company','supplier','payable','BILL-2','2026-01-02','2026-01-31','THB',1000,0,1000,0,1000,0,'bank','ap',1000000,'journal-invoice','paid',1,'fixture-a',0,0,'supplier_bill')\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,version,created_by,approved_by,released_by,created_at,updated_at)VALUES\
         ('pay-alloc','company','supplier','payment','PAY-A','2026-01-10','THB',1000,1000,'bank','settled','journal-alloc',1,'fixture-a','fixture-b','fixture-c',0,0),\
         ('pay-settled','company','supplier','payment','PAY-S','2026-01-10','THB',1000,0,'bank','settled','journal-pay',1,'fixture-a','fixture-b','fixture-c',0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,base_invoice_minor,base_payment_minor,created_by,created_at)VALUES\
         ('allocation-settled','company','pay-settled','bill-settled',1000,1000,1000,'fixture-c',0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at)VALUES\
         ('statement-pay','company','bank','ST-P','2026-01-10',0,1000,'imported','hash-st-p',1,'fixture-a',0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version)VALUES\
         ('bankrow-pay','statement-pay','company','2026-01-10','EXT-P','Settlement',1000,'THB','matched','payment','pay-settled',1)\
         ON CONFLICT (id) DO UPDATE SET match_status='matched',matched_type='payment',matched_id='pay-settled',version=1;",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    if pay_lines {
        sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,\
             debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)\
             VALUES('jl-pay-1','journal-pay','ap','Payment',1000,0,1000,0,'{}',1),\
             ('jl-pay-2','journal-pay','bank','Payment',0,1000,0,1000,'{}',2)\
             ON CONFLICT DO NOTHING",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn allocation_updates_payment_and_invoice_with_guards() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let result = allocate_payment(
            &mut tx,
            &actor("fixture-b"),
            "pay-alloc",
            &PaymentAllocationInput {
                invoice_id: "bill-open".into(),
                amount: "6.00".into(),
                expected_version: 1,
            },
            "alloc-key",
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(result["allocated"], "6.00");
        assert_eq!(result["paymentVersion"], 2);
        assert_eq!(result["invoiceVersion"], 2);
        let paid: i64 = sqlx::query_scalar(
            "SELECT outstanding_minor FROM finance_payments WHERE id='pay-alloc'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let open: i64 = sqlx::query_scalar(
            "SELECT outstanding_minor FROM finance_invoices WHERE id='bill-open'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let allocated: i64 = sqlx::query_scalar(
            "SELECT amount_minor FROM finance_allocations WHERE id='allocation-alloc-key'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((paid, open, allocated), (400, 400, 600));
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn reversal_restores_invoice_posts_balanced_journal_and_unmatches_bank() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let result = reverse_payment(
            &mut tx,
            &actor("fixture-b"),
            "pay-settled",
            &PaymentReversalInput {
                expected_version: 1,
                period_id: "period".into(),
                entry_date: "2026-01-15".into(),
                reason: "Independent correction after bank review".into(),
            },
            "reverse-key",
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(result["status"], "voided");
        assert_eq!(result["version"], 2);
        assert_eq!(result["restoredAllocations"], 1);
        let payment: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM finance_payments WHERE id='pay-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(payment, ("voided".into(), 2));
        let invoice: (i64, String) = sqlx::query_as(
            "SELECT outstanding_minor,status FROM finance_invoices WHERE id='bill-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(invoice, (1000, "posted".into()));
        let original: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(original, "reversed");
        let lines: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT debit_minor,credit_minor FROM finance_journal_lines \
             WHERE journal_id='payment-reversal-reverse-key' ORDER BY ordinal",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(lines, vec![(0, 1000), (1000, 0)]);
        let bank: String = sqlx::query_scalar(
            "SELECT match_status FROM finance_bank_transactions WHERE id='bankrow-pay'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(bank, "unmatched");
        let correction: String = sqlx::query_scalar(
            "SELECT reversal_journal_id FROM finance_payment_reversals WHERE payment_id='pay-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(correction, "payment-reversal-reverse-key");
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn reversal_rejects_creator_closed_period_and_stale_version() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        for (actor_id, period, version, code) in [
            ("fixture-a", "period", 1, "INDEPENDENT_CORRECTION_REQUIRED"),
            ("fixture-b", "closed", 1, "REVERSAL_PERIOD_CLOSED"),
            ("fixture-b", "period", 2, "PAYMENT_SOURCE_CHANGED"),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            match reverse_payment(
                &mut tx,
                &actor(actor_id),
                "pay-settled",
                &PaymentReversalInput {
                    expected_version: version,
                    period_id: period.into(),
                    entry_date: "2026-01-15".into(),
                    reason: "Independent correction after bank review".into(),
                },
                &format!("reverse-deny-{version}-{period}"),
                1_700_000_000_000,
            )
            .await
            {
                Err(
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e),
                ) => {
                    assert_eq!(e.code, code)
                }
                Err(other) => panic!("expected business denial {code}, got {other:?}"),
                Ok(_) => panic!("expected business denial {code}, got success"),
            }
            tx.rollback().await.unwrap();
        }
    })
    .await;
}

#[tokio::test]
async fn cross_company_same_ids_are_denied_without_mutation() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let mut foreign = actor("fixture-b");
        foreign.company_id = CompanyId::new("foreign").unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        match allocate_payment(
            &mut tx,
            &foreign,
            "pay-alloc",
            &PaymentAllocationInput {
                invoice_id: "bill-open".into(),
                amount: "6.00".into(),
                expected_version: 1,
            },
            "alloc-cross-company",
            1_700_000_000_000,
        )
        .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) => {
                assert_eq!(e.code, "PAYMENT_ALLOCATION_INVALID")
            }
            Err(other) => panic!("expected business denial PAYMENT_ALLOCATION_INVALID, got {other:?}"),
            Ok(_) => panic!("expected business denial PAYMENT_ALLOCATION_INVALID, got success"),
        }
        match reverse_payment(
            &mut tx,
            &foreign,
            "pay-settled",
            &PaymentReversalInput {
                expected_version: 1,
                period_id: "period".into(),
                entry_date: "2026-01-15".into(),
                reason: "Independent correction after bank review".into(),
            },
            "reverse-cross-company",
            1_700_000_000_000,
        )
        .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) => {
                assert_eq!(e.code, "POSTED_PAYMENT_NOT_FOUND")
            }
            Err(other) => panic!("expected business denial POSTED_PAYMENT_NOT_FOUND, got {other:?}"),
            Ok(_) => panic!("expected business denial POSTED_PAYMENT_NOT_FOUND, got success"),
        }
        let pay_alloc: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_payments WHERE id='pay-alloc'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(pay_alloc, (1000, "settled".into(), 1));
        let bill_open: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_invoices WHERE id='bill-open'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(bill_open, (1000, "posted".into(), 1));
        let allocations: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_allocations WHERE id='allocation-alloc-cross-company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(allocations, 0);
        let pay_settled: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_payments WHERE id='pay-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(pay_settled, (0, "settled".into(), 1));
        let bill_settled: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_invoices WHERE id='bill-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(bill_settled, (0, "paid".into(), 1));
        let journal: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(journal, "posted");
        let bank: String = sqlx::query_scalar(
            "SELECT match_status FROM finance_bank_transactions WHERE id='bankrow-pay'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(bank, "matched");
        let reversals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_payment_reversals WHERE payment_id='pay-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(reversals, 0);
        let reversal_journals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_journals WHERE id='payment-reversal-reverse-cross-company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(reversal_journals, 0);
        tx.rollback().await.unwrap();
    })
    .await;
}

fn err_code(
    result: Result<
        serde_json::Value,
        erpx_platform_runtime_server::public::postgres::PgTransactionError<
            erpx_platform_shared_server::public::BusinessError,
        >,
    >,
) -> &'static str {
    match result {
        Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) => {
            e.code
        }
        Err(other) => panic!("expected business denial, got {other:?}"),
        Ok(_) => panic!("expected business denial, got success"),
    }
}

async fn begin(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
) -> sqlx::Transaction<'_, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

fn reversal_input(version: i64) -> PaymentReversalInput {
    PaymentReversalInput {
        expected_version: version,
        period_id: "period".into(),
        entry_date: "2026-01-15".into(),
        reason: "Independent correction after bank review".into(),
    }
}

async fn allow_duplicates(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    sqlx::query(
        "DO $$ DECLARE c text; BEGIN SELECT conname INTO c FROM pg_constraint \
         WHERE conrelid='finance_allocations'::regclass AND contype='u' \
         AND pg_get_constraintdef(oid) LIKE '%(payment_id, invoice_id)%'; \
         IF c IS NOT NULL THEN EXECUTE format('ALTER TABLE finance_allocations \
         DROP CONSTRAINT %I', c); END IF; END $$",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_split(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    first: i64,
    second: i64,
) {
    sqlx::query(
        "UPDATE finance_allocations SET amount_minor=$1,base_invoice_minor=$1,\
         base_payment_minor=$1 WHERE id='allocation-settled'",
    )
    .bind(first)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,\
         amount_minor,base_invoice_minor,base_payment_minor,created_by,created_at)\
         VALUES('allocation-dup','company','pay-settled','bill-settled',$1,$1,$1,\
         'fixture-c',0)",
    )
    .bind(second)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn duplicate_allocations_restore_cumulatively_to_invoice_total() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        allow_duplicates(pool).await;
        seed_split(pool, 400, 600).await;
        let mut tx = begin(pool).await;
        let result = reverse_payment(
            &mut tx,
            &actor("fixture-b"),
            "pay-settled",
            &reversal_input(1),
            "dup-key",
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(result["restoredAllocations"], 2);
        let invoice: (i64, String) = sqlx::query_as(
            "SELECT outstanding_minor,status FROM finance_invoices WHERE id='bill-settled'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(invoice, (1000, "posted".into()));
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn duplicate_allocations_beyond_invoice_total_fail_closed() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        allow_duplicates(pool).await;
        seed_split(pool, 700, 700).await;
        let mut tx = begin(pool).await;
        let code = err_code(
            reverse_payment(
                &mut tx,
                &actor("fixture-b"),
                "pay-settled",
                &reversal_input(1),
                "dup-over-key",
                1_700_000_000_000,
            )
            .await,
        );
        assert_eq!(code, "INVOICE_BALANCE_CONFLICT");
        tx.rollback().await.unwrap();
        let payment: (String, i64) =
            sqlx::query_as("SELECT status,version FROM finance_payments WHERE id='pay-settled'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(payment, ("settled".into(), 1));
        let invoice: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_invoices \
             WHERE id='bill-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(invoice, (0, "paid".into(), 1));
        let journal: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(journal, "posted");
        let reversals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_payment_reversals WHERE payment_id='pay-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(reversals, 0);
    })
    .await;
}

#[tokio::test]
async fn reversal_rejects_invoice_already_over_restored() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::query(
            "UPDATE finance_invoices SET outstanding_minor=500,\
             base_outstanding_minor=500,status='partially_paid' WHERE id='bill-settled'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut tx = begin(pool).await;
        let code = err_code(
            reverse_payment(
                &mut tx,
                &actor("fixture-b"),
                "pay-settled",
                &reversal_input(1),
                "over-key",
                1_700_000_000_000,
            )
            .await,
        );
        assert_eq!(code, "INVOICE_BALANCE_CONFLICT");
        tx.rollback().await.unwrap();
        let outstanding: i64 = sqlx::query_scalar(
            "SELECT outstanding_minor FROM finance_invoices WHERE id='bill-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outstanding, 500);
        let journal: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(journal, "posted");
    })
    .await;
}

async fn seed_fx(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    posted: bool,
) {
    let posted_by: Option<&str> = if posted { Some("fixture-a") } else { None };
    let posted_at: Option<i64> = if posted { Some(0) } else { None };
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,\
         entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,\
         posted_by,posted_at,created_at,updated_at) \
         VALUES('journal-fx-pay','company','chart','period','J-FX-PAY','2026-01-10','THB',\
         1000000,'payment','pay-settled','FX',$1,'fixture-a',$2,$3,0,0)",
    )
    .bind(if posted { "posted" } else { "draft" })
    .bind(posted_by)
    .bind(posted_at)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,\
         debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)\
         VALUES('jl-fx-1','journal-fx-pay','ap','FX',1000,0,1000,0,'{}',1),\
         ('jl-fx-2','journal-fx-pay','bank','FX',0,1000,0,1000,'{}',2) \
         ON CONFLICT DO NOTHING",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE finance_payments SET fx_journal_id='journal-fx-pay' WHERE id='pay-settled'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn reversal_with_fx_journal_reverses_both_journals() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        seed_fx(pool, true).await;
        let mut tx = begin(pool).await;
        let result = reverse_payment(
            &mut tx,
            &actor("fixture-b"),
            "pay-settled",
            &reversal_input(1),
            "fx-key",
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(result["fxReversalJournalId"], "payment-fx-reversal-fx-key");
        let fx: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-fx-pay'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(fx, "reversed");
        let lines: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT debit_minor,credit_minor FROM finance_journal_lines \
             WHERE journal_id='payment-fx-reversal-fx-key' ORDER BY ordinal",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(lines, vec![(0, 1000), (1000, 0)]);
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn reversal_rejects_unposted_fx_journal_without_mutation() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        seed_fx(pool, false).await;
        let mut tx = begin(pool).await;
        let code = err_code(
            reverse_payment(
                &mut tx,
                &actor("fixture-b"),
                "pay-settled",
                &reversal_input(1),
                "fx-draft-key",
                1_700_000_000_000,
            )
            .await,
        );
        assert_eq!(code, "PAYMENT_JOURNAL_UNAVAILABLE");
        tx.rollback().await.unwrap();
        let payment: (String, i64) =
            sqlx::query_as("SELECT status,version FROM finance_payments WHERE id='pay-settled'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(payment, ("settled".into(), 1));
        let journal: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(journal, "posted");
        let reversals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_payment_reversals WHERE payment_id='pay-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(reversals, 0);
    })
    .await;
}

#[tokio::test]
async fn reversal_rejects_multiple_bank_matches_without_mutation() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::query(
            "INSERT INTO finance_bank_transactions(id,statement_id,company_id,\
             transaction_date,external_id,description,amount_minor,currency,match_status,\
             matched_type,matched_id,version) \
             VALUES('bankrow-pay2','statement-pay','company','2026-01-10','EXT-P2',\
             'Settlement',1000,'THB','matched','payment','pay-settled',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut tx = begin(pool).await;
        let code = err_code(
            reverse_payment(
                &mut tx,
                &actor("fixture-b"),
                "pay-settled",
                &reversal_input(1),
                "bank-dup-key",
                1_700_000_000_000,
            )
            .await,
        );
        assert_eq!(code, "PAYMENT_BANK_MATCH_CONFLICT");
        tx.rollback().await.unwrap();
        let matched: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_bank_transactions WHERE matched_id='pay-settled' \
             AND match_status='matched'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(matched, 2);
    })
    .await;
}

#[tokio::test]
async fn reversal_rejects_payment_journal_without_lines() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_inner(pool, false).await;
        let mut tx = begin(pool).await;
        let code = err_code(
            reverse_payment(
                &mut tx,
                &actor("fixture-b"),
                "pay-settled",
                &reversal_input(1),
                "lines-key",
                1_700_000_000_000,
            )
            .await,
        );
        assert_eq!(code, "PAYMENT_JOURNAL_UNAVAILABLE");
        tx.rollback().await.unwrap();
        let payment: (String, i64) =
            sqlx::query_as("SELECT status,version FROM finance_payments WHERE id='pay-settled'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(payment, ("settled".into(), 1));
        let journal: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(journal, "posted");
    })
    .await;
}

// ---------------------------------------------------------------------------
// Native supplier payment batches and bank instructions. The owner functions
// are exercised directly; the composition receipt/IAM/purchase/HTTP gates are
// separate and supplied by the lead's mount.
// ---------------------------------------------------------------------------
use erpx_finance_server::public::sales_invoice_create::SalesInvoiceCommandActor;
use erpx_finance_server::public::supplier_batch::{
    NoSupplierBatchNotifications, SupplierBatchCreateInput, SupplierBatchDecisionInput,
    SupplierBatchExportInput, SupplierBatchItemInput, SupplierInstructionConfirmInput,
    SupplierInstructionResultInput, UnmountedSupplierInstructionEvidence,
    confirm_supplier_instruction, create_supplier_batch, decide_supplier_batch,
    export_supplier_batch, record_supplier_instruction_result, recover_supplier_export,
    supplier_export_content,
};

fn batch_actor(user: &str) -> SalesInvoiceCommandActor {
    SalesInvoiceCommandActor {
        user_id: user.into(),
        assignment_id: "assignment-a".into(),
        role: "finance".into(),
        session_id: "session-a".into(),
        revision: 1,
        assignment_version: 1,
        company_id: "company".into(),
        branch_id: None,
        department_id: None,
        scope_kind: "company".into(),
        scope_node_id: "company".into(),
        iam_json: "{}".into(),
    }
}

async fn seed_supplier_batch(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,debit_account_id,credit_account_id,fx_rate_micros,journal_id,status,version,created_by,created_at,updated_at,source_type)VALUES\
         ('supplier-bill-open','company','supplier','payable','SUP-1','2026-01-02','2026-01-31','THB',1000,0,1000,1000,1000,1000,'bank','ap',1000000,'journal-invoice','posted',1,'fixture-a',0,0,'standalone')\
         ON CONFLICT (id) DO UPDATE SET status='posted',outstanding_minor=1000,base_outstanding_minor=1000,version=1;\
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version)VALUES\
         ('bankrow-supplier','statement-pay','company','2026-01-20','EXT-SUP','Supplier settlement',-1000,'THB','unmatched',1)\
         ON CONFLICT (id) DO UPDATE SET match_status='unmatched',version=1;\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note)VALUES\
         ('rate-thb','company','THB','2026-01-01',34.5,'fixture-a',0,'')\
         ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn batch_input() -> SupplierBatchCreateInput {
    SupplierBatchCreateInput {
        bank_account_id: "bank".into(),
        planned_date: "2026-01-15".into(),
        items: vec![SupplierBatchItemInput {
            invoice_id: "supplier-bill-open".into(),
            expected_version: 1,
            amount: "10.00".into(),
            beneficiary_name: "Synthetic Supplier".into(),
            beneficiary_account: "123-456-789".into(),
        }],
    }
}

#[test]
fn supplier_export_csv_quotes_and_neutralizes_formula_cells() {
    let batch =
        serde_json::json!({"planned_date":"2026-01-15","currency":"THB","bank_account_id":"bank"});
    let items = vec![serde_json::json!({
        "id":"supplier-batch-k-0",
        "invoice_number":"=SUM(1)",
        "amount_minor":1000,
        "beneficiary_name":"O'Hara \"Ltd\"",
        "beneficiary_account":"123-456"
    })];
    let csv = supplier_export_content(&batch, &items);
    let mut lines = csv.split("\r\n");
    assert_eq!(
        lines.next().unwrap(),
        "\"instruction_id\",\"invoice\",\"date\",\"currency\",\"amount\",\"company_bank_ledger\",\"beneficiary\",\"beneficiary_account\""
    );
    assert_eq!(
        lines.next().unwrap(),
        "\"supplier-batch-k-0\",\"'=SUM(1)\",\"2026-01-15\",\"THB\",\"10.00\",\"bank\",\"O'Hara \"\"Ltd\"\"\",\"123-456\""
    );
}

#[tokio::test]
async fn supplier_batch_create_approve_export_and_confirm_settle_the_invoice() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        seed_supplier_batch(pool).await;
        let creator = batch_actor("fixture-a");
        let approver = batch_actor("fixture-b");
        let payer = batch_actor("fixture-c");
        let key = erpx_platform_shared_server::public::CommandKey::new("supbatch-1").unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let created = create_supplier_batch(
            &mut tx,
            &creator,
            &key,
            &batch_input(),
            false,
            &mut NoSupplierBatchNotifications,
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(created.id, "supplier-batch-supbatch-1");
        assert_eq!((created.status.as_str(), created.version), ("draft", 1));
        let (version, status): (i64, String) = sqlx::query_as(
            "SELECT version,status FROM finance_invoices WHERE id='supplier-bill-open'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((version, status.as_str()), (2, "posted"));
        tx.commit().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let approved = decide_supplier_batch(
            &mut tx,
            &approver,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-1-approve").unwrap(),
            "supplier-batch-supbatch-1",
            &SupplierBatchDecisionInput { expected_version: 1, reason: "Independent review of source and beneficiary".into() },
            "approve",
            true,
            &mut NoSupplierBatchNotifications,
            1_700_000_001_000,
        )
        .await
        .unwrap();
        assert_eq!((approved.status.as_str(), approved.version), ("approved", 2));
        tx.commit().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let exported = export_supplier_batch(
            &mut tx,
            &payer,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-1-export").unwrap(),
            "supplier-batch-supbatch-1",
            &SupplierBatchExportInput { expected_version: 2 },
            &mut NoSupplierBatchNotifications,
            1_700_000_002_000,
        )
        .await
        .unwrap();
        assert_eq!(exported.rows, 1);
        assert!(exported.confirmation_required);
        assert_eq!(exported.sha256.len(), 64);
        let recovered = recover_supplier_export(&mut tx, "company", "supplier-batch-supbatch-1")
            .await
            .unwrap();
        assert_eq!(recovered.content, exported.content);
        tx.commit().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let confirmed = confirm_supplier_instruction(
            &mut tx,
            &payer,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-1-confirm").unwrap(),
            "supplier-batch-supbatch-1-0",
            &SupplierInstructionConfirmInput {
                expected_version: 2,
                bank_transaction_id: "bankrow-supplier".into(),
                bank_version: 1,
                period_id: "period".into(),
                bank_reference: "BANK-REF-1".into(),
                evidence: "Reviewed exact outgoing bank debit".into(),
                attachment_set_ids: Vec::new(),
            },
            &mut UnmountedSupplierInstructionEvidence,
            &mut NoSupplierBatchNotifications,
            1_700_000_003_000,
        )
        .await
        .unwrap();
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.payment_id, "supplier-payment-supbatch-1-confirm");
        assert_eq!(confirmed.journal_id, "journal-supbatch-1-confirm");
        let invoice: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_invoices WHERE id='supplier-bill-open'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(invoice, (0, "paid".into(), 3));
        let payment: (String, i64, String) = sqlx::query_as(
            "SELECT status,amount_minor,journal_id FROM finance_payments WHERE id='supplier-payment-supbatch-1-confirm'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(payment, ("settled".into(), 1000, "journal-supbatch-1-confirm".into()));
        let bank: (String, String) = sqlx::query_as(
            "SELECT match_status,matched_id FROM finance_bank_transactions WHERE id='bankrow-supplier'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(bank, ("matched".into(), "supplier-payment-supbatch-1-confirm".into()));
        let lines: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT debit_minor,credit_minor FROM finance_journal_lines \
             WHERE journal_id='journal-supbatch-1-confirm' ORDER BY ordinal",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(lines, vec![(1000, 0), (0, 1000)]);
        let money: (String, String) = sqlx::query_as(
            "SELECT amount_units::text,usd_units::text FROM money_transaction_snapshots \
             WHERE source_type='finance_supplier_instruction' AND source_id='supplier-batch-supbatch-1-0'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(money.0, "1000");
        assert!(!money.1.is_empty());
        let operations: Vec<String> = sqlx::query_scalar(
            "SELECT operation FROM command_receipts WHERE record_id LIKE 'supplier-batch-supbatch-1%' ORDER BY operation",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            operations,
            vec![
                "finance.supplier_batch.approve",
                "finance.supplier_batch.confirm",
                "finance.supplier_batch.create",
                "finance.supplier_batch.export",
            ]
        );
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn supplier_batch_replay_is_idempotent_and_independence_guards_hold() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        seed_supplier_batch(pool).await;
        let creator = batch_actor("fixture-a");
        let key = erpx_platform_shared_server::public::CommandKey::new("supbatch-replay").unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let first = create_supplier_batch(
            &mut tx,
            &creator,
            &key,
            &batch_input(),
            false,
            &mut NoSupplierBatchNotifications,
            1_700_000_010_000,
        )
        .await
        .unwrap();
        let second = create_supplier_batch(
            &mut tx,
            &creator,
            &key,
            &batch_input(),
            false,
            &mut NoSupplierBatchNotifications,
            1_700_000_010_000,
        )
        .await
        .unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(second.version, 1);
        let items: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_supplier_instructions WHERE batch_id='supplier-batch-supbatch-replay'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(items, 1);
        // A creator cannot independently approve its own batch.
        let forbidden = decide_supplier_batch(
            &mut tx,
            &creator,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-replay-approve").unwrap(),
            "supplier-batch-supbatch-replay",
            &SupplierBatchDecisionInput { expected_version: 1, reason: "Self approval must fail".into() },
            "approve",
            true,
            &mut NoSupplierBatchNotifications,
            1_700_000_011_000,
        )
        .await;
        assert!(forbidden.is_err());
        // Cancel closes the batch and its reserved instructions.
        let cancelled = decide_supplier_batch(
            &mut tx,
            &creator,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-replay-cancel").unwrap(),
            "supplier-batch-supbatch-replay",
            &SupplierBatchDecisionInput { expected_version: 1, reason: "Cancel before retry".into() },
            "cancel",
            false,
            &mut NoSupplierBatchNotifications,
            1_700_000_012_000,
        )
        .await
        .unwrap();
        assert_eq!(cancelled.status, "cancelled");
        let status: String = sqlx::query_scalar(
            "SELECT status FROM finance_supplier_instructions WHERE batch_id='supplier-batch-supbatch-replay'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(status, "cancelled");
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn supplier_instruction_result_records_unknown_and_failed_retry_states() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        seed_supplier_batch(pool).await;
        let creator = batch_actor("fixture-a");
        let approver = batch_actor("fixture-b");
        let payer = batch_actor("fixture-c");
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        create_supplier_batch(
            &mut tx,
            &creator,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-result").unwrap(),
            &batch_input(),
            false,
            &mut NoSupplierBatchNotifications,
            1_700_000_020_000,
        )
        .await
        .unwrap();
        decide_supplier_batch(
            &mut tx,
            &approver,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-result-approve").unwrap(),
            "supplier-batch-supbatch-result",
            &SupplierBatchDecisionInput { expected_version: 1, reason: "Independent approval".into() },
            "approve",
            true,
            &mut NoSupplierBatchNotifications,
            1_700_000_021_000,
        )
        .await
        .unwrap();
        export_supplier_batch(
            &mut tx,
            &payer,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-result-export").unwrap(),
            "supplier-batch-supbatch-result",
            &SupplierBatchExportInput { expected_version: 2 },
            &mut NoSupplierBatchNotifications,
            1_700_000_022_000,
        )
        .await
        .unwrap();
        let unknown = record_supplier_instruction_result(
            &mut tx,
            &payer,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-result-unknown").unwrap(),
            "supplier-batch-supbatch-result-0",
            &SupplierInstructionResultInput {
                expected_version: 2,
                outcome: "unknown".into(),
                evidence: "Bank acknowledgement is not yet available".into(),
            },
            true,
            &mut NoSupplierBatchNotifications,
            1_700_000_023_000,
        )
        .await
        .unwrap();
        assert_eq!((unknown.status.as_str(), unknown.version), ("unknown", 3));
        let failed = record_supplier_instruction_result(
            &mut tx,
            &approver,
            &erpx_platform_shared_server::public::CommandKey::new("supbatch-result-failed").unwrap(),
            "supplier-batch-supbatch-result-0",
            &SupplierInstructionResultInput {
                expected_version: 3,
                outcome: "failed".into(),
                evidence: "Independent review confirmed the bank did not pay".into(),
            },
            true,
            &mut NoSupplierBatchNotifications,
            1_700_000_024_000,
        )
        .await
        .unwrap();
        assert_eq!((failed.status.as_str(), failed.version), ("failed", 4));
        let version: i64 = sqlx::query_scalar(
            "SELECT version FROM finance_supplier_batches WHERE id='supplier-batch-supbatch-result'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(version, 5);
        tx.commit().await.unwrap();
    })
    .await;
}

// ---------------------------------------------------------------------------
// Composition mount: the private development router resolves the current
// Account/IAM assignment, opens one serializable Holding transaction with the
// Company purchase boundary, takes the Finance source leases and calls the
// native owner command.
// ---------------------------------------------------------------------------
use axum::{
    body::to_bytes,
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_platform_composition::finance_journal_detail::{
    FinanceJournalDetailService, FinanceJournalReadConfiguration,
};
use erpx_platform_composition::finance_journal_detail_http::{
    FinanceJournalReadScopeHeaders, FinanceJournalReadTarget, finance_journal_read_router,
};
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use std::sync::Arc;
use tower::ServiceExt;

fn supplier_batch_service(p: &facts::Prepared) -> FinanceJournalDetailService<facts::TestClock> {
    FinanceJournalDetailService::new(
        p.authorizer.clone(),
        FinanceJournalReadConfiguration::new(
            FinanceJournalEnvironment::Development,
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
            Arc::new(current_package_catalogue().unwrap()),
        )
        .unwrap(),
        p.system.scenario.clock.clone(),
    )
}

fn supplier_batch_request(
    method: &str,
    uri: &str,
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment: &str,
    key: Option<&str>,
    body: Option<serde_json::Value>,
) -> Request<axum::body::Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "acme.example.test")
        .header("cookie", format!("__Host-erpx-product={}", token.expose()))
        .header("origin", "https://acme.example.test")
        .header("content-type", "application/json")
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3");
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    builder
        .body(match body {
            Some(value) => axum::body::Body::from(serde_json::to_vec(&value).unwrap()),
            None => axum::body::Body::empty(),
        })
        .unwrap()
}

#[tokio::test]
async fn supplier_batch_http_route_creates_approves_and_replays() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        seed(&p.system.holdings[0]).await;
        seed_supplier_batch(&p.system.holdings[0]).await;
        let app = finance_journal_read_router(
            Arc::new(account::fixture::account::policy()),
            account::fixture::account::holding_registry(),
            Arc::new(FinanceJournalReadScopeHeaders),
            vec![FinanceJournalReadTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                service: Arc::new(supplier_batch_service(&p)),
            }],
        )
        .unwrap();
        let key = "supplier-batch-http-0001";
        let create_body = serde_json::json!({
            "bankAccountId": "bank",
            "plannedDate": "2026-01-15",
            "items": [{
                "invoiceId": "supplier-bill-open",
                "expectedVersion": 1,
                "amount": "10.00",
                "beneficiaryName": "Synthetic Supplier",
                "beneficiaryAccount": "123-456-789"
            }]
        });

        let missing_key = app
            .clone()
            .oneshot(supplier_batch_request(
                "POST",
                "/api/v1/holdings/acme/finance/supplier-batches",
                &p.maker_token,
                "finance-fixture-a",
                None,
                Some(create_body.clone()),
            ))
            .await
            .unwrap();
        assert_eq!(missing_key.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let response = app
            .clone()
            .oneshot(supplier_batch_request(
                "POST",
                "/api/v1/holdings/acme/finance/supplier-batches",
                &p.maker_token,
                "finance-fixture-a",
                Some(key),
                Some(create_body.clone()),
            ))
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::CREATED, "{value}");
        assert_eq!(value["data"]["id"], format!("supplier-batch-{key}"));
        assert_eq!(value["data"]["status"], "draft");
        assert_eq!(value["data"]["version"], 1);

        let response = app
            .clone()
            .oneshot(supplier_batch_request(
                "POST",
                &format!(
                    "/api/v1/holdings/acme/finance/supplier-batches/supplier-batch-{key}/approve"
                ),
                &p.reviewer_token,
                "finance-fixture-b",
                Some("supplier-batch-http-approve-0001"),
                Some(serde_json::json!({
                    "expectedVersion": 1,
                    "reason": "Reviewed the source invoice, amount and beneficiary"
                })),
            ))
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["status"], "approved");
        assert_eq!(value["data"]["version"], 2);

        // The same command key replays the retained receipt instead of
        // preparing a second batch.
        let response = app
            .clone()
            .oneshot(supplier_batch_request(
                "POST",
                "/api/v1/holdings/acme/finance/supplier-batches",
                &p.maker_token,
                "finance-fixture-a",
                Some(key),
                Some(create_body),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["version"], 1);

        let batch: (String, Option<String>, i64) = sqlx::query_as(
            "SELECT status,approved_by,version FROM finance_supplier_batches WHERE id=$1",
        )
        .bind(format!("supplier-batch-{key}"))
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(batch, ("approved".into(), Some("fixture-b".into()), 2));
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id IN ($1,$2)")
                .bind(key)
                .bind("supplier-batch-http-approve-0001")
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(receipts, 2);
    })
    .await;
}

#[tokio::test]
async fn payment_allocation_http_requires_active_assignment_and_replays_once() {
    use erpx_files_server::public::payment_proof_binding::PaymentProofBindingFeatures;
    use erpx_platform_composition::finance_journal_create::FinanceJournalCreateConfiguration;
    use erpx_platform_composition::finance_service_receipt_http::{
        FinanceServiceReceiptTarget, finance_service_receipt_router,
    };
    account::with_system(|system| async move {
 let p=setup(system).await;
 let pool=&p.system.holdings[0];seed(pool).await;
 let app=finance_service_receipt_router(
 Arc::new(account::fixture::account::policy()), account::fixture::account::holding_registry(),
 Arc::new(FinanceJournalReadScopeHeaders),
 vec![FinanceServiceReceiptTarget{
 host:"acme.example.test".into(),holding_slug:"acme".into(),authorizer:p.authorizer.clone(),
 configuration:FinanceJournalCreateConfiguration::new(FinanceJournalEnvironment::Development,HoldingId::new("h001").unwrap(),CompanyId::new("company").unwrap(),Arc::new(current_package_catalogue().unwrap())).unwrap(),
 clock:p.system.scenario.clock.clone(),
 file_features:PaymentProofBindingFeatures{enabled:false,read_only:true,uploads_frozen:true},
 }]).unwrap();
 let send=|assignment:&str,key:&str|{
 app.clone().oneshot(supplier_batch_request("POST","/api/v1/holdings/acme/finance/payments/pay-alloc/allocate",&p.reviewer_token,assignment,Some(key),Some(serde_json::json!({"invoiceId":"bill-open","amount":"4.00","expectedVersion":1}))))
 };
 let denied=send("finance-fixture-a","allocation-denied-http-0001").await.unwrap();
 assert!(matches!(denied.status(),StatusCode::FORBIDDEN|StatusCode::CONFLICT|StatusCode::NOT_FOUND));
 for _ in 0..2 {
 let response=send("finance-fixture-b","allocation-http-0001").await.unwrap();
 assert_eq!(response.status(), StatusCode::OK);
 let body=to_bytes(response.into_body(),128*1024).await.unwrap();
 let value:serde_json::Value=serde_json::from_slice(&body).unwrap();
 assert_eq!(value["data"],serde_json::json!({"paymentId":"pay-alloc","invoiceId":"bill-open","allocated":"4.00"}));
 }
 let stale=send("finance-fixture-b","allocation-stale-http-0001").await.unwrap();
 assert_eq!(stale.status(),StatusCode::CONFLICT);
 let balances:(i64,i64,i64,i64,i64,i64)=sqlx::query_as("SELECT p.outstanding_minor,p.version,i.outstanding_minor,i.version,COUNT(a.id),COALESCE(SUM(a.amount_minor),0)::bigint FROM finance_payments p JOIN finance_invoices i ON i.company_id=p.company_id LEFT JOIN finance_allocations a ON a.company_id=p.company_id AND a.payment_id=p.id AND a.invoice_id=i.id WHERE p.company_id='company' AND p.id='pay-alloc' AND i.id='bill-open' GROUP BY p.outstanding_minor,p.version,i.outstanding_minor,i.version").fetch_one(pool.raw()).await.unwrap();
 assert_eq!(balances,(600,2,600,2,1,400));
 }).await;
}

#[tokio::test]
async fn payment_reversal_http_independent_retry_restores_once_and_denies_without_writes() {
    use erpx_files_server::public::payment_proof_binding::PaymentProofBindingFeatures;
    use erpx_platform_composition::finance_journal_create::FinanceJournalCreateConfiguration;
    use erpx_platform_composition::finance_service_receipt_http::{
        FinanceServiceReceiptTarget, finance_service_receipt_router,
    };
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let app = finance_service_receipt_router(
            Arc::new(account::fixture::account::policy()),
            account::fixture::account::holding_registry(),
            Arc::new(FinanceJournalReadScopeHeaders),
            vec![FinanceServiceReceiptTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                authorizer: p.authorizer.clone(),
                configuration: FinanceJournalCreateConfiguration::new(
                    FinanceJournalEnvironment::Development,
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                    Arc::new(current_package_catalogue().unwrap()),
                )
                .unwrap(),
                clock: p.system.scenario.clock.clone(),
                file_features: PaymentProofBindingFeatures {
                    enabled: false,
                    read_only: true,
                    uploads_frozen: true,
                },
            }],
        )
        .unwrap();
        let send = |token: &erpx_identity_access_server::public::OpaqueSecret,
                    assignment: &str,
                    key: &str,
                    version: i64| {
            app.clone().oneshot(supplier_batch_request(
                "POST",
                "/api/v1/holdings/acme/finance/payments/pay-settled/reverse",
                token,
                assignment,
                Some(key),
                Some(serde_json::json!({
                    "expectedVersion": version,
                    "periodId": "period",
                    "entryDate": "2026-01-15",
                    "reason": "Independent correction after bank review"
                })),
            ))
        };
        let denied = send(
            &p.maker_token,
            "finance-fixture-a",
            "reversal-denied-0001",
            1,
        )
        .await
        .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let denied_body = to_bytes(denied.into_body(), 128 * 1024).await.unwrap();
        let denied_value: serde_json::Value = serde_json::from_slice(&denied_body).unwrap();
        assert_eq!(denied_value["error"]["code"], "INDEPENDENT_CORRECTION_REQUIRED");
        let denied_payment: (String, i64, i64) = sqlx::query_as(
            "SELECT status,version,outstanding_minor FROM finance_payments WHERE id='pay-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(denied_payment, ("settled".into(), 1, 0));
        let denied_invoice: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_invoices WHERE id='bill-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(denied_invoice, (0, "paid".into(), 1));
        let denied_writes: (i64, i64, i64, String, String) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM finance_payment_reversals WHERE payment_id='pay-settled'),\
             (SELECT count(*) FROM finance_journals WHERE id='payment-reversal-reversal-denied-0001'),\
             (SELECT count(*) FROM finance_allocations WHERE payment_id='pay-settled'),\
             (SELECT status FROM finance_journals WHERE id='journal-pay'),\
             (SELECT match_status FROM finance_bank_transactions WHERE id='bankrow-pay')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(denied_writes, (0, 0, 1, "posted".into(), "matched".into()));
        let first = send(
            &p.reviewer_token,
            "finance-fixture-b",
            "reversal-http-0001",
            1,
        )
        .await
        .unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        let first_body = to_bytes(first.into_body(), 128 * 1024).await.unwrap();
        let first_value: serde_json::Value = serde_json::from_slice(&first_body).unwrap();
        assert_eq!(first_value["data"]["id"], "pay-settled");
        assert_eq!(first_value["data"]["status"], "voided");
        assert_eq!(first_value["data"]["version"], 2);
        assert_eq!(
            first_value["data"]["reversalJournalId"],
            "payment-reversal-reversal-http-0001"
        );
        assert_eq!(first_value["data"]["restoredAllocations"], 1);
        let retry = send(
            &p.reviewer_token,
            "finance-fixture-b",
            "reversal-http-0001",
            1,
        )
        .await
        .unwrap();
        assert_eq!(retry.status(), StatusCode::OK);
        let retry_body = to_bytes(retry.into_body(), 128 * 1024).await.unwrap();
        let retry_value: serde_json::Value = serde_json::from_slice(&retry_body).unwrap();
        assert_eq!(retry_value["data"], first_value["data"]);
        let stale = send(
            &p.reviewer_token,
            "finance-fixture-b",
            "reversal-stale-0001",
            1,
        )
        .await
        .unwrap();
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        let payment: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM finance_payments WHERE id='pay-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payment, ("voided".into(), 2));
        let invoice: (i64, String, i64) = sqlx::query_as(
            "SELECT outstanding_minor,status,version FROM finance_invoices WHERE id='bill-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(invoice, (1000, "posted".into(), 2));
        let journal: (String, String, String, String, String) = sqlx::query_as(
            "SELECT status,period_id,entry_date,source_type,source_id FROM finance_journals \
             WHERE id='payment-reversal-reversal-http-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            journal,
            (
                "posted".into(),
                "period".into(),
                "2026-01-15".into(),
                "payment_reversal".into(),
                "pay-settled".into()
            )
        );
        let lines: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT debit_minor,credit_minor FROM finance_journal_lines \
             WHERE journal_id='payment-reversal-reversal-http-0001' ORDER BY ordinal",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(lines, vec![(0, 1000), (1000, 0)]);
        let totals: (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint \
             FROM finance_journal_lines WHERE journal_id='payment-reversal-reversal-http-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(totals, (1000, 1000));
        let once: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM finance_payment_reversals WHERE payment_id='pay-settled'),\
             (SELECT count(*) FROM finance_journals WHERE id='payment-reversal-reversal-http-0001'),\
             (SELECT count(*) FROM finance_journal_lines WHERE journal_id='payment-reversal-reversal-http-0001')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(once, (1, 1, 2));
        let original: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id='journal-pay'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(original, "reversed");
        let bank: String = sqlx::query_scalar(
            "SELECT match_status FROM finance_bank_transactions WHERE id='bankrow-pay'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bank, "unmatched");
        let correction: String = sqlx::query_scalar(
            "SELECT reversal_journal_id FROM finance_payment_reversals WHERE payment_id='pay-settled'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(correction, "payment-reversal-reversal-http-0001");
    })
    .await;
}
