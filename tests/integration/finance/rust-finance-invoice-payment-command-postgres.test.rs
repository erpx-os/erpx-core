#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_finance_server::public::finance_invoice_command::{
    CreateInvoiceDraftParams, InvoiceCommandActor, InvoiceCommandFacts, InvoiceDraftResult,
    InvoiceInput, create_invoice_draft, lock_finance_invoice_command_sources,
};
use erpx_finance_server::public::finance_payment_command::{
    PaymentCommandActor, PaymentCommandFacts, PaymentCreateResult, PaymentInput, create_payment,
    lock_finance_payment_command_sources,
};
use erpx_finance_server::public::finance_starter_command::{
    FinanceStarterInput, FinanceStarterResult, StarterCommandActor, StarterCommandFacts,
    StarterOrganizationPort, create_finance_starter, lock_finance_starter_command_sources,
};
use erpx_finance_server::public::money_snapshot::lock_money_snapshot_sources;
use erpx_platform_composition::finance_starter_command::PgStarterOrganization;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock as _, CommandKey};
use sqlx::Connection as _;

const AR: &str = "starter-chart-company-1200";
const BANK: &str = "starter-chart-company-1100";
const REV: &str = "starter-chart-company-4100";

fn lease() {
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|url| !url.trim().is_empty()),
        "leased PostgreSQL required: ERPX_TEST_ADMIN_URL must be set"
    );
}

fn inv_actor() -> InvoiceCommandActor {
    InvoiceCommandActor {
        user_id: "fixture-a".to_owned(),
        assignment_id: "finance-fixture-a".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn pay_actor() -> PaymentCommandActor {
    PaymentCommandActor {
        user_id: "fixture-a".to_owned(),
        assignment_id: "finance-fixture-a".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn facts() -> (InvoiceCommandFacts, PaymentCommandFacts) {
    (
        InvoiceCommandFacts {
            has_write_permission: true,
            purchased: true,
            enforcement_disabled: false,
        },
        PaymentCommandFacts {
            has_write_permission: true,
            purchased: true,
            enforcement_disabled: false,
        },
    )
}

async fn starter(p: &review::Prepared) -> FinanceStarterResult {
    let actor = StarterCommandActor {
        user_id: "fixture-a".to_owned(),
        assignment_id: "finance-fixture-a".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    };
    let input = FinanceStarterInput {
        expected_version: 0,
        preset: "thai_services_v1".to_owned(),
        name: "Starter Books".to_owned(),
        first_month: "2026-01".to_owned(),
        organization_dimensions: Some(false),
        reason: "Opening the Company books for January".to_owned(),
    };
    let facts = StarterCommandFacts {
        has_write_permission: true,
        company_scoped: true,
        purchased: true,
        enforcement_disabled: false,
    };
    let organization = PgStarterOrganization;
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_starter_command_sources(&mut *tx).await.unwrap();
    assert!(
        organization
            .lock_company(&mut *tx, "company")
            .await
            .unwrap(),
        "starter_stage_lock_company"
    );
    let result = create_finance_starter(
        &mut *tx,
        &actor,
        &facts,
        &organization,
        &CommandKey::new("starter-cmd-0001").unwrap(),
        &input,
        p.system.scenario.clock.now().get(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    result
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at)VALUES('company','THB',2,'fixture-a',0);\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note)VALUES('cmd-fx-thb','company','THB','2026-01-01',2,'fixture-a',1,'command proof');\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES('cmd-customer','company','customer','CUS-CMD','Command customer','THB','active',1,0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn inv_input(number: &str) -> InvoiceInput {
    InvoiceInput {
        party_id: "cmd-customer".to_owned(),
        kind: "receivable".to_owned(),
        invoice_number: number.to_owned(),
        invoice_date: "2026-01-15".to_owned(),
        due_date: "2026-02-15".to_owned(),
        currency: "THB".to_owned(),
        subtotal: "100.00".to_owned(),
        debit_account_id: AR.to_owned(),
        credit_account_id: REV.to_owned(),
        ..Default::default()
    }
}

fn pay_input(amount: &str) -> PaymentInput {
    PaymentInput {
        party_id: Some("cmd-customer".to_owned()),
        kind: "receipt".to_owned(),
        payment_number: "RC-CMD-1".to_owned(),
        payment_date: "2026-01-15".to_owned(),
        currency: "THB".to_owned(),
        amount: amount.to_owned(),
        bank_account: Some(BANK.to_owned()),
        ..Default::default()
    }
}

type CmdResult<T> = Result<T, PgTransactionError<BusinessError>>;

async fn invoice(
    p: &review::Prepared,
    key: &str,
    input: &InvoiceInput,
) -> CmdResult<InvoiceDraftResult> {
    let (inv_facts, _) = facts();
    invoice_with_facts(p, key, input, &inv_facts).await
}

async fn invoice_with_facts(
    p: &review::Prepared,
    key: &str,
    input: &InvoiceInput,
    inv_facts: &InvoiceCommandFacts,
) -> CmdResult<InvoiceDraftResult> {
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_invoice_command_sources(&mut *tx).await.unwrap();
    lock_money_snapshot_sources(&mut *tx).await.unwrap();
    let result = create_invoice_draft(
        &mut *tx,
        CreateInvoiceDraftParams {
            actor: &inv_actor(),
            facts: inv_facts,
            command: &CommandKey::new(key).unwrap(),
            existing_id: None,
            input,
            now: p.system.scenario.clock.now().get(),
            ai_port: None,
        },
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn payment(
    p: &review::Prepared,
    key: &str,
    input: &PaymentInput,
) -> CmdResult<PaymentCreateResult> {
    let (_, pay_facts) = facts();
    payment_with_facts(p, key, input, &pay_facts).await
}

async fn payment_with_facts(
    p: &review::Prepared,
    key: &str,
    input: &PaymentInput,
    pay_facts: &PaymentCommandFacts,
) -> CmdResult<PaymentCreateResult> {
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_payment_command_sources(&mut *tx).await.unwrap();
    lock_money_snapshot_sources(&mut *tx).await.unwrap();
    let result = create_payment(
        &mut *tx,
        &pay_actor(),
        pay_facts,
        &CommandKey::new(key).unwrap(),
        input,
        p.system.scenario.clock.now().get(),
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn denied<T>(result: &CmdResult<T>, code: &str) {
    match result {
        Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code),
        _ => panic!("expected {code}"),
    }
}

async fn count(p: &review::Prepared, sql: &'static str, key: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(key)
        .fetch_one(p.pool.raw())
        .await
        .unwrap()
}

async fn count_all(p: &review::Prepared, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(p.pool.raw())
        .await
        .unwrap()
}

async fn assert_no_writes(p: &review::Prepared, key: &str, invoices: i64, payments: i64) {
    assert_eq!(
        count_all(
            &p,
            "SELECT count(*) FROM finance_invoices WHERE company_id='company'"
        )
        .await,
        invoices
    );
    assert_eq!(
        count_all(
            &p,
            "SELECT count(*) FROM finance_payments WHERE company_id='company'"
        )
        .await,
        payments
    );
    assert_eq!(
        count(p, "SELECT count(*) FROM command_receipts WHERE command_id=$1", key).await,
        0
    );
    assert_eq!(
        count(p, "SELECT count(*) FROM audit_events WHERE command_id=$1", key).await,
        0
    );
    assert_eq!(
        count(p, "SELECT count(*) FROM outbox_events WHERE command_id=$1", key).await,
        0
    );
    assert_eq!(
        count_all(
            &p,
            "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_invoice'"
        )
        .await,
        invoices
    );
    assert_eq!(
        count_all(
            &p,
            "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment'"
        )
        .await,
        payments
    );
}

async fn check_receipt(p: &review::Prepared, key: &str, operation: &str, record_id: &str) {
    let pool = p.pool.raw();
    let receipt: (String, String, String) = sqlx::query_as(
        "SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        receipt,
        (
            operation.to_owned(),
            "fixture-a".to_owned(),
            record_id.to_owned()
        )
    );
    let audit: (String, String, String, String) = sqlx::query_as(
        "SELECT actor_id,assignment_id,action,record_id FROM audit_events WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        (
            "fixture-a".to_owned(),
            "finance-fixture-a".to_owned(),
            operation.to_owned(),
            record_id.to_owned()
        )
    );
    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
    )
    .bind(key)
    .bind(operation)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(outbox, 1);
}

#[tokio::test]
async fn invoice_and_payment_commands_write_receipts_and_replay_without_extra_rows() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let started = starter(&p).await;
        assert_eq!(started.id, "starter-chart-company");
        assert_eq!(started.account_count, 23);
        seed(&p.pool).await;

        let created = invoice(&p, "inv-cmd-0001", &inv_input("INV-CMD-1"))
            .await
            .unwrap();
        assert_eq!(created.id, "invoice-inv-cmd-0001");
        assert_eq!(created.total, "100.00");
        assert_eq!(created.outstanding, "100.00");
        assert_eq!(created.status, "draft");
        assert_eq!(created.version, 1);
        let row: (String, String, String, String, i64, i64, String, String, String, String) =
            sqlx::query_as(
                "SELECT party_id,kind,invoice_number,currency,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,created_by FROM finance_invoices WHERE id=$1 AND company_id='company'",
            )
            .bind(&created.id)
            .fetch_one(p.pool.raw())
            .await
            .unwrap();
        assert_eq!(
            row,
            (
                "cmd-customer".to_owned(),
                "receivable".to_owned(),
                "INV-CMD-1".to_owned(),
                "THB".to_owned(),
                10000,
                10000,
                AR.to_owned(),
                REV.to_owned(),
                "draft".to_owned(),
                "fixture-a".to_owned()
            )
        );
        check_receipt(&p, "inv-cmd-0001", "finance.invoice.create", &created.id).await;
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_invoice' AND source_id=$1",
                &created.id
            )
            .await,
            1
        );

        let replayed = invoice(&p, "inv-cmd-0001", &inv_input("INV-CMD-1"))
            .await
            .unwrap();
        assert_eq!(replayed, created);
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_invoices WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "inv-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                "inv-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_invoice' AND source_id=$1",
                &created.id
            )
            .await,
            1
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
        )
        .bind("inv-cmd-0001")
        .bind("finance.invoice.create")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        let conflict = invoice(&p, "inv-cmd-0001", &inv_input("INV-CMD-2")).await;
        denied(&conflict, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_invoices WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "inv-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                "inv-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_invoice' AND source_id=$1",
                &created.id
            )
            .await,
            1
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
        )
        .bind("inv-cmd-0001")
        .bind("finance.invoice.create")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        let paid = payment(&p, "pay-cmd-0001", &pay_input("100.00"))
            .await
            .unwrap();
        assert!(paid.id.starts_with("pay-"), "payment id: {}", paid.id);
        assert_eq!(paid.amount, "100.00");
        assert_eq!(paid.outstanding, "100.00");
        assert_eq!(paid.status, "draft");
        assert_eq!(paid.version, 1);
        assert_eq!(paid.settlement_invoice_id, None);
        let row: (String, String, String, String, i64, i64, String, String, String) =
            sqlx::query_as(
                "SELECT party_id,kind,payment_number,currency,amount_minor,outstanding_minor,bank_account,status,created_by FROM finance_payments WHERE id=$1 AND company_id='company'",
            )
            .bind(&paid.id)
            .fetch_one(p.pool.raw())
            .await
            .unwrap();
        assert_eq!(
            row,
            (
                "cmd-customer".to_owned(),
                "receipt".to_owned(),
                "RC-CMD-1".to_owned(),
                "THB".to_owned(),
                10000,
                10000,
                BANK.to_owned(),
                "draft".to_owned(),
                "fixture-a".to_owned()
            )
        );
        check_receipt(&p, "pay-cmd-0001", "finance.payment.create", "pay-cmd-0001").await;
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment' AND source_id=$1",
                &paid.id
            )
            .await,
            1
        );

        let paid_again = payment(&p, "pay-cmd-0001", &pay_input("100.00"))
            .await
            .unwrap();
        assert_eq!(paid_again, paid);
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "pay-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                "pay-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment' AND source_id=$1",
                &paid.id
            )
            .await,
            1
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
        )
        .bind("pay-cmd-0001")
        .bind("finance.payment.create")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        let pay_conflict = payment(&p, "pay-cmd-0001", &pay_input("90.00")).await;
        denied(&pay_conflict, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "pay-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                "pay-cmd-0001"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment' AND source_id=$1",
                &paid.id
            )
            .await,
            1
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
        )
        .bind("pay-cmd-0001")
        .bind("finance.payment.create")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        let denied_inv_facts = InvoiceCommandFacts {
            has_write_permission: false,
            purchased: true,
            enforcement_disabled: false,
        };
        let denied_inv = invoice_with_facts(
            &p,
            "inv-cmd-denied-0001",
            &inv_input("INV-CMD-DENIED"),
            &denied_inv_facts,
        )
        .await;
        denied(&denied_inv, "PERMISSION_REQUIRED");
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_invoices WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "inv-cmd-denied-0001"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                "inv-cmd-denied-0001"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_invoice' AND source_id=$1",
                "invoice-inv-cmd-denied-0001"
            )
            .await,
            0
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        )
        .bind("inv-cmd-denied-0001")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);

        let denied_pay_facts = PaymentCommandFacts {
            has_write_permission: false,
            purchased: true,
            enforcement_disabled: false,
        };
        let denied_pay = payment_with_facts(
            &p,
            "pay-cmd-denied-0001",
            &pay_input("100.00"),
            &denied_pay_facts,
        )
        .await;
        denied(&denied_pay, "PERMISSION_REQUIRED");
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "pay-cmd-denied-0001"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                "pay-cmd-denied-0001"
            )
            .await,
            0
        );
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment'"
            )
            .await,
            1
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        )
        .bind("pay-cmd-denied-0001")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);

        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('xco-chart','company-2','Foreign chart','THB','fixture-a',0,0);\
             INSERT INTO finance_accounts(id,company_id,chart_id,code,name,currency,status,category,control_kind,created_at,updated_at)VALUES('xco-ar','company-2','xco-chart','1200','Foreign receivable','THB','active','asset','receivable',0,0),('xco-rev','company-2','xco-chart','4100','Foreign revenue','THB','active','revenue','none',0,0),('xco-bank','company-2','xco-chart','1100','Foreign bank','THB','active','asset','bank',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES('xco-customer','company-2','customer','CUS-XCO','Foreign customer','THB','active',1,0,0)",
        )
        .execute(p.pool.raw())
        .await
        .unwrap();

        let mut inv_party = inv_input("INV-CMD-XCO-PARTY");
        inv_party.party_id = "xco-customer".to_owned();
        let inv_party_r = invoice(&p, "inv-cmd-xco-party-001", &inv_party).await;
        denied(&inv_party_r, "PARTY_INVALID");
        assert_no_writes(&p, "inv-cmd-xco-party-001", 1, 1).await;

        let mut inv_acct = inv_input("INV-CMD-XCO-ACCT");
        inv_acct.debit_account_id = "xco-ar".to_owned();
        let inv_acct_r = invoice(&p, "inv-cmd-xco-acct-001", &inv_acct).await;
        denied(&inv_acct_r, "ACCOUNT_INVALID");
        assert_no_writes(&p, "inv-cmd-xco-acct-001", 1, 1).await;

        let mut pay_party = pay_input("100.00");
        pay_party.party_id = Some("xco-customer".to_owned());
        pay_party.payment_number = "RC-CMD-XCO-PARTY".to_owned();
        let pay_party_r = payment(&p, "pay-cmd-xco-party-001", &pay_party).await;
        denied(&pay_party_r, "FINANCE_PAYMENT_COMMAND_UNAVAILABLE");
        assert_no_writes(&p, "pay-cmd-xco-party-001", 1, 1).await;

        let mut pay_bank = pay_input("100.00");
        pay_bank.bank_account = Some("xco-bank".to_owned());
        pay_bank.payment_number = "RC-CMD-XCO-BANK".to_owned();
        let pay_bank_r = payment(&p, "pay-cmd-xco-bank-001", &pay_bank).await;
        denied(&pay_bank_r, "FINANCE_PAYMENT_COMMAND_UNAVAILABLE");
        assert_no_writes(&p, "pay-cmd-xco-bank-001", 1, 1).await;
    })
    .await;
}

#[tokio::test]
async fn payment_create_late_outbox_rolls_back_then_retry_replays_exactly_once() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let _ = starter(&p).await;
        seed(&p.pool).await;
        let mut input = pay_input("100.00");
        input.payment_number = "RC-CMD-ROLLBACK-1".to_owned();
        let key = "pay-cmd-rollback-001";
        assert_no_writes(&p, key, 0, 0).await;
        sqlx::raw_sql(
            "CREATE SEQUENCE payment_create_outbox_fault_seen; \
             CREATE FUNCTION payment_create_outbox_fault() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN PERFORM nextval('payment_create_outbox_fault_seen'); \
             RAISE EXCEPTION 'PAYMENT_CREATE_LATE_OUTBOX_FAULT' USING ERRCODE='23514'; \
             RETURN NULL; END; $$; \
             CREATE TRIGGER payment_create_outbox_fault AFTER INSERT ON outbox_events \
             FOR EACH ROW WHEN (NEW.event_type='finance.payment.create' AND NEW.command_id='pay-cmd-rollback-001') \
             EXECUTE FUNCTION payment_create_outbox_fault()",
        )
        .execute(p.pool.raw())
        .await
        .unwrap();
        let failed = payment(&p, key, &input).await;
        assert!(failed.is_err(), "late outbox fault must fail create_payment");
        let reached: bool =
            sqlx::query_scalar("SELECT is_called FROM payment_create_outbox_fault_seen")
                .fetch_one(p.pool.raw())
                .await
                .unwrap();
        assert!(reached, "payment-create outbox trigger never fired");
        sqlx::raw_sql(
            "DROP TRIGGER payment_create_outbox_fault ON outbox_events; \
             DROP FUNCTION payment_create_outbox_fault(); DROP SEQUENCE payment_create_outbox_fault_seen",
        )
        .execute(p.pool.raw())
        .await
        .unwrap();
        assert_no_writes(&p, key, 0, 0).await;
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_payments WHERE payment_number=$1",
                "RC-CMD-ROLLBACK-1"
            )
            .await,
            0
        );
        let paid = payment(&p, key, &input).await.unwrap();
        assert_eq!(paid.amount, "100.00");
        assert_eq!(paid.status, "draft");
        assert_eq!(paid.version, 1);
        check_receipt(&p, key, "finance.payment.create", key).await;
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_payments WHERE payment_number=$1",
                "RC-CMD-ROLLBACK-1"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment' AND source_id=$1 AND amount_kind='requested'",
                &paid.id
            )
            .await,
            1
        );
        let replayed = payment(&p, key, &input).await.unwrap();
        assert_eq!(replayed, paid);
        assert_eq!(
            count_all(
                &p,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_payments WHERE payment_number=$1",
                "RC-CMD-ROLLBACK-1"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company' AND source_type='finance_payment' AND source_id=$1 AND amount_kind='requested'",
                &paid.id
            )
            .await,
            1
        );
        check_receipt(&p, key, "finance.payment.create", key).await;
    })
    .await;
}
