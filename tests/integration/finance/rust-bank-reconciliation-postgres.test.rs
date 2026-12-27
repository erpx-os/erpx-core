//! Native Finance bank import and manual payment reconciliation over leased
//! PostgreSQL, current Company scope and the caller-owned transaction.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_finance_server::public::FinanceActor;
use erpx_finance_server::public::bank_reconciliation::*;
use erpx_platform_shared_server::public::{AssignmentId, Clock, CompanyId, HoldingId, UserId};

fn actor(user: &str, company: &str) -> FinanceActor {
    FinanceActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        assignment_id: AssignmentId::new("bank-fixture").unwrap(),
    }
}

async fn seed(p: &review::Prepared) {
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('bank','company','chart','1000','Bank','asset','THB',1,'bank','active',1,0,0),\
         ('ap','company','chart','2100','Trade payables','liability','THB',1,'payable','active',1,0,0),\
         ('ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('bank-supplier','company','supplier','SUP-B','Synthetic Supplier','THB','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,posted_by,posted_at,created_at,updated_at)VALUES\
         ('bank-journal','company','chart','period','J-BANK','2026-01-01','THB','draft','fixture-a',NULL,NULL,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES\
         ('bank-line-1','bank-journal','bank','Customer settlement',1500,0,1500,0,'{}',1),\
         ('bank-line-2','bank-journal','ar','Customer settlement',0,1500,0,1500,'{}',2)\
         ON CONFLICT DO NOTHING;\
         UPDATE finance_journals SET status='posted',posted_by='fixture-a',posted_at=0,updated_at=0 WHERE id='bank-journal' AND company_id='company';\
         INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,version,created_by,created_at,updated_at)VALUES\
         ('bank-payment','company','bank-supplier','receipt','RC-BANK','2026-01-01','THB',1500,1500,'bank','released','bank-journal',3,'fixture-a',0,0)\
         ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    let _ = now;
}

fn import(key: &str) -> BankImportInput {
    BankImportInput {
        bank_account: "bank".into(),
        statement_number: format!("ST-{key}"),
        statement_date: "2026-01-31".into(),
        opening: "0.00".into(),
        closing: "10.00".into(),
        closing_fx_rate: Some("1.0".into()),
        source_hash: format!("hash-{key}"),
        rows: vec![
            BankImportRow {
                external_id: format!("EXT-{key}-1"),
                transaction_date: "2026-01-05".into(),
                description: Some("Customer settlement".into()),
                amount: "15.00".into(),
                currency: "THB".into(),
            },
            BankImportRow {
                external_id: format!("EXT-{key}-2"),
                transaction_date: "2026-01-06".into(),
                description: Some("Bank charge".into()),
                amount: "-5.00".into(),
                currency: "THB".into(),
            },
        ],
    }
}

#[tokio::test]
async fn import_statement_replays_and_reconciles_a_posted_payment() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = &p.system.holdings[0];
        let clock = p.system.scenario.clock.clone();
        let maker = actor("fixture-a", "company");
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let plan = prepare_bank_import(&mut tx, &maker, "bank-import-1", &import("1"), clock.as_ref())
            .await
            .unwrap();
        let result = plan.persist(&mut tx).await.unwrap();
        assert_eq!(result["rows"], 2);
        tx.commit().await.unwrap();
        let (statements, rows): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM finance_bank_statements WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM finance_bank_transactions WHERE company_id='company')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((statements, rows), (1, 2));
        let (audit, outbox): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM audit_events WHERE command_id='bank-import-1'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='bank-import-1')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((audit, outbox), (1, 1));

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let replay = prepare_bank_import(&mut tx, &maker, "bank-import-1", &import("1"), clock.as_ref())
            .await
            .unwrap();
        assert_eq!(replay.persist(&mut tx).await.unwrap(), result);
        tx.rollback().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let matched = reconcile_bank_transaction(
            &mut tx,
            &maker,
            "bank-reconcile-1",
            "bankrow-bank-import-1-0",
            &BankReconcileInput {
                expected_version: 1,
                matched_type: "payment".into(),
                matched_id: "bank-payment".into(),
                proof: "Matched the customer settlement to the released receipt.".into(),
            },
            clock.as_ref(),
        )
        .await
        .unwrap();
        assert_eq!(matched["status"], "matched");
        assert_eq!(matched["version"], 2);
        tx.commit().await.unwrap();
        let row = sqlx::query_as::<_, (String, Option<String>, Option<String>, i64)>(
            "SELECT match_status,matched_type,matched_id,version FROM finance_bank_transactions WHERE id='bankrow-bank-import-1-0'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row, ("matched".into(), Some("payment".into()), Some("bank-payment".into()), 2));
    })
    .await;
}

#[tokio::test]
async fn import_rejects_unbalanced_duplicate_and_foreign_scope() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = &p.system.holdings[0];
        let clock = p.system.scenario.clock.clone();
        let maker = actor("fixture-a", "company");
        for (input, code) in [
            (
                {
                    let mut input = import("unbalanced");
                    input.closing = "99.00".into();
                    input
                },
                "STATEMENT_UNBALANCED",
            ),
            (
                {
                    let mut input = import("duplicate");
                    input.rows[1].external_id = input.rows[0].external_id.clone();
                    input
                },
                "DUPLICATE_TRANSACTION",
            ),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            match prepare_bank_import(&mut tx, &maker, "bank-invalid", &input, clock.as_ref()).await
            {
                Err(
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                        error,
                    ),
                ) => {
                    assert_eq!(error.code, code)
                }
                Err(other) => panic!("expected {code}, got {other:?}"),
                Ok(_) => panic!("expected {code}, got success"),
            }
            tx.rollback().await.unwrap();
        }
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let foreign = actor("fixture-a", "foreign");
        match prepare_bank_import(
            &mut tx,
            &foreign,
            "bank-foreign",
            &import("foreign"),
            clock.as_ref(),
        )
        .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "BANK_ACCOUNT_INVALID")
            }
            Err(other) => panic!("expected BANK_ACCOUNT_INVALID, got {other:?}"),
            Ok(_) => panic!("expected BANK_ACCOUNT_INVALID, got success"),
        }
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn foreign_company_transaction_reusing_statement_reference_cannot_be_reconciled() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = &p.system.holdings[0];
        let clock = p.system.scenario.clock.clone();
        let maker = actor("fixture-a", "company");
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let plan = prepare_bank_import(&mut tx, &maker, "bank-import-1", &import("1"), clock.as_ref())
            .await
            .unwrap();
        let statement = plan.statement_id();
        plan.persist(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        sqlx::query(
            "INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency)\
             VALUES($1,$2,'foreign','2026-01-05','EXT-REUSED-1','Customer settlement',1500,'THB')",
        )
        .bind("foreign-bankrow-reused")
        .bind(&statement)
        .execute(pool.raw())
        .await
        .unwrap();
        for (who, key) in [
            (maker.clone(), "bank-reconcile-foreign-row"),
            (actor("fixture-a", "foreign"), "bank-reconcile-foreign-owner"),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            match reconcile_bank_transaction(
                &mut tx,
                &who,
                key,
                "foreign-bankrow-reused",
                &BankReconcileInput {
                    expected_version: 1,
                    matched_type: "payment".into(),
                    matched_id: "bank-payment".into(),
                    proof: "Matched the customer settlement to the released receipt.".into(),
                },
                clock.as_ref(),
            )
            .await
            {
                Err(
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                        error,
                    ),
                ) => {
                    assert_eq!(error.code, "BANK_EVIDENCE_CHANGED")
                }
                Err(other) => panic!("expected BANK_EVIDENCE_CHANGED, got {other:?}"),
                Ok(_) => panic!("expected BANK_EVIDENCE_CHANGED, got success"),
            }
            tx.rollback().await.unwrap();
        }
        let row = sqlx::query_as::<_, (String, String, String, Option<String>, i64)>(
            "SELECT company_id,statement_id,match_status,matched_id,version FROM finance_bank_transactions WHERE id='foreign-bankrow-reused'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "foreign".into(),
                statement,
                "unmatched".into(),
                None,
                1
            )
        );
    })
    .await;
}

#[tokio::test]
async fn grouped_payment_cannot_be_reconciled_manually() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = &p.system.holdings[0];
        let clock = p.system.scenario.clock.clone();
        let maker = actor("fixture-a", "company");
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let plan = prepare_bank_import(&mut tx, &maker, "bank-import-1", &import("1"), clock.as_ref())
            .await
            .unwrap();
        plan.persist(&mut tx).await.unwrap();
        let query = erpx_finance_server::public::bank_workspace::BankWorkspaceQuery {
            matched_transaction_id: Some("bankrow-bank-import-1-0".into()),
            ..Default::default()
        };
        let before = erpx_finance_server::public::bank_workspace::read_bank_workspace(
            &mut tx, "company", &query,
        ).await.unwrap();
        assert!(before.payments.iter().any(|row| row["id"] == "bank-payment"));
        tx.commit().await.unwrap();
        for (kind, target) in [("payment", "bank-payment"), ("journal", "bank-journal")] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            lock_bank_reconciliation_sources(&mut tx).await.unwrap();
            let claimed = sqlx::query(
                "UPDATE finance_bank_transactions SET match_status='matched',matched_type=$1,matched_id=$2,version=version+1 \
                 WHERE id='bankrow-bank-import-1-1' AND company_id='company'",
            )
            .bind(kind)
            .bind(target)
            .execute(&mut *tx)
            .await
            .unwrap();
            assert_eq!(claimed.rows_affected(), 1);
            let view = erpx_finance_server::public::bank_workspace::read_bank_workspace(
                &mut tx, "company", &query,
            ).await.unwrap();
            assert!(!view.payments.iter().any(|row| row["id"] == "bank-payment"));
            let outcome = apply_bank_reconciliation(
                &mut tx,
                &maker,
                "bank-reconcile-claimed-ledger",
                "bankrow-bank-import-1-0",
                &BankReconcileInput {
                    expected_version: 1,
                    matched_type: "payment".into(),
                    matched_id: "bank-payment".into(),
                    proof: "Checked the released receipt.".into(),
                },
                clock.as_ref(),
            ).await;
            assert!(matches!(
                outcome,
                Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error))
                    if error.code == "PAYMENT_ALREADY_MATCHED"
            ));
            tx.rollback().await.unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO finance_bank_match_groups(id,company_id,currency,status,source_hash,explanation_json,proposed_by,version,created_at,updated_at)VALUES\
             ('bank-group-1','company','THB','matched','group-hash-1','{}','fixture-b',1,0,0);\
             INSERT INTO finance_bank_match_targets(journal_line_id,group_id)VALUES('bank-line-1','bank-group-1');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        lock_bank_reconciliation_sources(&mut tx).await.unwrap();
        let after = erpx_finance_server::public::bank_workspace::read_bank_workspace(
            &mut tx, "company", &query,
        ).await.unwrap();
        assert!(!after.payments.iter().any(|row| row["id"] == "bank-payment"));
        let compact = read_bank_workspace(&mut tx, &maker, 200).await.unwrap();
        assert!(!compact["payments"].as_array().unwrap().iter().any(|row| row["id"] == "bank-payment"));
        let input=BankReconcileInput {
            expected_version:1,
            matched_type:"payment".into(),
            matched_id:"bank-payment".into(),
            proof:"Matched the customer settlement to the released receipt.".into(),
        };
        for outcome in [
            reconcile_bank_transaction(&mut tx, &maker, "bank-reconcile-grouped", "bankrow-bank-import-1-0", &input, clock.as_ref()).await,
            apply_bank_reconciliation(&mut tx, &maker, "bank-reconcile-grouped-ledger", "bankrow-bank-import-1-0", &input, clock.as_ref()).await,
        ] {
            match outcome {
            Err(
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    error,
                ),
            ) => {
                assert_eq!(error.code, "PAYMENT_ALREADY_MATCHED")
            }
            Err(other) => panic!("expected PAYMENT_ALREADY_MATCHED, got {other:?}"),
            Ok(_) => panic!("expected PAYMENT_ALREADY_MATCHED, got success"),
        }
        }
        tx.rollback().await.unwrap();
        let (status, matched_id, version, receipts): (String, Option<String>, i64, i64) =
            sqlx::query_as(
                "SELECT (SELECT match_status FROM finance_bank_transactions WHERE id='bankrow-bank-import-1-0'),\
                 (SELECT matched_id FROM finance_bank_transactions WHERE id='bankrow-bank-import-1-0'),\
                 (SELECT version FROM finance_bank_transactions WHERE id='bankrow-bank-import-1-0'),\
                 (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('bank-reconcile-grouped','bank-reconcile-grouped-ledger'))",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(
            (status.as_str(), matched_id.as_deref(), version, receipts),
            ("unmatched", None, 1, 0)
        );
    })
    .await;
}

#[tokio::test]
async fn concurrent_bank_rows_commit_only_one_claim_on_a_payment() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        return;
    }
    async fn claim(
        mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
        key: &str,
        row: &str,
        clock: &(impl Clock + Sync),
    ) -> Result<
        serde_json::Value,
        erpx_platform_runtime_server::public::postgres::PgTransactionError<
            erpx_platform_shared_server::public::BusinessError,
        >,
    > {
        let result = reconcile_bank_transaction(
            &mut tx,
            &actor("fixture-a", "company"),
            key,
            row,
            &BankReconcileInput {
                expected_version: 1,
                matched_type: "payment".into(),
                matched_id: "bank-payment".into(),
                proof: "Compared statement and remittance reference.".into(),
            },
            clock,
        )
        .await;
        match result {
            Ok(value) => {
                tx.commit().await?;
                Ok(value)
            }
            Err(error) => {
                tx.rollback().await.unwrap();
                Err(error)
            }
        }
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = &p.system.holdings[0];
        let clock = p.system.scenario.clock.clone();
        let maker = actor("fixture-a", "company");
        for number in ["1", "2"] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let key = format!("bank-import-{number}");
            let plan = prepare_bank_import(&mut tx, &maker, &key, &import(number), clock.as_ref())
                .await
                .unwrap();
            plan.persist(&mut tx).await.unwrap();
            tx.commit().await.unwrap();
        }
        let mut first = pool.raw().begin().await.unwrap();
        let mut second = pool.raw().begin().await.unwrap();
        for tx in [&mut first, &mut second] {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut **tx)
                .await
                .unwrap();
            lock_bank_reconciliation_sources(&mut **tx).await.unwrap();
            let candidates: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM finance_bank_transactions WHERE company_id='company' AND amount_minor=1500 AND match_status='unmatched'",
                )
                .fetch_one(&mut **tx)
                .await
                .unwrap();
            assert_eq!(candidates, 2);
        }
        let keys = ["bank-concurrent-a", "bank-concurrent-b"];
        let rows = ["bankrow-bank-import-1-0", "bankrow-bank-import-2-0"];
        let outcomes = tokio::join!(
            claim(first, keys[0], rows[0], clock.as_ref()),
            claim(second, keys[1], rows[1], clock.as_ref())
        );
        let (winner, rejected) = match outcomes {
            (Ok(_), Err(error)) => (0, error),
            (Err(error), Ok(_)) => (1, error),
            _ => panic!("expected exactly one bank claim"),
        };
        use erpx_platform_runtime_server::public::postgres::PgTransactionError;
        assert!(
            matches!(rejected,PgTransactionError::Persistence(ref error) if error.retryable()),
            "{rejected:?}"
        );
        let mut retry = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *retry)
            .await
            .unwrap();
        assert!(
            matches!(claim(retry,keys[1-winner],rows[1-winner],clock.as_ref()).await,Err(PgTransactionError::Business(error)) if error.code=="PAYMENT_ALREADY_MATCHED")
        );
        let evidence: (String, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT t.id,t.version,
                 (SELECT COUNT(*) FROM command_receipts WHERE command_id IN ($1,$2)),
                 (SELECT COUNT(*) FROM audit_events WHERE command_id IN ($1,$2)),
                 (SELECT COUNT(*) FROM outbox_events WHERE command_id IN ($1,$2))
                 FROM finance_bank_transactions t WHERE t.company_id='company' AND t.match_status='matched' AND t.matched_type='payment' AND t.matched_id='bank-payment'"
            )
            .bind(keys[0])
            .bind(keys[1])
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(evidence, (rows[winner].to_owned(), 2, 1, 1, 1));
        let untouched: bool = sqlx::query_scalar(
                "SELECT match_status='unmatched' AND version=1 AND matched_id IS NULL AND matched_type IS NULL FROM finance_bank_transactions WHERE id=$1 AND company_id='company'",
            )
            .bind(rows[1-winner])
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert!(untouched);
    }).await;
}
