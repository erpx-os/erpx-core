//! Actual native standalone customer-receipt detail, export and issue over
//! leased PostgreSQL, current Account/IAM authority and immutable issued copies.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::finance_journal_detail::*;
use erpx_platform_composition::finance_journal_detail_http::*;
use erpx_identity_access_server::public::work_context::ExpectedWorkSelection;
use erpx_platform_composition::finance_journal_create::FinanceJournalCreateConfiguration;
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_composition::finance_service_receipt_create::{
    execute_service_receipt_create, normalize_service_receipt_create,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{AssignmentId, CommandKey, CompanyId, HoldingId};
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
         ('ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0) ON CONFLICT DO NOTHING;\
         UPDATE finance_accounts SET currency='THB' WHERE company_id='company' AND id='sales';\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('receipt-customer','company','customer','RCT-C','Receipt customer','THB','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at,base_total_minor,base_outstanding_minor)VALUES\
         ('receipt-invoice','company','receipt-customer','receivable','INV-RCT-1','2026-01-02','2026-01-31','THB',10000,0,10000,0,'ar','sales','posted',1,'fixture-a',0,0,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES\
         ('receipt-journal','company','chart','period','J-RCT-1','2026-01-02','THB','manual','Receipt journal','posted',1,'fixture-a','fixture-b',0,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,version,created_by,created_at,updated_at)VALUES\
         ('receipt-payment','company','receipt-customer','receipt','RCPT-RCT-1','2026-01-02','THB',10000,0,'settled','receipt-journal',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,base_invoice_minor,base_payment_minor,realized_fx_minor,created_by,created_at)VALUES\
         ('receipt-allocation','company','receipt-payment','receipt-invoice',10000,10000,10000,0,'fixture-a',0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,version,created_by,created_at,updated_at)VALUES\
         ('pending-receipt-payment','company','receipt-customer','receipt','RCPT-PENDING-1','2026-01-02','THB',1000,1000,'released','receipt-journal',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('foreign-receipt-customer','another-company','customer','FRC-C','Foreign receipt customer','THB','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES\
         ('another-company','company','foreign','Foreign Company',NULL,'another-company',NULL,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES\
         ('foreign-chart','another-company','Foreign','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('foreign-ar','another-company','foreign-chart','1100','Foreign receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('foreign-sales','another-company','foreign-chart','400','Foreign sales','revenue','THB',0,'none','active',1,0,0),\
         ('foreign-receipt-bank','another-company','foreign-chart','130','Foreign receipt bank','asset','THB',1,'bank','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at)VALUES\
         ('foreign-period','another-company','Foreign','2026-01-01','2026-12-31',0) ON CONFLICT DO NOTHING;\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at)VALUES\
         ('foreign-rate','another-company','THB','2026-01-01',2,'fixture-a',1) ON CONFLICT DO NOTHING;\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)\
         SELECT 'finance-foreign-fixture-a',user_id,'custom_finance_review','[\"finance\"]','another-company',valid_from,valid_until,3,'holding' FROM assignments WHERE id='finance-fixture-a' ON CONFLICT DO NOTHING;\
         INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)\
         SELECT session_id,user_id,'another-company','finance-foreign-fixture-a',3,7,expires_at,updated_at FROM active_work_contexts WHERE company_id='company' AND user_id='fixture-a' ON CONFLICT DO NOTHING;\
         INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)\
         SELECT 'another-company',package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at FROM company_package_grants WHERE company_id='company' AND package_id='finance' ON CONFLICT DO NOTHING;\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)\
         SELECT 'foreign-origin-grant',company_id,package_id,'fixture-a','synthetic',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='another-company' AND package_id='finance' ON CONFLICT DO NOTHING;\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES\
         ('foreign-branch','branch','foreign-branch','Foreign Branch','another-company','another-company','foreign-branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name)VALUES\
         ('foreign-warehouse','another-company','foreign-branch','FOREIGN-WAREHOUSE','Foreign warehouse') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor)VALUES\
         ('foreign-product','another-company','FOREIGN-PRODUCT','Foreign product',100) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor)VALUES\
         ('foreign-warehouse','foreign-product',2000,200) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at)VALUES\
         ('foreign-commerce-order','another-company','foreign-branch','sales','FOREIGN-SALE','foreign-receipt-customer','foreign-warehouse','THB','2026-01-01','2026-01-02',0,0,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO support_tickets(id,company_id,branch_id,order_id,customer_id,title,issue,owner_id,due_date,created_by,created_at,updated_at)VALUES\
         ('foreign-ticket','another-company','foreign-branch','foreign-commerce-order','foreign-receipt-customer','Foreign ticket','Foreign issue','fixture-a','2026-01-02','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_agreements(id,company_id,branch_id,customer_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,created_at,updated_at)VALUES\
         ('field-agreement-foreign','another-company','foreign-branch','foreign-receipt-customer','Foreign agreement','2026-01-01','2026-12-31','THB',100,'draft','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_orders(id,company_id,branch_id,ticket_id,ticket_version,agreement_id,agreement_version,issue,site,technician_id,status,version,created_by,created_at,updated_at)VALUES\
         ('field-order-foreign','another-company','foreign-branch','foreign-ticket',1,'field-agreement-foreign',1,'Foreign issue','Foreign site','field-tech','open',2,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_order_events(id,order_id,version,action,actor_id,reason,status,technician_id,details_json,created_at)VALUES\
         ('service-order-event-foreign-billing','field-order-foreign',2,'release-billing','fixture-a','fixture','billed','field-tech','{}',0) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_billing_releases(id,order_id,agreement_id,customer_id,currency,amount_minor,source_order_version,status,released_by,reason,created_at,pricing_date)VALUES\
         ('field-billing-foreign-billing','field-order-foreign','field-agreement-foreign','foreign-receipt-customer','THB',10000,2,'released','fixture-a','fixture',0,'2026-01-02') ON CONFLICT DO NOTHING;\
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,version,created_by,created_at,updated_at,base_total_minor,base_outstanding_minor)VALUES\
         ('field-invoice-foreign-billing','another-company','foreign-receipt-customer','receivable','INV-FGN-1','2026-01-02','2026-01-31','THB',10000,0,10000,10000,'foreign-ar','foreign-sales','field_service','field-order-foreign','posted',1,'fixture-a',0,0,10000,10000) ON CONFLICT DO NOTHING;\
         INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at)VALUES\
         ('another-company','field_service_billing_release','field-billing-foreign-billing','invoice_total','2026-01-02','THB',2,10000,5000,'foreign-rate',false,0) ON CONFLICT DO NOTHING;\
         INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at)VALUES\
         ('foreign-billing','field.order.release-billing','fixture-a',encode(sha256(convert_to(jsonb_build_object('actor','fixture-a','commandId','foreign-billing','companyId','another-company','operation','field.order.release-billing','recordId','field-order-foreign','result',jsonb_build_object('id','field-order-foreign','status','billed','version','2'))::text,'UTF8')),'hex'),'field-order-foreign','{\"id\":\"field-order-foreign\",\"status\":\"billed\",\"version\":2}','{\"companyId\":\"another-company\"}',0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES\
         ('foreign-receipt-journal','another-company','foreign-chart','foreign-period','J-FGN-1','2026-01-02','THB','manual','Foreign receipt journal','posted',1,'fixture-a','fixture-b',0,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,version,created_by,created_at,updated_at)VALUES\
         ('foreign-settled-receipt-payment','another-company','foreign-receipt-customer','receipt','RCPT-FGN-SETTLED-1','2026-01-02','THB',10000,0,'settled','foreign-receipt-journal',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn foreign_field_payment(p: &Prepared) -> String {
    let config = FinanceJournalCreateConfiguration::new(
        FinanceJournalEnvironment::Development,
        HoldingId::new("h001").unwrap(),
        CompanyId::new("another-company").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
    )
    .unwrap();
    let selection = HoldingWorkspaceRequest {
        company_id: CompanyId::new("another-company").unwrap(),
        branch_slug: None,
        department_slug: None,
        expected: Some(ExpectedWorkSelection {
            revision: 7,
            assignment_id: AssignmentId::new("finance-foreign-fixture-a").unwrap(),
            assignment_version: 3,
        }),
        mutation: true,
    };
    let input = erpx_finance_server::public::service_receipt::ServiceReceiptCreateInput {
        kind: "receipt".into(),
        party_id: "foreign-receipt-customer".into(),
        payment_number: "RCPT-FGN-1".into(),
        payment_date: "2026-01-02".into(),
        currency: "THB".into(),
        amount: "100.00".into(),
        bank_account: "foreign-receipt-bank".into(),
        settlement_invoice_id: "field-invoice-foreign-billing".into(),
    };
    let created = execute_service_receipt_create(
        &p.authorizer,
        "acme.example.test",
        p.maker.clone(),
        move || Ok(selection),
        config,
        p.system.scenario.clock.clone(),
        move || {
            Ok((
                "foreign-receipt-create-0001".into(),
                normalize_service_receipt_create(&serde_json::to_vec(&input).unwrap())?,
            ))
        },
    )
    .await
    .unwrap();
    serde_json::from_str::<serde_json::Value>(created.as_str())
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn sales_receipt_issue_read_and_export() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let key = "receipt-issue-0001";
        let issued = service(&p)
            .issue_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                "receipt-payment".into(),
            )
            .await
            .unwrap();
        assert_eq!(issued.data.id, "customer-receipt-receipt-payment");

        let read = service(&p)
            .sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                issued.data.id.clone(),
            )
            .await
            .unwrap()
            .expect("receipt is visible");
        assert_eq!(read.data.status, "issued");
        assert_eq!(read.data.snapshot["schema"], "finance.customer-receipt.v1");
        assert_eq!(read.data.snapshot["documentNumber"], "RC-2026-000001");
        assert_eq!(read.data.snapshot["companyName"], "Synthetic Acme");
        assert_eq!(read.data.snapshot["customerName"], "Receipt customer");
        assert_eq!(read.data.snapshot["amountMinor"], "10000");
        assert_eq!(read.data.snapshot["bankReference"], "RCPT-RCT-1");
        assert_eq!(read.data.snapshot["journalId"], "receipt-journal");
        assert_eq!(read.data.snapshot["allocations"][0]["invoiceNumber"], "INV-RCT-1");
        assert_eq!(read.data.snapshot["allocations"][0]["amountMinor"], "10000");
        assert_eq!(read.data.sha256.len(), 64);

        let export = service(&p)
            .export_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                issued.data.id.clone(),
            )
            .await
            .unwrap()
            .expect("export is visible");
        assert_eq!(export.data.document_number, "RC-2026-000001");
        assert_eq!(export.data.sha256, read.data.sha256);
        assert!(export.data.content.contains("Receipt RC-2026-000001"));
        assert!(export.data.content.contains("Receipt customer"));
        assert!(export.data.content.contains("INV-RCT-1"));
        assert!(export.data.content.contains("Received THB 100.00"));

        // Exact replay returns the retained receipt without a second copy.
        let replay = service(&p)
            .issue_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                "receipt-payment".into(),
            )
            .await
            .unwrap();
        assert_eq!(replay.data.id, issued.data.id);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_customer_receipts WHERE company_id='company' AND payment_id='receipt-payment'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let commands: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id=$1 AND operation='finance.customer-receipt.issue'",
        )
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(commands, 1);

        // A branch-scoped read does not disclose a receipt without the original
        // invoice fulfillment lineage.
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let scoped = erpx_finance_server::public::sales_receipts::read_customer_receipt(
            &mut tx,
            "company",
            Some("branch"),
            None,
            "customer-receipt-receipt-payment",
        )
        .await
        .unwrap();
        assert!(scoped.is_none());
        let foreign = erpx_finance_server::public::sales_receipts::read_customer_receipt(
            &mut tx,
            "another-company",
            None,
            None,
            "customer-receipt-receipt-payment",
        )
        .await
        .unwrap();
        assert!(foreign.is_none());
        tx.commit().await.unwrap();

        // A payment without a posted, settled journal cannot issue a receipt.
        match service(&p)
            .issue_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("receipt-pending-0001").unwrap(),
                "pending-receipt-payment".into(),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "POSTED_RECEIPT_REQUIRED");
            }
            other => panic!("unposted payment must fail: {other:?}"),
        }

        let actor_context: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM assignments a \
             JOIN active_work_contexts c ON c.assignment_id=a.id \
               AND c.company_id=a.company_id AND c.assignment_version=a.version \
             WHERE a.id='finance-foreign-fixture-a' AND a.company_id='another-company' \
               AND a.version=3 AND c.user_id=a.user_id AND c.revision=7) \
             AND EXISTS(SELECT 1 FROM company_package_grants \
               WHERE company_id='another-company' AND package_id='finance' AND state='active')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(actor_context);
        let foreign_payment_id = foreign_field_payment(&p).await;
        let foreign_row: (String, String, i64, i64, Option<String>) = sqlx::query_as(
            "SELECT p.company_id,p.status,p.amount_minor,p.outstanding_minor,p.journal_id \
             FROM finance_payments p \
             WHERE p.id=$1",
        )
        .bind(&foreign_payment_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(foreign_row.0, "another-company");
        assert_eq!(foreign_row.1, "draft");
        assert_eq!(foreign_row.2, 10000);
        assert_eq!(foreign_row.3, 10000);
        assert_eq!(foreign_row.4, None);
        let settled_row: (String, String, String, i64, i64, String) = sqlx::query_as(
            "SELECT p.company_id,p.status,j.status,p.amount_minor,p.outstanding_minor,p.journal_id \
             FROM finance_payments p \
             JOIN finance_journals j ON j.id=p.journal_id AND j.company_id=p.company_id \
             WHERE p.id='foreign-settled-receipt-payment'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(settled_row.0, "another-company");
        assert_eq!(settled_row.1, "settled");
        assert_eq!(settled_row.2, "posted");
        assert_eq!(settled_row.3, 10000);
        assert_eq!(settled_row.4, 0);
        assert!(!settled_row.5.is_empty());
        let settled_field_owned: bool = sqlx::query_scalar(
            "SELECT erpx_finance_field_payment_owned('foreign-settled-receipt-payment')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(!settled_field_owned);
        let field_owned: bool = sqlx::query_scalar(
            "SELECT erpx_finance_field_payment_owned($1)",
        )
        .bind(&foreign_payment_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(field_owned);
        let foreign_code = match service(&p)
            .issue_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("receipt-foreign-0001").unwrap(),
                "foreign-settled-receipt-payment".into(),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => error.code,
            other => panic!("foreign-company payment must fail: {other:?}"),
        };
        let field_owned_code = match service(&p)
            .issue_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("receipt-field-foreign-0001").unwrap(),
                foreign_payment_id.clone().into(),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => error.code,
            other => panic!("field-owned foreign payment must fail: {other:?}"),
        };
        let absent_code = match service(&p)
            .issue_sales_receipt(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("receipt-absent-0001").unwrap(),
                "absent-receipt-payment".into(),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => error.code,
            other => panic!("absent payment must fail: {other:?}"),
        };
        assert_eq!(foreign_code, "POSTED_RECEIPT_REQUIRED");
        assert_eq!(foreign_code, absent_code);
        assert_eq!(field_owned_code, "POSTED_RECEIPT_REQUIRED");
        assert_eq!(field_owned_code, absent_code);
        let probe_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_customer_receipts \
             WHERE payment_id IN ($1,'foreign-settled-receipt-payment','absent-receipt-payment')",
        )
        .bind(&foreign_payment_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(probe_receipts, 0);
        let probe_commands: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts \
             WHERE command_id IN ('receipt-foreign-0001','receipt-field-foreign-0001','receipt-absent-0001')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(probe_commands, 0);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM finance_customer_receipts")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(receipts, 1);
    })
    .await;
}

#[tokio::test]
async fn sales_receipt_http_routes_accept_real_session_and_command_key() {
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
        let key = "receipt-http-0001";
        let issue = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/finance/sales/receipts/receipt-payment/issue")
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", key)
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::from("{}"))
            .unwrap();
        let response = app.clone().oneshot(issue).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::CREATED, "{value}");
        assert_eq!(value["data"]["id"], "customer-receipt-receipt-payment");

        let read = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/finance/sales/receipts/customer-receipt-receipt-payment")
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(read).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["snapshot"]["documentNumber"], "RC-2026-000001");

        let export = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/finance/sales/receipts/customer-receipt-receipt-payment/export")
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(export).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "text/html; charset=utf-8"
        );
        assert!(response.headers().get("x-document-sha256").is_some());
    })
    .await;
}
