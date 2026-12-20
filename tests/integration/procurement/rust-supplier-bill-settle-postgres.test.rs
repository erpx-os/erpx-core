//! Native Procurement supplier-bill capture with the composition settle
//! intents executed for real: Commerce receipt-version and invoice-links run
//! through the in-process owner write, and the Collaboration notification
//! statement runs on the same serializable unit. Seed shape mirrors the
//! fleet762 live receipt: one line, 8000 milli-quantity at 200.00, receipt
//! version 3.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_collaboration_server::public::notification_statement::supplier_bill_notification_statement;
use erpx_commerce_server::public::owner_write::{OwnerWriteActor, PgOwnerWrite, execute_owner_write};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, TimestampMillis};
use erpx_procurement_server::public::supplier_bill_command::{
    PgSupplierBillCommand, SupplierBillCommandActor, SupplierBillCommandFuture,
    SupplierBillCommandStaging, SupplierBillDecidePlan, SupplierBillRecordReceipt,
    capture_supplier_bill, decide_supplier_bill,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

type Error = PgTransactionError<BusinessError>;

enum Intent {
    OwnerWrite {
        kind: &'static str,
        values: Vec<Value>,
        record_id: String,
        key: String,
    },
    Links {
        match_id: String,
        invoice_id: Option<String>,
    },
    Notify {
        match_id: String,
        key: String,
    },
}

struct SettleStaging {
    intents: Vec<Intent>,
}

impl SupplierBillCommandStaging for SettleStaging {
    type Error = Error;

    fn stage_receipt_version<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> SupplierBillCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.intents.push(Intent::OwnerWrite {
                kind: "supplier.fulfillment-version",
                values: vec![Value::String(fulfillment_id.to_owned())],
                record_id: fulfillment_id.to_owned(),
                key: format!("supplier:fulfillment-version:{fulfillment_id}"),
            });
            Ok(())
        })
    }

    fn stage_receipt_links<'a>(
        &'a mut self,
        match_id: &'a str,
        invoice_id: Option<&'a str>,
    ) -> SupplierBillCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.intents.push(Intent::Links {
                match_id: match_id.to_owned(),
                invoice_id: invoice_id.map(str::to_owned),
            });
            Ok(())
        })
    }

    fn stage_draft_void<'a>(
        &'a mut self,
        _plan: &'a SupplierBillDecidePlan,
    ) -> SupplierBillCommandFuture<'a, (), Self::Error> {
        Box::pin(async move { Ok(()) })
    }

    fn notify_bill<'a>(
        &'a mut self,
        match_id: &'a str,
        key: &'a str,
    ) -> SupplierBillCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.intents.push(Intent::Notify {
                match_id: match_id.to_owned(),
                key: key.to_owned(),
            });
            Ok(())
        })
    }
}

async fn execute_notification_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<(), Error> {
    let mut rewritten = String::with_capacity(sql.len());
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            rewritten.push('$');
            rewritten.push_str(&index.to_string());
        } else {
            rewritten.push(ch);
        }
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(rewritten.as_str()));
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) if number.is_i64() => {
                query.bind(number.as_i64().unwrap_or(0))
            }
            Value::Number(number) => query.bind(number.as_f64().unwrap_or(0.0)),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<String>::None),
            Value::Array(_) | Value::Object(_) => query.bind(value.to_string()),
        };
    }
    query.execute(&mut *connection).await?;
    Ok(())
}

async fn settle(
    connection: &mut PgConnection,
    company: &CompanyId,
    intents: Vec<Intent>,
    now: TimestampMillis,
) -> Result<(), Error> {
    let owner_actor = OwnerWriteActor::new("system", company.as_str(), true);
    for intent in intents {
        match intent {
            Intent::OwnerWrite {
                kind,
                values,
                record_id,
                key,
            } => {
                let raw = serde_json::json!({"kind": kind, "values": values, "recordId": record_id});
                let key = CommandKey::new(key)?;
                let mut owner = PgOwnerWrite::new(connection, &owner_actor)?;
                execute_owner_write(&owner_actor, &raw, Some(&key), &mut owner, now).await?;
            }
            Intent::Links { match_id, invoice_id } => {
                let rows: Vec<(String,)> = if invoice_id.is_some() {
                    sqlx::query_as(
                        "SELECT fulfillment_id FROM procurement_bill_match_receipts \
                         WHERE match_id=$1 AND active=TRUE",
                    )
                    .bind(&match_id)
                    .fetch_all(&mut *connection)
                    .await?
                } else {
                    sqlx::query_as(
                        "SELECT fulfillment_id FROM procurement_bill_match_receipts \
                         WHERE match_id=$1",
                    )
                    .bind(&match_id)
                    .fetch_all(&mut *connection)
                    .await?
                };
                let ids: Vec<String> = rows.into_iter().map(|row| row.0).collect();
                let raw = serde_json::json!({"kind": "supplier.fulfillment-links", "values": [invoice_id, serde_json::json!(serde_json::to_string(&ids).unwrap())], "recordId": match_id});
                let key = CommandKey::new(format!("supplier:fulfillment-links:{match_id}"))?;
                let mut owner = PgOwnerWrite::new(connection, &owner_actor)?;
                execute_owner_write(&owner_actor, &raw, Some(&key), &mut owner, now).await?;
            }
            Intent::Notify { match_id, key } => {
                let statement =
                    supplier_bill_notification_statement(connection, company, &match_id, &key)
                        .await?;
                execute_notification_statement(connection, &statement.sql, &statement.values)
                    .await?;
            }
        }
    }
    Ok(())
}

fn preparer(user: &str) -> SupplierBillCommandActor {
    SupplierBillCommandActor {
        user_id: user.into(),
        assignment_id: format!("assignment-{user}"),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some("branch".into()),
        department_id: None,
        revision: 1,
        assignment_version: 1,
        permissions: vec!["finance.write".into(), "commerce.read".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn capture_input() -> Value {
    serde_json::json!({
        "receipts": [{"fulfillmentId": "fulfillment-1", "expectedVersion": 3}],
        "reference": "fleet762-inv-2",
        "invoiceDate": "2026-12-01",
        "dueDate": "2027-01-15",
        "evidence": "Actual supplier invoice agrees with the received goods",
        "lines": [
            {"fulfillmentLineId": "fulfill-line-1", "quantity": "8", "price": "200.00", "taxBps": 0}
        ],
    })
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company','company','active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('supplier','company','supplier','SUP-1','Bounded supplier','THB',10,10);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
         ('chart-1','company','Main chart','THB','fixture',10,10);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at) VALUES \
         ('clearing','chart-1','company','1100','Goods receipt clearing','asset','THB','active',10,10),\
         ('inventory-acc','chart-1','company','1200','Inventory','asset','THB','active',10,10),\
         ('payable','chart-1','company','2100','Accounts payable','liability','THB','active',10,10),\
         ('tax-acc','chart-1','company','2200','Input tax','asset','THB','active',10,10),\
         ('receivable','chart-1','company','1101','Accounts receivable','asset','THB','active',10,10),\
         ('revenue','chart-1','company','4000','Revenue','revenue','THB','active',10,10),\
         ('cogs','chart-1','company','5000','COGS','expense','THB','active',10,10),\
         ('output-tax','chart-1','company','2201','Output tax','liability','THB','active',10,10),\
         ('cash','chart-1','company','1000','Cash','asset','THB','active',10,10),\
         ('expense','chart-1','company','5100','Price variance','expense','THB','active',10,10);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
         ('company','chart-1','THB','receivable','payable','revenue','inventory-acc','clearing','cogs','tax-acc','output-tax','cash');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('warehouse','company','branch','WH-1','Main warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps) VALUES \
         ('product-a','company','SKU-A','Bounded part','each',20000,0);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
         ('order-1','company','branch',NULL,'purchase','PO-1','supplier','warehouse','THB','2026-09-01','2026-09-10','confirmed',160000,0,'owner',10,10);\
         INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES \
         ('order-line-1','order-1','product-a','Bounded part',8000,8000,20000,0,160000,0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES \
         ('period-1','company','Sep 2026','2026-09-01','2026-09-30','open',10); \
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,version,created_by,created_at,updated_at) VALUES \
         ('journal-1','company','chart-1','period-1','J-1','2026-09-02','THB','posted',1,'owner',10,10),\
         ('journal-2','company','chart-1','period-1','J-2','2026-09-02','THB','posted',1,'owner',10,10);\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
         ('jl-1a','journal-1','inventory-acc','',160000,0,160000,0,0),\
         ('jl-1b','journal-1','clearing','',0,160000,0,160000,1),\
         ('jl-2a','journal-2','inventory-acc','',160000,0,160000,0,0),\
         ('jl-2b','journal-2','clearing','',0,160000,0,160000,1);\
         INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,journal_id,invoice_id,version) VALUES \
         ('fulfillment-1','order-1','R-1','2026-09-02','owner',10,'journal-1',NULL,3),\
         ('fulfillment-2','order-1','R-2','2026-09-02','owner',10,'journal-2',NULL,1);\
         INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES \
         ('fulfill-line-1','fulfillment-1','order-line-1',8000,160000,160000,0),\
         ('fulfill-line-2','fulfillment-2','order-line-1',1000,20000,20000,0);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','bill_finance_approver','Bill Finance approver',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','bill_finance_approver',1,'[\"finance.approve\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status) VALUES \
         ('company','preparer','principal-preparer','person-preparer','active');\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id,revoked_at,parent_id) VALUES \
         ('assignment-preparer','preparer','bill_finance_approver','[]','company','branch',0,9007199254740991,1,'branch','branch',NULL,NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_capture_settle(
    pool: &DatabasePool,
    actor: SupplierBillCommandActor,
    input: Value,
    key: &str,
) -> Result<SupplierBillRecordReceipt, Error> {
    let company = actor.company_id.clone();
    PgUnitOfWork::new(pool.clone())
        .run::<SupplierBillRecordReceipt, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.to_owned();
                let company = company.clone();
                Box::pin(async move {
                    let key = CommandKey::new(key)?;
                    let mut repository = PgSupplierBillCommand::new(connection);
                    let mut staging = SettleStaging { intents: Vec::new() };
                    let receipt = capture_supplier_bill(
                        &actor,
                        &mut repository,
                        &mut staging,
                        &input,
                        key.as_str(),
                        NOW,
                    )
                    .await?;
                    settle(connection, &company, staging.intents, NOW).await?;
                    Ok(receipt)
                })
            },
        )
        .await
}

#[tokio::test]
async fn capture_settles_fleet762_shaped_receipt() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let receipt = match run_capture_settle(
            &pool,
            preparer("preparer"),
            capture_input(),
            "settle-1",
        )
        .await
        {
            Ok(receipt) => receipt,
            Err(error) => panic!("SETTLE_FAILED error={error:?}"),
        };
        assert_eq!(receipt.id, "bill-match-settle-1");
        assert_eq!(receipt.version, 1);
        let row = sqlx::query(
            "SELECT version,invoice_id FROM commerce_fulfillments WHERE id='fulfillment-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<i64, _>("version"), 5);
        assert!(row.get::<Option<String>, _>("invoice_id").is_none());
        let counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM procurement_bill_matches WHERE id='bill-match-settle-1'),\
             (SELECT count(*) FROM procurement_bill_match_receipts WHERE match_id='bill-match-settle-1'),\
             (SELECT count(*) FROM procurement_bill_match_lines WHERE match_id='bill-match-settle-1'),\
             (SELECT count(*) FROM command_receipts WHERE command_id LIKE 'owner-write:supplier:%')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(counts, (1, 1, 1, 2));
        let ledger: (i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM audit_events WHERE command_id LIKE 'supplier:%'),\
             (SELECT count(*) FROM outbox_events WHERE command_id LIKE 'supplier:%')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(ledger, (2, 2));
    })
    .await;
}

fn reviewer(user: &str) -> SupplierBillCommandActor {
    SupplierBillCommandActor {
        user_id: user.into(),
        assignment_id: format!("assignment-{user}"),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some("branch".into()),
        department_id: None,
        revision: 1,
        assignment_version: 1,
        permissions: vec![
            "finance.read".into(),
            "finance.write".into(),
            "finance.approve".into(),
            "commerce.read".into(),
        ],
        expires_at: NOW.get() + 60_000,
    }
}

async fn run_decide(
    pool: &DatabasePool,
    actor: SupplierBillCommandActor,
    match_id: &str,
    input: Value,
    key: &str,
) -> Result<SupplierBillRecordReceipt, Error> {
    let company = actor.company_id.clone();
    PgUnitOfWork::new(pool.clone())
        .run::<SupplierBillRecordReceipt, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.to_owned();
                let match_id = match_id.to_owned();
                let company = company.clone();
                Box::pin(async move {
                    let key = CommandKey::new(key)?;
                    let mut repository = PgSupplierBillCommand::new(connection);
                    let mut staging = SettleStaging { intents: Vec::new() };
                    let receipt = decide_supplier_bill(
                        &actor,
                        &mut repository,
                        &mut staging,
                        &match_id,
                        &input,
                        key.as_str(),
                        NOW,
                    )
                    .await?;
                    settle(connection, &company, staging.intents, NOW).await?;
                    Ok(receipt)
                })
            },
        )
        .await
}

#[tokio::test]
async fn capture_decide_then_handoff_and_post_version_guards_hold() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let captured = run_capture_settle(&pool, preparer("preparer"), capture_input(), "chain-01")
            .await
            .unwrap_or_else(|error| panic!("CAPTURE_FAILED error={error:?}"));
        assert_eq!(captured.id, "bill-match-chain-01");
        let decided = run_decide(
            &pool,
            reviewer("reviewer"),
            "bill-match-chain-01",
            serde_json::json!({
                "action": "approve",
                "expectedVersion": 1,
                "reason": "Receipt and invoice agree",
                "varianceAccountId": "expense",
            }),
            "chain-decide-01",
        )
        .await
        .unwrap_or_else(|error| panic!("DECIDE_FAILED error={error:?}"));
        assert_eq!(decided.status.as_deref(), Some("approved"));
        assert_eq!(decided.version, 2);
        let versions: (i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT version FROM commerce_fulfillments WHERE id='fulfillment-1'),\
             (SELECT captured_version FROM procurement_bill_match_receipts WHERE match_id='bill-match-chain-01')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            versions.0, versions.1,
            "captured_version must equal the fulfillment version after capture settle"
        );
        let handoff_guard: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br \
             JOIN commerce_fulfillments f ON f.id=br.fulfillment_id \
             WHERE br.id=$1 AND br.match_id=$2 AND br.active=TRUE \
             AND f.version=br.captured_version AND f.invoice_id IS NULL)",
        )
        .bind("bill-match-chain-01-receipt-0")
        .bind("bill-match-chain-01")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(
            handoff_guard,
            "commerce invoicing handoff guard must pass for a captured+approved receipt"
        );
        sqlx::query(
            "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,\
             due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,\
             debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at) \
             VALUES('invoice-chain-01','company','supplier','payable','BILL-CHAIN-01','2026-12-01',\
             '2027-01-15','THB',160000,0,160000,160000,'clearing','payable','draft',1,'preparer',10,10)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE commerce_fulfillments SET invoice_id='invoice-chain-01',version=version+1 \
             WHERE id='fulfillment-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let post_versions: (i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT version FROM commerce_fulfillments WHERE id='fulfillment-1'),\
             (SELECT captured_version FROM procurement_bill_match_receipts WHERE match_id='bill-match-chain-01')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            post_versions.0,
            post_versions.1 + 1,
            "finance matched-post predicate must hold after invoice staging"
        );
    })
    .await;
}