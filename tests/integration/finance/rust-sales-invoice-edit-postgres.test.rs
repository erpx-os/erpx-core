//! Actual native standalone sales-invoice edit/void over leased PostgreSQL,
//! current Account/IAM authority and the caller's command receipts.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_finance_server::public::sales_invoice_create::{
    SalesInvoiceCommandActor, SalesInvoiceCreateInput, SalesInvoiceCreateLine,
};
use erpx_finance_server::public::sales_invoice_edit::{
    SalesInvoiceEditInput, SalesInvoiceEditLine, SalesInvoiceVoidInput, void_sales_invoice,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::finance_journal_detail::*;
use erpx_platform_composition::finance_journal_detail_http::*;
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{Clock, CommandKey, CompanyId, HoldingId};
use facts::{Prepared, account, setup};
use std::sync::Arc;
use tower::ServiceExt;

fn service(p: &Prepared) -> FinanceJournalDetailService<facts::TestClock> {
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

fn owned_maker(
    p: &Prepared,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, erpx_platform_shared_server::public::BusinessError>
+ Send
+ 'static {
    let request = p.maker_selection.clone();
    move || Ok(request)
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('vat','company','chart','2200','Output VAT','liability','THB',0,'none','active',1,0,0) ON CONFLICT DO NOTHING;\
         UPDATE finance_accounts SET currency='THB' WHERE company_id='company' AND id='sales';\
         INSERT INTO finance_sales_defaults(id,company_id,chart_id,currency,receivable_account_id,revenue_account_id,tax_account_id,status,reason,created_by,reviewed_by,review_reason,version,created_at,updated_at)VALUES\
         ('sales-defaults-1','company','chart','THB','ar','sales','vat','approved','Approved sales accounts for native invoice editing','fixture-a','fixture-b','Independent review of the sales accounts',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('sales-customer','company','customer','SAL-C','Native sales customer','THB','active',1,0,0),\
         ('sales-customer-2','company','customer','SAL-D','Second sales customer','THB','active',1,0,0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn create_input() -> SalesInvoiceCreateInput {
    SalesInvoiceCreateInput {
        party_id: "sales-customer".into(),
        invoice_date: "2026-01-02".into(),
        due_date: "2026-01-31".into(),
        currency: "THB".into(),
        completion_confirmed: true,
        completion_note: "Customer accepted the completed installation".into(),
        lines: vec![
            SalesInvoiceCreateLine {
                description: "Installation".into(),
                quantity: "2".into(),
                unit_price: "100.00".into(),
                tax_bps: 700,
            },
            SalesInvoiceCreateLine {
                description: "On-site training".into(),
                quantity: "1.5".into(),
                unit_price: "80.00".into(),
                tax_bps: 700,
            },
        ],
    }
}

fn edit_input() -> SalesInvoiceEditInput {
    SalesInvoiceEditInput {
        kind: "receivable".into(),
        party_id: "sales-customer-2".into(),
        invoice_number: "INV-2026-000001".into(),
        invoice_date: "2026-01-03".into(),
        due_date: "2026-02-02".into(),
        currency: "THB".into(),
        subtotal: "250.00".into(),
        tax: "17.50".into(),
        debit_account_id: "ar".into(),
        credit_account_id: "sales".into(),
        tax_account_id: Some("vat".into()),
        expected_version: 1,
        lines: Some(vec![
            SalesInvoiceEditLine {
                description: "Revised installation".into(),
                quantity: "1".into(),
                unit_price: "200.00".into(),
                tax_bps: 700,
                account_id: "sales".into(),
                tax_account_id: None,
            },
            SalesInvoiceEditLine {
                description: "Follow-up visit".into(),
                quantity: "0.5".into(),
                unit_price: "100.00".into(),
                tax_bps: 700,
                account_id: "sales".into(),
                tax_account_id: None,
            },
        ]),
    }
}

#[tokio::test]
async fn sales_invoice_edit_writes_revision_money_and_receipt() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        assert_eq!(created.data.id, "invoice-sales-create-0001-invoice");
        assert_eq!(created.data.version, 1);
        {
            use sqlx::Row;
            let row = sqlx::query("SELECT version,status,kind,source_type,line_mode FROM finance_invoices WHERE id=$1")
                .bind(&created.data.id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            eprintln!("DEBUG_INVOICE version={:?} status={:?} kind={:?} source={:?} line_mode={:?}",
                row.try_get::<i64,_>("version").ok(), row.try_get::<String,_>("status").ok(),
                row.try_get::<String,_>("kind").ok(), row.try_get::<Option<String>,_>("source_type").ok(),
                row.try_get::<String,_>("line_mode").ok());
        }

        let key = "sales-edit-0001";
        let edited = service(&p)
            .edit_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                edit_input(),
            )
            .await
            .unwrap()
            .expect("native sales invoice is editable");
        assert_eq!(edited.data.id, created.data.id);
        assert_eq!(edited.data.total, "267.50");
        assert_eq!(edited.data.outstanding, "267.50");
        assert_eq!(edited.data.status, "draft");
        assert_eq!(edited.data.version, 2);

        let invoice = sqlx::query(
            "SELECT party_id,invoice_number,invoice_date,due_date,subtotal_minor,tax_minor,\
             total_minor,outstanding_minor,status,version,line_mode,line_revision \
             FROM finance_invoices WHERE id=$1 AND company_id='company'",
        )
        .bind(&created.data.id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        use sqlx::Row;
        assert_eq!(invoice.try_get::<String, _>("party_id").unwrap(), "sales-customer-2");
        assert_eq!(invoice.try_get::<String, _>("invoice_number").unwrap(), "INV-2026-000001");
        assert_eq!(invoice.try_get::<String, _>("invoice_date").unwrap(), "2026-01-03");
        assert_eq!(invoice.try_get::<i64, _>("subtotal_minor").unwrap(), 25_000);
        assert_eq!(invoice.try_get::<i64, _>("tax_minor").unwrap(), 1_750);
        assert_eq!(invoice.try_get::<i64, _>("total_minor").unwrap(), 26_750);
        assert_eq!(invoice.try_get::<i64, _>("version").unwrap(), 2);
        assert_eq!(invoice.try_get::<String, _>("line_mode").unwrap(), "native_lines");
        assert_eq!(invoice.try_get::<i64, _>("line_revision").unwrap(), 2);

        let lines = sqlx::query(
            "SELECT source_version,ordinal,description,quantity_millis,subtotal_minor,tax_minor,\
             origin_kind FROM finance_invoice_line_versions WHERE invoice_id=$1 \
             ORDER BY source_version,ordinal",
        )
        .bind(&created.data.id)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[2].try_get::<i64, _>("source_version").unwrap(), 2);
        assert_eq!(lines[2].try_get::<String, _>("description").unwrap(), "Revised installation");
        assert_eq!(lines[2].try_get::<i64, _>("quantity_millis").unwrap(), 1_000);
        assert_eq!(lines[2].try_get::<i64, _>("subtotal_minor").unwrap(), 20_000);
        assert_eq!(lines[3].try_get::<String, _>("description").unwrap(), "Follow-up visit");
        assert_eq!(lines[3].try_get::<i64, _>("quantity_millis").unwrap(), 500);
        assert_eq!(lines[3].try_get::<i64, _>("tax_minor").unwrap(), 350);

        let money = sqlx::query(
            "SELECT amount_units::text,usd_units::text,currency_scale \
             FROM money_transaction_snapshots WHERE company_id='company' \
             AND source_type='finance_invoice' AND source_id=$1 AND amount_kind='draft:v2'",
        )
        .bind(&created.data.id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(money.try_get::<String, _>("amount_units").unwrap(), "26750");
        assert_eq!(money.try_get::<i16, _>("currency_scale").unwrap(), 2);
        let old_money: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM money_transaction_snapshots WHERE source_id=$1 \
             AND amount_kind='draft:v1'",
        )
        .bind(&created.data.id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(old_money, 1);

        let receipt = sqlx::query(
            "SELECT operation,record_id FROM command_receipts WHERE command_id=$1",
        )
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt.try_get::<String, _>("operation").unwrap(), "finance.invoice.update");
        assert_eq!(receipt.try_get::<String, _>("record_id").unwrap(), created.data.id);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE command_id=$1 AND action='finance.invoice.update'",
        )
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 1);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type='finance.invoice.update'",
        )
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        // Exact replay returns the retained result and does not add a revision.
        let replay = service(&p)
            .edit_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                edit_input(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(replay.data.version, 2);
        let revisions: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT source_version) FROM finance_invoice_line_versions WHERE invoice_id=$1",
        )
        .bind(&created.data.id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(revisions, 2);

        // A different request under the same key is an idempotency conflict.
        let mut changed = edit_input();
        changed.due_date = "2026-02-03".into();
        match service(&p)
            .edit_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                changed,
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            }
            other => panic!("different request must conflict: {other:?}"),
        }

        // A stale expected version is a conflict.
        match service(&p)
            .edit_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-edit-stale-0001").unwrap(),
                created.data.id.clone(),
                edit_input(),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "VERSION_CONFLICT");
            }
            other => panic!("stale version must conflict: {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn sales_invoice_void_writes_terminal_state_and_rejects_stale_versions() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-void-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let key = "sales-void-0001";
        let voided = service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
            .unwrap()
            .expect("native sales invoice is voidable");
        assert_eq!(voided.data.id, created.data.id);
        assert_eq!(voided.data.status, "voided");
        assert_eq!(voided.data.version, 2);

        let invoice = sqlx::query(
            "SELECT status,outstanding_minor,version FROM finance_invoices WHERE id=$1",
        )
        .bind(&created.data.id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        use sqlx::Row;
        assert_eq!(invoice.try_get::<String, _>("status").unwrap(), "voided");
        assert_eq!(invoice.try_get::<i64, _>("outstanding_minor").unwrap(), 0);
        assert_eq!(invoice.try_get::<i64, _>("version").unwrap(), 2);

        let receipt = sqlx::query("SELECT operation FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(
            receipt.try_get::<String, _>("operation").unwrap(),
            "finance.invoice.void"
        );

        let replay = service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(replay.data.version, 2);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                .bind(key)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(receipts, 1);

        match service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 2,
                },
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            }
            other => panic!("changed void request must conflict: {other:?}"),
        }
        let version: i64 = sqlx::query_scalar("SELECT version FROM finance_invoices WHERE id=$1")
            .bind(&created.data.id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(version, 2);

        let foreign_created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-void-foreign-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let mut foreign = p.maker_selection.clone();
        foreign.company_id = CompanyId::new("company-foreign").unwrap();
        match service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                move || Ok(foreign),
                CommandKey::new("sales-void-foreign-0001").unwrap(),
                foreign_created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "JOURNAL_NOT_FOUND");
            }
            other => panic!("foreign-company void must be rejected: {other:?}"),
        }
        let foreign_row = sqlx::query("SELECT status,version FROM finance_invoices WHERE id=$1")
            .bind(&foreign_created.data.id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(foreign_row.try_get::<String, _>("status").unwrap(), "draft");
        assert_eq!(foreign_row.try_get::<i64, _>("version").unwrap(), 1);

        match service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-void-stale-0001").unwrap(),
                created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "VERSION_CONFLICT");
            }
            other => panic!("stale void must conflict: {other:?}"),
        }

        let unknown = service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-void-unknown-0001").unwrap(),
                "invoice-missing".into(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
            .unwrap();
        assert!(unknown.is_none());
    })
    .await;
}

#[tokio::test]
async fn sales_invoice_edit_supports_whole_document_and_rejects_other_owners() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::raw_sql(
            "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at,base_total_minor,base_outstanding_minor,source_type,line_mode,line_revision)VALUES\
             ('invoice-whole-document','company','sales-customer','receivable','INV-WD-1','2026-01-02','2026-01-31','THB',10000,0,10000,10000,'ar','sales','draft',1,'fixture-a',0,0,0,0,'standalone','whole_document',1),\
             ('invoice-payable','company','sales-customer','payable','BILL-WD-1','2026-01-02','2026-01-31','THB',10000,0,10000,10000,'sales','ar','draft',1,'fixture-a',0,0,0,0,'standalone','whole_document',1) ON CONFLICT DO NOTHING;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let whole = service(&p)
            .edit_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-edit-whole-0001").unwrap(),
                "invoice-whole-document".into(),
                SalesInvoiceEditInput {
                    kind: "receivable".into(),
                    party_id: "sales-customer".into(),
                    invoice_number: "INV-WD-1".into(),
                    invoice_date: "2026-01-02".into(),
                    due_date: "2026-01-31".into(),
                    currency: "THB".into(),
                    subtotal: "120.00".into(),
                    tax: "0.00".into(),
                    debit_account_id: "ar".into(),
                    credit_account_id: "sales".into(),
                    tax_account_id: None,
                    expected_version: 1,
                    lines: None,
                },
            )
            .await
            .unwrap()
            .expect("whole-document invoice is editable");
        assert_eq!(whole.data.total, "120.00");
        assert_eq!(whole.data.version, 2);
        let row = sqlx::query(
            "SELECT description,quantity_millis,origin_kind,subtotal_minor \
             FROM finance_invoice_line_versions WHERE invoice_id='invoice-whole-document' \
             AND source_version=2",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        use sqlx::Row;
        assert_eq!(row.try_get::<String, _>("description").unwrap(), "Whole document INV-WD-1");
        assert!(row.try_get::<Option<i64>, _>("quantity_millis").unwrap().is_none());
        assert_eq!(row.try_get::<String, _>("origin_kind").unwrap(), "historical_header");

        let payable = service(&p)
            .edit_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-edit-payable-0001").unwrap(),
                "invoice-payable".into(),
                SalesInvoiceEditInput {
                    kind: "receivable".into(),
                    party_id: "sales-customer".into(),
                    invoice_number: "BILL-WD-1".into(),
                    invoice_date: "2026-01-02".into(),
                    due_date: "2026-01-31".into(),
                    currency: "THB".into(),
                    subtotal: "120.00".into(),
                    tax: "0.00".into(),
                    debit_account_id: "ar".into(),
                    credit_account_id: "sales".into(),
                    tax_account_id: None,
                    expected_version: 1,
                    lines: None,
                },
            )
            .await
            .unwrap();
        assert!(payable.is_none());
    })
    .await;
}

#[tokio::test]
async fn sales_invoice_edit_and_void_http_routes_accept_real_session_and_key() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        seed(&p.system.holdings[0]).await;
        let app = finance_journal_read_router(
            Arc::new(account::fixture::account::policy()),
            account::fixture::account::holding_registry(),
            Arc::new(FinanceJournalReadScopeHeaders),
            vec![FinanceJournalReadTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                service: Arc::new(service(&p)),
            }],
        )
        .unwrap();
        let created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-http-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let edit = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/holdings/acme/finance/invoices/{}",
                created.data.id
            ))
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", "sales-http-edit-0001")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::from(serde_json::to_vec(&edit_input()).unwrap()))
            .unwrap();
        let response = app.clone().oneshot(edit).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["version"], 2);
        assert_eq!(value["data"]["total"], "267.50");

        let void = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/holdings/acme/finance/invoices/{}/void",
                created.data.id
            ))
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", "sales-http-void-0001")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::from(r#"{"expectedVersion":2}"#))
            .unwrap();
        let response = app.clone().oneshot(void).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let missing = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/holdings/acme/finance/invoices/{}",
                created.data.id
            ))
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::from(serde_json::to_vec(&edit_input()).unwrap()))
            .unwrap();
        assert_eq!(
            app.oneshot(missing).await.unwrap().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    })
    .await;
}

fn fin638_actor(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> SalesInvoiceCommandActor {
    SalesInvoiceCommandActor {
        user_id: "fixture-a".into(),
        assignment_id: "fin638-assignment".into(),
        role: "custom_finance_review".into(),
        session_id: "fin638-session".into(),
        revision: 7,
        assignment_version: 3,
        company_id: company_id.into(),
        branch_id: branch_id.map(str::to_owned),
        department_id: department_id.map(str::to_owned),
        scope_kind: "holding".into(),
        scope_node_id: String::new(),
        iam_json: "{}".into(),
    }
}

async fn fin638_receipts(pool: &DatabasePool, key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn fin638_invoice(pool: &DatabasePool, id: &str) -> (String, i64, i64) {
    let row =
        sqlx::query("SELECT status,version,outstanding_minor FROM finance_invoices WHERE id=$1")
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
    use sqlx::Row;
    (
        row.try_get::<String, _>("status").unwrap(),
        row.try_get::<i64, _>("version").unwrap(),
        row.try_get::<i64, _>("outstanding_minor").unwrap(),
    )
}

#[tokio::test]
async fn sales_invoice_void_rejects_unscoped_actor_and_non_standalone_without_effects() {
    account::with_system(|system| async move {
        use sqlx::Connection as _;
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("fin638-f1-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let before = fin638_invoice(pool, &created.data.id).await;
        for (key, actor) in [
            (
                "fin638-f1-branch-0001",
                fin638_actor("company", Some("fin638-branch"), None),
            ),
            (
                "fin638-f1-dept-0001",
                fin638_actor("company", None, Some("fin638-department")),
            ),
            ("fin638-f1-nocompany-001", fin638_actor("", None, None)),
        ] {
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let result = void_sales_invoice(
                &mut tx,
                &actor,
                &CommandKey::new(key).unwrap(),
                &created.data.id,
                &SalesInvoiceVoidInput {
                    expected_version: 1,
                },
                0,
            )
            .await;
            tx.rollback().await.unwrap();
            match result {
                Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    error,
                )) => {
                    assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED", "{key}");
                }
                other => panic!("unscoped void must be forbidden: {other:?}"),
            }
            assert_eq!(
                fin638_invoice(pool, &created.data.id).await,
                before,
                "{key}"
            );
            assert_eq!(fin638_receipts(pool, key).await, 0, "{key}");
        }

        sqlx::raw_sql(
            "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at,base_total_minor,base_outstanding_minor,source_type,line_mode,line_revision)VALUES\
             ('fin638-payable','company','sales-customer','payable','BILL-F638-1','2026-01-02','2026-01-31','THB',10000,0,10000,10000,'sales','ar','draft',1,'fixture-a',0,0,0,0,'standalone','whole_document',1),\
             ('fin638-nonstandalone','company','sales-customer','receivable','INV-F638-1','2026-01-02','2026-01-31','THB',10000,0,10000,10000,'ar','sales','draft',1,'fixture-a',0,0,0,0,'service','whole_document',1) ON CONFLICT DO NOTHING;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for (key, id) in [
            ("fin638-f3-payable-0001", "fin638-payable"),
            ("fin638-f3-nonstand-0001", "fin638-nonstandalone"),
        ] {
            let result = service(&p)
                .void_sales_invoice(
                    "acme.example.test",
                    p.maker.clone(),
                    owned_maker(&p),
                    CommandKey::new(key).unwrap(),
                    id.into(),
                    SalesInvoiceVoidInput {
                        expected_version: 1,
                    },
                )
                .await
                .unwrap();
            assert!(result.is_none(), "{key}");
            let row = fin638_invoice(pool, id).await;
            assert_eq!(row.0, "draft", "{key}");
            assert_eq!(row.1, 1, "{key}");
            assert_eq!(fin638_receipts(pool, key).await, 0, "{key}");
        }
    })
    .await;
}

#[tokio::test]
async fn sales_invoice_void_corrupt_receipt_and_forced_receipt_failure_roll_back() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("fin638-f2-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let key = "fin638-f2-void-0001";
        let voided = service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
            .unwrap()
            .expect("native sales invoice is voidable");
        assert_eq!(voided.data.version, 2);
        let replay = service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                created.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(replay.data.version, 2);
        assert_eq!(fin638_receipts(pool, key).await, 1);

        for corrupt in ["null", r#"{"id":"x"}"#] {
            sqlx::query("UPDATE command_receipts SET result_json=$2 WHERE command_id=$1")
                .bind(key)
                .bind(corrupt)
                .execute(pool.raw())
                .await
                .unwrap();
            match service(&p)
                .void_sales_invoice(
                    "acme.example.test",
                    p.maker.clone(),
                    owned_maker(&p),
                    CommandKey::new(key).unwrap(),
                    created.data.id.clone(),
                    SalesInvoiceVoidInput {
                        expected_version: 1,
                    },
                )
                .await
            {
                Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    error,
                )) => {
                    assert_eq!(error.code, "FINANCE_SALES_INVOICE_UNAVAILABLE");
                }
                other => panic!("corrupt receipt must be unavailable: {other:?}"),
            }
        }
        assert_eq!(
            fin638_invoice(pool, &created.data.id).await,
            ("voided".to_owned(), 2, 0)
        );
        assert_eq!(fin638_receipts(pool, key).await, 1);

        let second = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("fin638-f4-create-0001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let before = fin638_invoice(pool, &second.data.id).await;
        sqlx::raw_sql(
            "CREATE OR REPLACE FUNCTION fin638_fail_void_receipt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'fin638 forced receipt failure'; END; $$;\
             DROP TRIGGER IF EXISTS fin638_void_receipt_fail ON command_receipts;\
             CREATE TRIGGER fin638_void_receipt_fail BEFORE INSERT ON command_receipts FOR EACH ROW EXECUTE FUNCTION fin638_fail_void_receipt();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let failed = service(&p)
            .void_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("fin638-f4-void-0001").unwrap(),
                second.data.id.clone(),
                SalesInvoiceVoidInput {
                    expected_version: 1,
                },
            )
            .await;
        sqlx::raw_sql(
            "DROP TRIGGER IF EXISTS fin638_void_receipt_fail ON command_receipts;\
             DROP FUNCTION IF EXISTS fin638_fail_void_receipt();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert!(
            failed.is_err(),
            "forced receipt failure must abort the void: {failed:?}"
        );
        assert_eq!(fin638_invoice(pool, &second.data.id).await, before);
        assert_eq!(fin638_receipts(pool, "fin638-f4-void-0001").await, 0);
        let audit: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
                .bind("fin638-f4-void-0001")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 =
            sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
                .bind("fin638-f4-void-0001")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(outbox, 0);
    })
    .await;
}

async fn fin638_viewer_cookie(p: &Prepared) -> String {
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    let expires = now
        .checked_add(3_600_000)
        .expect("synthetic authority expiry overflow");
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES\
         ('*','custom_finance_viewer','Current finance viewer',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES\
         ('*','custom_finance_viewer',1,'[\"finance.read\",\"module.finance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    let central = account::login(&p.system, "a@example.test", None).await;
    let viewer = account::child(&p.system, &central, account::ACME).await;
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES\
         ('finance-fixture-viewer','fixture-a','custom_finance_viewer','[\"finance\"]','company',$1,$2,3,'holding')",
    )
    .bind(now - 1000)
    .bind(expires)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)VALUES\
         ($1,'fixture-a','company','finance-fixture-viewer',3,7,$2,$3)",
    )
    .bind(&viewer.result.session_id)
    .bind(expires)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    format!("__Host-erpx-product={}", viewer.token.expose())
}

fn fin638_void_request(
    id: &str,
    cookie: Option<String>,
    key: Option<&str>,
    company: &str,
    assignment: &str,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/holdings/acme/finance/invoices/{id}/void"))
        .header("host", "acme.example.test");
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    builder
        .header("origin", "https://acme.example.test")
        .header("content-type", "application/json")
        .header("x-erpx-context-company", company)
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3")
        .body(Body::from(r#"{"expectedVersion":1}"#))
        .unwrap()
}

#[tokio::test]
async fn sales_invoice_void_http_rejects_missing_auth_company_and_key() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let app = finance_journal_read_router(
            Arc::new(account::fixture::account::policy()),
            account::fixture::account::holding_registry(),
            Arc::new(FinanceJournalReadScopeHeaders),
            vec![FinanceJournalReadTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                service: Arc::new(service(&p)),
            }],
        )
        .unwrap();
        let created = service(&p)
            .create_sales_invoice(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("fin638-http-create-001").unwrap(),
                create_input(),
            )
            .await
            .unwrap();
        let before = fin638_invoice(pool, &created.data.id).await;
        let maker_cookie = format!("__Host-erpx-product={}", p.maker_token.expose());

        let no_cookie = app
            .clone()
            .oneshot(fin638_void_request(
                &created.data.id,
                None,
                Some("fin638-http-nocookie-01"),
                "company",
                "finance-fixture-a",
            ))
            .await
            .unwrap();
        assert_eq!(no_cookie.status(), StatusCode::UNAUTHORIZED);

        let bad_cookie = app
            .clone()
            .oneshot(fin638_void_request(
                &created.data.id,
                Some("__Host-erpx-product=fin638-invalid-token".into()),
                Some("fin638-http-badcookie-01"),
                "company",
                "finance-fixture-a",
            ))
            .await
            .unwrap();
        assert_eq!(bad_cookie.status(), StatusCode::UNAUTHORIZED);

        let foreign = app
            .clone()
            .oneshot(fin638_void_request(
                &created.data.id,
                Some(maker_cookie.clone()),
                Some("fin638-http-company-01"),
                "company-foreign",
                "finance-fixture-a",
            ))
            .await
            .unwrap();
        let status = foreign.status();
        let body = to_bytes(foreign.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(value["error"]["code"], "JOURNAL_NOT_FOUND", "{value}");

        let viewer_cookie = fin638_viewer_cookie(&p).await;
        let viewer_read = Request::builder()
            .method("GET")
            .uri(format!(
                "/api/v1/holdings/acme/finance/invoices/{}",
                created.data.id
            ))
            .header("host", "acme.example.test")
            .header("cookie", viewer_cookie.clone())
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-viewer")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(viewer_read).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(
            value["data"]["id"].as_str(),
            Some(created.data.id.as_str()),
            "{value}"
        );

        let viewer_void = app
            .clone()
            .oneshot(fin638_void_request(
                &created.data.id,
                Some(viewer_cookie),
                Some("fin638-http-viewer-001"),
                "company",
                "finance-fixture-viewer",
            ))
            .await
            .unwrap();
        let status = viewer_void.status();
        let body = to_bytes(viewer_void.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(value["error"]["code"], "PERMISSION_REQUIRED", "{value}");

        let missing_key = app
            .oneshot(fin638_void_request(
                &created.data.id,
                Some(maker_cookie),
                None,
                "company",
                "finance-fixture-a",
            ))
            .await
            .unwrap();
        assert_eq!(missing_key.status(), StatusCode::UNPROCESSABLE_ENTITY);

        assert_eq!(fin638_invoice(pool, &created.data.id).await, before);
        for key in [
            "fin638-http-nocookie-01",
            "fin638-http-badcookie-01",
            "fin638-http-company-01",
            "fin638-http-viewer-001",
        ] {
            assert_eq!(fin638_receipts(pool, key).await, 0, "{key}");
        }
    })
    .await;
}
