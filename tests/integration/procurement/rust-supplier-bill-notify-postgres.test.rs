#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_collaboration_server::public::notification_statement::supplier_bill_notification_statement;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;
const NOW: i64 = 1_800_000_000_000;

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
         ('cash','chart-1','company','1000','Cash','asset','THB','active',10,10);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
         ('company','chart-1','THB','receivable','payable','revenue','inventory-acc','clearing','cogs','tax-acc','output-tax','cash');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('warehouse','company','branch','WH-1','Main warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps) VALUES \
         ('product-a','company','SKU-A','Bounded part','each',20000,0);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
         ('order-1','company','branch',NULL,'purchase','PO-1','supplier','warehouse','THB','2026-09-01','2026-09-10','confirmed',160000,0,'owner',10,10);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES \
         ('period-1','company','Sep 2026','2026-09-01','2026-09-30','open',10);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,version,created_by,created_at,updated_at) VALUES \
         ('journal-1','company','chart-1','period-1','J-1','2026-09-02','THB','posted',1,'owner',10,10);\
         INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,journal_id,invoice_id,version) VALUES \
         ('fulfillment-1','order-1','R-1','2026-09-02','owner',10,'journal-1',NULL,3);\
         INSERT INTO procurement_bill_matches(id,company_id,branch_id,department_id,order_id,fulfillment_id,supplier_id,currency,chart_id,clearing_account_id,payable_account_id,tax_account_id,reference,invoice_date,due_date,evidence,expected_subtotal_minor,subtotal_minor,tax_minor,quantity_matches,status,version,created_by,created_at,updated_at) VALUES \
         ('bill-match-notify-1','company','branch',NULL,'order-1','fulfillment-1','supplier','THB','chart-1','clearing','payable','tax-acc','INV-1','2026-09-05','2026-10-05','Agreed invoice',160000,160000,0,TRUE,'review',1,'owner',10,1800000000000);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','bill_writer','Bill writer',false,1,'active'),\
         ('*','bill_viewer','Bill viewer',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','bill_writer',1,'[\"finance.write\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
         ('*','bill_viewer',1,'[\"finance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id,revoked_at,parent_id) VALUES \
         ('assignment-writer-branch','writer-branch','bill_writer','[]','company','branch',0,9007199254740991,1,'branch','branch',NULL,NULL),\
         ('assignment-writer-holding','writer-holding','bill_writer','[]','company',NULL,0,9007199254740991,1,'holding',NULL,NULL,NULL),\
         ('assignment-viewer','viewer-user','bill_viewer','[]','company','branch',0,9007199254740991,1,'branch','branch',NULL,NULL),\
         ('assignment-wrong-branch','writer-other','bill_writer','[]','company','other',0,9007199254740991,1,'branch','other',NULL,NULL),\
         ('assignment-revoked','writer-revoked','bill_writer','[]','company',NULL,0,9007199254740991,1,'holding',NULL,1,NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn bill_notification_fans_out_to_scoped_finance_writers_once() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let company = CompanyId::new("company").unwrap();
        let first_company = company.clone();
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = first_company.clone();
                Box::pin(async move {
                    for _ in 0..2 {
                        let statement = supplier_bill_notification_statement(
                            connection,
                            &company,
                            "bill-match-notify-1",
                            "notify-key-1",
                        )
                        .await?;
                        execute_notification_statement(
                            connection,
                            &statement.sql,
                            &statement.values,
                        )
                        .await?;
                    }
                    Ok(())
                })
            })
            .await
            .unwrap();
        let rows: Vec<(String, String, String, String, i64, String, i64)> = sqlx::query_as(
            "SELECT id,company_id,user_id,record_type,record_version,message,created_at FROM staff_notifications ORDER BY id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows.len(), 2, "bill notify rows: {rows:?}");
        assert_eq!(rows[0].0, "notify-key-1-writer-branch");
        assert_eq!(rows[1].0, "notify-key-1-writer-holding");
        for row in &rows {
            assert_eq!(row.1, "company");
            assert_eq!(row.3, "supplier_bill");
            assert_eq!(row.4, 1);
            assert_eq!(
                row.5,
                "Supplier invoice needs independent quantity and price review"
            );
            assert_eq!(row.6, 1_800_000_000_000);
        }
        let record_ids: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT record_id FROM staff_notifications",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(record_ids, vec!["bill-match-notify-1".to_owned()]);
        let missing = PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    let _ = supplier_bill_notification_statement(
                        connection,
                        &company,
                        "bill-match-missing",
                        "notify-key-2",
                    )
                    .await?;
                    Ok(())
                })
            })
            .await;
        assert!(missing.is_err(), "unknown bill must fail closed");
        let _ = NOW;
    })
    .await;
}
