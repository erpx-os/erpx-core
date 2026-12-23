//! Native generic controlled payment preparation/review over leased PostgreSQL.
//! This covers the Finance-owned source facts and writer transitions; the
//! composition command receipt, IAM purchase and HTTP ingress are separate.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use erpx_finance_server::public::bank_reconciliation::{
    BankImportInput, BankImportRow, prepare_bank_import,
};
use erpx_finance_server::public::generic_payment::*;
use erpx_finance_server::public::service_receipt::*;
use erpx_platform_shared_server::public::{
    AssignmentId, Clock, CommandKey, CompanyId, HoldingId, UserId,
};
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
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('ap','company','chart','2100','Trade payables','liability','THB',1,'payable','active',1,0,0),\
         ('ar','company','chart','1200','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('income','company','chart','4000','Income','revenue','THB',0,'none','active',1,0,0),\
         ('bank','company','chart','1000','Bank','asset','THB',0,'bank','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('supplier','company','supplier','SUP-1','Synthetic Supplier','THB','active',1,0,0),\
         ('customer','company','customer','CUS-1','Synthetic Customer','THB','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at,source_type)VALUES\
         ('bill-open','company','supplier','payable','BILL-1','2026-01-02','2026-01-31','THB',1000,0,1000,1000,1000,1000,'bank','ap','posted',1,'fixture-a',0,0,'supplier_bill'),\
         ('invoice-open','company','customer','receivable','INV-1','2026-01-02','2026-01-31','THB',1000,0,1000,1000,1000,1000,'ar','income','posted',1,'fixture-a',0,0,'finance_invoice')\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at)VALUES\
         ('statement-open','company','bank','ST-1','2026-01-10',0,1000,'imported','hash-st-1',1,'fixture-a',0),\
         ('statement-payment','company','bank','ST-P','2026-01-10',0,-1000,'imported','hash-st-p',1,'fixture-a',0),\
         ('statement-receipt','company','bank','ST-R','2026-01-10',0,1000,'imported','hash-st-r',1,'fixture-a',0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version)VALUES\
         ('bankrow-open','statement-open','company','2026-01-10','EXT-1','Incoming settlement',1000,'THB','unmatched',1),\
         ('bankrow-payment','statement-payment','company','2026-01-10','EXT-P','Supplier settlement',-1000,'THB','unmatched',1),\
         ('bankrow-receipt','statement-receipt','company','2026-01-10','EXT-R','Customer settlement',1000,'THB','unmatched',1)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart','company','Primary','THB','fixture-a',0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at)VALUES('period','company','January','2026-01-01','2026-01-31','open',0)\
         ON CONFLICT (id) DO UPDATE SET state='open';",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn payment(kind: &str, invoice: &str, party: &str) -> GenericPaymentInput {
    GenericPaymentInput {
        kind: kind.into(),
        party_id: party.into(),
        payment_number: if kind == "receipt" { "RC-1" } else { "PAY-1" }.into(),
        payment_date: "2026-01-10".into(),
        currency: "THB".into(),
        amount: "10.00".into(),
        bank_account: "bank".into(),
        settlement_invoice_id: invoice.into(),
    }
}

#[tokio::test]
async fn generic_supplier_payment_and_customer_receipt_create_approve_release() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        for (kind, invoice, party, id) in [
            ("payment", "bill-open", "supplier", "pay-generic"),
            ("receipt", "invoice-open", "customer", "rcpt-generic"),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let maker = actor("fixture-a");
            let plan = prepare_generic_payment(
                &mut tx,
                &maker,
                id,
                &payment(kind, invoice, party),
                clock.as_ref(),
            )
            .await
            .unwrap();
            assert_eq!(plan.amount(), 1000);
            let retained = plan.persist(&mut tx).await.unwrap();
            retained.require_current(&mut tx).await.unwrap();
            tx.commit().await.unwrap();

            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let reviewer = actor("fixture-b");
            let source = read_service_receipt_review(&mut tx, &reviewer, id)
                .await
                .unwrap();
            assert_eq!(source.row()["kind"], kind);
            assert_eq!(source.row()["status"], "draft");
            source
                .apply(&mut tx, &reviewer, true, 1, false, false, clock.now().get())
                .await
                .unwrap();
            tx.commit().await.unwrap();

            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let releaser = actor("fixture-c");
            let source = read_service_receipt_review(&mut tx, &releaser, id)
                .await
                .unwrap();
            assert_eq!(source.row()["status"], "approved");
            source
                .apply(
                    &mut tx,
                    &releaser,
                    false,
                    2,
                    false,
                    false,
                    clock.now().get(),
                )
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let status: String = sqlx::query_scalar(
                "SELECT status FROM finance_payments WHERE id=$1 AND company_id='company'",
            )
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(status, "released");
        }
    })
    .await;
}

#[tokio::test]
async fn generic_payment_rejects_expense_claim_and_wrong_invoice_kind() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        match prepare_generic_payment(
            &mut tx,
            &actor("fixture-a"),
            "pay-invalid",
            &payment("payment", "invoice-open", "customer"),
            clock.as_ref(),
        )
        .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                e,
            )) => {
                assert_eq!(e.code, "PAYMENT_SETTLEMENT_SOURCE_INVALID")
            }
            Err(other) => panic!("expected business denial, got {other:?}"),
            Ok(_) => panic!("expected business denial, got success"),
        }
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn generic_payment_confirmation_posts_payable_and_receivable_directions() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        for (kind, invoice, party, id, control, control_debit) in [
            (
                "payment",
                "bill-open",
                "supplier",
                "pay-confirm",
                "ap",
                true,
            ),
            (
                "receipt",
                "invoice-open",
                "customer",
                "rcpt-confirm",
                "ar",
                false,
            ),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let plan = prepare_generic_payment(
                &mut tx,
                &actor("fixture-a"),
                id,
                &payment(kind, invoice, party),
                clock.as_ref(),
            )
            .await
            .unwrap();
            plan.persist(&mut tx).await.unwrap();
            let reviewer = actor("fixture-b");
            let source = read_service_receipt_review(&mut tx, &reviewer, id)
                .await
                .unwrap();
            source
                .apply(&mut tx, &reviewer, true, 1, false, false, clock.now().get())
                .await
                .unwrap();
            let releaser = actor("fixture-c");
            let source = read_service_receipt_review(&mut tx, &releaser, id)
                .await
                .unwrap();
            source
                .apply(
                    &mut tx,
                    &releaser,
                    false,
                    2,
                    false,
                    false,
                    clock.now().get(),
                )
                .await
                .unwrap();
            let confirm = prepare_service_receipt_confirm(
                &mut tx,
                &releaser,
                id,
                invoice,
                "confirm-key-1",
                &ServiceReceiptConfirmInput {
                    expected_version: 3,
                    period_id: "period".into(),
                    bank_transaction_id: if kind == "payment" {
                        "bankrow-payment"
                    } else {
                        "bankrow-receipt"
                    }
                    .into(),
                    bank_version: 1,
                    bank_reference: "REF-1".into(),
                    proof: "Reviewed the bank result".into(),
                    fx_rate: None,
                    fx_gain_account_id: None,
                    fx_loss_account_id: None,
                    allocations: vec![ServiceReceiptAllocationInput {
                        invoice_id: invoice.into(),
                        amount: "10.00".into(),
                    }],
                    attachment_set_ids: Vec::new(),
                },
                clock.as_ref(),
            )
            .await
            .unwrap();
            let lines = &confirm.primary_draft().lines;
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0].account_id, control);
            assert_eq!(lines[0].debit, if control_debit { "10.00" } else { "0.00" });
            assert_eq!(
                lines[0].credit,
                if control_debit { "0.00" } else { "10.00" }
            );
            assert_eq!(lines[1].account_id, "bank");
            assert_eq!(lines[1].debit, if control_debit { "0.00" } else { "10.00" });
            assert_eq!(
                lines[1].credit,
                if control_debit { "10.00" } else { "0.00" }
            );
            tx.rollback().await.unwrap();
        }
    })
    .await;
}

struct AllowJournal;
impl erpx_finance_server::public::JournalAuthority for AllowJournal {
    type Error = erpx_platform_runtime_server::public::postgres::PgTransactionError<
        erpx_finance_server::public::JournalError,
    >;
    async fn authorize(
        &mut self,
        _: &erpx_finance_server::public::FinanceActor,
        _: &erpx_finance_server::public::JournalDraft,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[tokio::test]
async fn generic_payment_confirmation_persists_journal_allocation_and_bank_match() {
    use erpx_finance_server::public::{
        FinanceCollation, JournalStatus, PgJournalPreparation, embedded_currency_rules,
        prepare_journal,
    };
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        for (index, (kind, invoice, party, id, control, control_debit)) in [
            ("payment", "bill-open", "supplier", "pay-settle", "ap", true),
            ("receipt", "invoice-open", "customer", "rcpt-settle", "ar", false),
        ]
        .into_iter()
        .enumerate()
        {
            let key = format!("confirm-settle-{index}");
            let bank_row = if kind == "payment" { "bankrow-payment" } else { "bankrow-receipt" };
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            prepare_generic_payment(
                &mut tx,
                &actor("fixture-a"),
                id,
                &payment(kind, invoice, party),
                clock.as_ref(),
            )
            .await
            .unwrap()
            .persist(&mut tx)
            .await
            .unwrap();
            let reviewer = actor("fixture-b");
            read_service_receipt_review(&mut tx, &reviewer, id)
                .await
                .unwrap()
                .apply(&mut tx, &reviewer, true, 1, false, false, clock.now().get())
                .await
                .unwrap();
            let releaser = actor("fixture-c");
            read_service_receipt_review(&mut tx, &releaser, id)
                .await
                .unwrap()
                .apply(&mut tx, &releaser, false, 2, false, false, clock.now().get())
                .await
                .unwrap();
            let confirm = prepare_service_receipt_confirm(
                &mut tx,
                &releaser,
                id,
                invoice,
                &key,
                &ServiceReceiptConfirmInput {
                    expected_version: 3,
                    period_id: "period".into(),
                    bank_transaction_id: bank_row.into(),
                    bank_version: 1,
                    bank_reference: "REF-SETTLE".into(),
                    proof: "Reviewed the bank result".into(),
                    fx_rate: None,
                    fx_gain_account_id: None,
                    fx_loss_account_id: None,
                    allocations: vec![ServiceReceiptAllocationInput {
                        invoice_id: invoice.into(),
                        amount: "10.00".into(),
                    }],
                    attachment_set_ids: Vec::new(),
                },
                clock.as_ref(),
            )
            .await
            .unwrap();
            let rules = embedded_currency_rules().unwrap();
            let collation = FinanceCollation::english().unwrap();
            let mut authority = AllowJournal;
            let mut facts = PgJournalPreparation::new(
                &mut tx,
                &releaser,
                &mut authority,
                clock.as_ref(),
                &rules,
                &collation,
            )
            .unwrap();
            let primary = prepare_journal(
                &mut facts,
                &releaser,
                confirm.primary_draft(),
                &CommandKey::new(format!("{key}-journal")).unwrap(),
                JournalStatus::Posted,
            )
            .await
            .unwrap();
            let fx = match confirm.fx_draft() {
                Some(draft) => {
                    let mut facts = PgJournalPreparation::new(
                        &mut tx,
                        &releaser,
                        &mut authority,
                        clock.as_ref(),
                        &rules,
                        &collation,
                    )
                    .unwrap();
                    Some(
                        prepare_journal(
                            &mut facts,
                            &releaser,
                            draft,
                            &CommandKey::new(format!("{key}-fx")).unwrap(),
                            JournalStatus::Posted,
                        )
                        .await
                        .unwrap(),
                    )
                }
                None => None,
            };
            let retained = confirm
                .apply(&mut tx, &primary, fx.as_ref(), clock.as_ref())
                .await
                .unwrap();
            flush_service_receipt_confirm_effects(&mut tx).await.unwrap();
            retained.require_finalized(&mut tx).await.unwrap();
            tx.commit().await.unwrap();
            let (status, outstanding, journal_id): (String, i64, String) = sqlx::query_as(
                "SELECT status,outstanding_minor,journal_id FROM finance_payments WHERE id=$1 AND company_id='company'",
            )
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(status, "settled");
            assert_eq!(outstanding, 0);
            assert!(!journal_id.is_empty());
            let (allocations, amount): (i64, i64) = sqlx::query_as(
                "SELECT count(*)::bigint,coalesce(sum(amount_minor),0)::bigint FROM finance_allocations WHERE payment_id=$1 AND company_id='company'",
            )
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!((allocations, amount), (1, 1000));
            let (invoice_status, invoice_outstanding): (String, i64) = sqlx::query_as(
                "SELECT status,outstanding_minor FROM finance_invoices WHERE id=$1 AND company_id='company'",
            )
            .bind(invoice)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!((invoice_status.as_str(), invoice_outstanding), ("paid", 0));
            let (bank_status, matched_id): (String, String) = sqlx::query_as(
                "SELECT match_status,matched_id FROM finance_bank_transactions WHERE id=$1 AND company_id='company'",
            )
            .bind(bank_row)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!((bank_status.as_str(), matched_id.as_str()), ("matched", id));
            let (debit, credit): (i64, i64) = sqlx::query_as(
                "SELECT coalesce(sum(l.debit_minor),0)::bigint,coalesce(sum(l.credit_minor),0)::bigint FROM finance_journal_lines l WHERE l.journal_id=$1",
            )
            .bind(&journal_id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(debit, credit);
            assert_eq!(debit, 1000);
            let _ = control;
            let _ = control_debit;
        }
    })
    .await;
}

#[tokio::test]
async fn generic_supplier_payment_bank_import_then_confirm() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        let id = "pay-bank-import";
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        prepare_generic_payment(
            &mut tx,
            &actor("fixture-a"),
            id,
            &payment("payment", "bill-open", "supplier"),
            clock.as_ref(),
        )
        .await
        .unwrap()
        .persist(&mut tx)
        .await
        .unwrap();
        let reviewer = actor("fixture-b");
        read_service_receipt_review(&mut tx, &reviewer, id)
            .await
            .unwrap()
            .apply(&mut tx, &reviewer, true, 1, false, false, clock.now().get())
            .await
            .unwrap();
        let releaser = actor("fixture-c");
        read_service_receipt_review(&mut tx, &releaser, id)
            .await
            .unwrap()
            .apply(
                &mut tx,
                &releaser,
                false,
                2,
                false,
                false,
                clock.now().get(),
            )
            .await
            .unwrap();
        let bank = prepare_bank_import(
            &mut tx,
            &releaser,
            "bank-generic",
            &BankImportInput {
                bank_account: "bank".into(),
                statement_number: "ST-GENERIC".into(),
                statement_date: "2026-01-10".into(),
                opening: "0.00".into(),
                closing: "-10.00".into(),
                closing_fx_rate: Some("1.0".into()),
                source_hash: "hash-generic".into(),
                rows: vec![BankImportRow {
                    external_id: "EXT-GENERIC".into(),
                    transaction_date: "2026-01-10".into(),
                    description: Some("Supplier settlement".into()),
                    amount: "-10.00".into(),
                    currency: "THB".into(),
                }],
            },
            clock.as_ref(),
        )
        .await
        .unwrap();
        assert_eq!(bank.statement_id(), "statement-bank-generic");
        bank.persist(&mut tx).await.unwrap();
        let confirm = prepare_service_receipt_confirm(
            &mut tx,
            &releaser,
            id,
            "bill-open",
            "bank-confirm-key",
            &ServiceReceiptConfirmInput {
                expected_version: 3,
                period_id: "period".into(),
                bank_transaction_id: "bankrow-bank-generic-0".into(),
                bank_version: 1,
                bank_reference: "REF-GENERIC".into(),
                proof: "Reviewed the imported bank result".into(),
                fx_rate: None,
                fx_gain_account_id: None,
                fx_loss_account_id: None,
                allocations: vec![ServiceReceiptAllocationInput {
                    invoice_id: "bill-open".into(),
                    amount: "10.00".into(),
                }],
                attachment_set_ids: Vec::new(),
            },
            clock.as_ref(),
        )
        .await
        .unwrap();
        assert_eq!(confirm.primary_draft().lines[0].account_id, "ap");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn generic_payment_workspace_lists_matching_unmatched_bank_rows() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let maker = actor("fixture-a");
        prepare_generic_payment(
            &mut tx,
            &maker,
            "pay-workspace",
            &payment("payment", "bill-open", "supplier"),
            clock.as_ref(),
        )
        .await
        .unwrap()
        .persist(&mut tx)
        .await
        .unwrap();
        let workspace =
            read_generic_payment_workspace(&mut tx, &maker, "pay-workspace", "bill-open", true)
                .await
                .unwrap();
        let rows = workspace.data()["bankTransactions"].as_array().unwrap();
        assert!(rows.iter().any(|row| row["id"] == "bankrow-payment"));
        assert!(rows.iter().all(|row| row["match_status"] != "matched"));
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn generic_payment_detects_invoice_drift_after_prepare_and_after_write() {
    account::with_system(|system| async move {
        let p=setup(system).await;let pool=&p.system.holdings[0];seed(pool).await;
        let clock=p.system.scenario.clock.clone();let maker=actor("fixture-a");
        // The mutation is a valid same-unit source change. It is not a trigger
        // bypass or a simulated source, and is rolled back with the command.
        let mut tx=pool.raw().begin().await.unwrap();sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
        let plan=prepare_generic_payment(&mut tx,&maker,"pay-drift-before",&payment("payment","bill-open","supplier"),clock.as_ref()).await.unwrap();
        sqlx::query("UPDATE finance_invoices SET updated_at=updated_at+1 WHERE id='bill-open' AND company_id='company'").execute(&mut *tx).await.unwrap();
        let error=plan.persist(&mut tx).await.err().expect("changed invoice must reject pending payment");
        assert!(matches!(error,erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(ref e) if e.code=="PAYMENT_SOURCE_CHANGED"));
        tx.rollback().await.unwrap();
        let mut tx=pool.raw().begin().await.unwrap();sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
        let retained=prepare_generic_payment(&mut tx,&maker,"pay-drift-after",&payment("payment","bill-open","supplier"),clock.as_ref()).await.unwrap().persist(&mut tx).await.unwrap();
        retained.require_current(&mut tx).await.unwrap();
        sqlx::query("UPDATE finance_invoices SET updated_at=updated_at+1 WHERE id='bill-open' AND company_id='company'").execute(&mut *tx).await.unwrap();
        let error=retained.require_current(&mut tx).await.expect_err("changed invoice must invalidate retained effect");
        assert!(matches!(error,erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(ref e) if e.code=="PAYMENT_SOURCE_CHANGED"));
        tx.rollback().await.unwrap();
        let persisted:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM finance_payments WHERE id IN ('pay-drift-before','pay-drift-after')),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id IN ('pay-drift-before','pay-drift-after')),(SELECT updated_at FROM finance_invoices WHERE id='bill-open')").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(persisted,(0,0,0));
    }).await;
}

#[tokio::test]
async fn generic_payment_unlinked_prepare_persist_retain_and_replay() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping unlinked generic payment: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        let maker = actor("fixture-a");
        let id = "pay-unlinked-generic";
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let plan = prepare_generic_payment(
            &mut tx,
            &maker,
            id,
            &payment("payment", "", "supplier"),
            clock.as_ref(),
        )
        .await
        .unwrap();
        assert_eq!(plan.amount(), 1000);
        let first = plan.result().unwrap();
        assert_eq!(first["id"], id);
        assert_eq!(first["amount"], "10.00");
        assert_eq!(first["outstanding"], "10.00");
        assert_eq!(first["status"], "draft");
        assert_eq!(first["version"], 1);
        assert!(first.get("settlementInvoiceId").is_none());
        let retained = plan.persist(&mut tx).await.unwrap();
        retained.require_current(&mut tx).await.unwrap();
        assert_eq!(retained.result().unwrap(), first);
        sqlx::query("UPDATE finance_invoices SET updated_at=updated_at+1 WHERE id='bill-open' AND company_id='company'")
            .execute(&mut *tx)
            .await
            .unwrap();
        retained.require_current(&mut tx).await.unwrap();
        assert_eq!(retained.result().unwrap(), first);
        tx.commit().await.unwrap();
        let (status, amount): (String, i64) = sqlx::query_as(
            "SELECT status,amount_minor FROM finance_payments WHERE id=$1 AND company_id='company'",
        )
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((status.as_str(), amount), ("draft", 1000));
    })
    .await;
}

#[tokio::test]
async fn generic_payment_duplicate_confirm_with_different_amount_or_destination_cannot_double_settle()
{
    use erpx_finance_server::public::{
        FinanceCollation, JournalStatus, PgJournalPreparation, embedded_currency_rules,
        prepare_journal,
    };
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let clock = p.system.scenario.clock.clone();
        let id = "pay-duplicate-settle";
        let key = "confirm-duplicate-key";
        let releaser = actor("fixture-c");
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        prepare_generic_payment(
            &mut tx,
            &actor("fixture-a"),
            id,
            &payment("payment", "bill-open", "supplier"),
            clock.as_ref(),
        )
        .await
        .unwrap()
        .persist(&mut tx)
        .await
        .unwrap();
        let reviewer = actor("fixture-b");
        read_service_receipt_review(&mut tx, &reviewer, id)
            .await
            .unwrap()
            .apply(&mut tx, &reviewer, true, 1, false, false, clock.now().get())
            .await
            .unwrap();
        read_service_receipt_review(&mut tx, &releaser, id)
            .await
            .unwrap()
            .apply(&mut tx, &releaser, false, 2, false, false, clock.now().get())
            .await
            .unwrap();
        let confirm = prepare_service_receipt_confirm(
            &mut tx,
            &releaser,
            id,
            "bill-open",
            key,
            &ServiceReceiptConfirmInput {
                expected_version: 3,
                period_id: "period".into(),
                bank_transaction_id: "bankrow-payment".into(),
                bank_version: 1,
                bank_reference: "REF-DUP-SETTLE".into(),
                proof: "Reviewed the bank result".into(),
                fx_rate: None,
                fx_gain_account_id: None,
                fx_loss_account_id: None,
                allocations: vec![ServiceReceiptAllocationInput {
                    invoice_id: "bill-open".into(),
                    amount: "10.00".into(),
                }],
                attachment_set_ids: Vec::new(),
            },
            clock.as_ref(),
        )
        .await
        .unwrap();
        let rules = embedded_currency_rules().unwrap();
        let collation = FinanceCollation::english().unwrap();
        let mut authority = AllowJournal;
        let mut facts = PgJournalPreparation::new(
            &mut tx,
            &releaser,
            &mut authority,
            clock.as_ref(),
            &rules,
            &collation,
        )
        .unwrap();
        let primary = prepare_journal(
            &mut facts,
            &releaser,
            confirm.primary_draft(),
            &CommandKey::new(format!("{key}-journal")).unwrap(),
            JournalStatus::Posted,
        )
        .await
        .unwrap();
        let fx = match confirm.fx_draft() {
            Some(draft) => {
                let mut facts = PgJournalPreparation::new(
                    &mut tx,
                    &releaser,
                    &mut authority,
                    clock.as_ref(),
                    &rules,
                    &collation,
                )
                .unwrap();
                Some(
                    prepare_journal(
                        &mut facts,
                        &releaser,
                        draft,
                        &CommandKey::new(format!("{key}-fx")).unwrap(),
                        JournalStatus::Posted,
                    )
                    .await
                    .unwrap(),
                )
            }
            None => None,
        };
        let retained = confirm
            .apply(&mut tx, &primary, fx.as_ref(), clock.as_ref())
            .await
            .unwrap();
        flush_service_receipt_confirm_effects(&mut tx).await.unwrap();
        retained.require_finalized(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        for (retry_key, invoice, amount, bank_row) in [
            (key, "bill-open", "5.00", "bankrow-payment"),
            (key, "invoice-open", "10.00", "bankrow-receipt"),
            ("confirm-duplicate-other-key", "bill-open", "10.00", "bankrow-payment"),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            match prepare_service_receipt_confirm(
                &mut tx,
                &releaser,
                id,
                invoice,
                retry_key,
                &ServiceReceiptConfirmInput {
                    expected_version: 3,
                    period_id: "period".into(),
                    bank_transaction_id: bank_row.into(),
                    bank_version: 1,
                    bank_reference: "REF-DUP-RETRY".into(),
                    proof: "Reviewed the bank result".into(),
                    fx_rate: None,
                    fx_gain_account_id: None,
                    fx_loss_account_id: None,
                    allocations: vec![ServiceReceiptAllocationInput {
                        invoice_id: invoice.into(),
                        amount: amount.into(),
                    }],
                    attachment_set_ids: Vec::new(),
                },
                clock.as_ref(),
            )
            .await
            {
                Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    e,
                )) => assert_eq!(e.code, "PAYMENT_NOT_CONFIRMABLE"),
                Err(other) => panic!("expected business denial, got {other:?}"),
                Ok(_) => panic!("expected business denial, got success"),
            }
            tx.rollback().await.unwrap();
        }
        let (status, outstanding, version): (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_payments WHERE id=$1 AND company_id='company'",
        )
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((status.as_str(), outstanding, version), ("settled", 0, 4));
        let (allocations, amount): (i64, i64) = sqlx::query_as(
            "SELECT count(*)::bigint,coalesce(sum(amount_minor),0)::bigint FROM finance_allocations WHERE payment_id=$1 AND company_id='company'",
        )
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((allocations, amount), (1, 1000));
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type='payment' AND source_id=$1",
        )
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journals, 1);
        let (invoice_status, invoice_outstanding): (String, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor FROM finance_invoices WHERE id=$1 AND company_id='company'",
        )
        .bind("bill-open")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((invoice_status.as_str(), invoice_outstanding), ("paid", 0));
        let (other_status, other_outstanding): (String, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor FROM finance_invoices WHERE id=$1 AND company_id='company'",
        )
        .bind("invoice-open")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            (other_status.as_str(), other_outstanding),
            ("posted", 1000)
        );
        let (bank_status, matched_id): (String, String) = sqlx::query_as(
            "SELECT match_status,matched_id FROM finance_bank_transactions WHERE id=$1 AND company_id='company'",
        )
        .bind("bankrow-payment")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((bank_status.as_str(), matched_id.as_str()), ("matched", id));
        let other_bank: String = sqlx::query_scalar(
            "SELECT match_status FROM finance_bank_transactions WHERE id='bankrow-receipt' AND company_id='company'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(other_bank, "unmatched");
    })
    .await;
}
