#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_identity_access_server::public::staff_notifications::supplier_promise_recipients;
use erpx_operations_server::public::staff_tasks::notify_staff_record;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, CompanyId, RecordId, TimestampMillis,
};
use erpx_procurement_server::public::supplier_promise_command::{
    RecordSupplierPromiseCommand, SupplierPromiseCommandActor, SupplierPromiseLineCommand,
};
use erpx_procurement_server::public::supplier_promise_command_http::record_supplier_promise_in_transaction;
use sqlx::Row;

type Error = PgTransactionError<BusinessError>;
const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(company: &str, branch: &str, user: &str) -> SupplierPromiseCommandActor {
    SupplierPromiseCommandActor {
        user_id: user.into(),
        assignment_id: format!("assignment-{user}"),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: Some(RecordId::new(branch).unwrap()),
        department_id: None,
        revision: 1,
        assignment_version: 1,
        permissions: vec!["commerce.read".into(), "commerce.purchase".into()],
        modules: vec!["procurement".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn input() -> RecordSupplierPromiseCommand {
    RecordSupplierPromiseCommand {
        expected_version: 1,
        kind: "confirmed".into(),
        confirmation_date: "2026-10-25".into(),
        supplier_reference: "SUP-REF-1".into(),
        evidence: "Supplier confirmation evidence".into(),
        attachment_set_ids: Vec::new(),
        lines: vec![SupplierPromiseLineCommand {
            order_line_id: "order-line-a".into(),
            quantity: "4.000".into(),
            promised_date: "2026-10-26".into(),
        }],
    }
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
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
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('warehouse','company','branch','WH-1','Main warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps) VALUES \
         ('product-a','company','SKU-A','Bounded part','each',100,700);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
         ('order-owned','company','branch',NULL,'purchase','PO-OWNED','supplier','warehouse','THB','2026-10-20','2026-11-10','confirmed',10000,700,'owner',10,10);\
         INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES \
         ('order-line-a','order-owned','product-a','Bounded part',10000,4000,100,700,10000,700,0);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','buyer','Buyer',true,1,'active'),('*','viewer','Viewer',true,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','buyer',1,'[\"commerce.purchase\"]','[]','[\"holding\",\"branch\"]','system',0),\
         ('*','viewer',1,'[\"commerce.read\"]','[]','[\"holding\"]','system',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('na','buyer-user','buyer','[]','company',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('nb','buyer-branch','buyer','[]','company','branch',0,9007199254740991,NULL,1,'branch','branch',NULL,'manual',NULL),\
         ('nc','viewer-user','viewer','[]','company',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('nd','wrong-branch','buyer','[]','company','other',0,9007199254740991,NULL,1,'branch','other',NULL,'manual',NULL),\
         ('ne','revoked-buyer','buyer','[]','company',NULL,0,9007199254740991,1,1,'holding',NULL,NULL,'manual',NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn promise_record_fans_out_staff_notifications_in_same_unit() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let owner = actor("company", "branch", "owner");
        let key = CommandKey::new("command-notify").unwrap();
        PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                let owner = owner.clone();
                let key = key.clone();
                Box::pin(async move {
                    record_supplier_promise_in_transaction(
                        connection,
                        &owner,
                        "order-owned",
                        &input(),
                        &key,
                        NOW,
                    )
                    .await?;
                    let row = sqlx::query(
                        "SELECT company_id,branch_id,department_id,version FROM commerce_orders WHERE id=$1 AND company_id=$2",
                    )
                    .bind("order-owned")
                    .bind(owner.company_id.as_str())
                    .fetch_one(&mut *connection)
                    .await?;
                    let company_id: String = row.try_get("company_id")?;
                    let branch_id: String = row.try_get("branch_id")?;
                    let department_id: Option<String> = row.try_get("department_id")?;
                    let version: i64 = row.try_get("version")?;
                    let recipients = supplier_promise_recipients(
                        connection,
                        &company_id,
                        Some(&branch_id),
                        department_id.as_deref(),
                    )
                    .await
                    .map_err(PgTransactionError::Business)?;
                    assert_eq!(
                        recipients,
                        vec!["buyer-branch".to_owned(), "buyer-user".to_owned()]
                    );
                    for user_id in recipients {
                        notify_staff_record(
                            connection,
                            key.as_str(),
                            &company_id,
                            &user_id,
                            "supplier_promise",
                            "order-owned",
                            version,
                            "Supplier delivery confirmation changed: review remaining quantities and dates",
                            NOW.get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                    }
                    Ok(())
                })
            })
            .await
            .unwrap();
        let rows: Vec<(String, String, String, i64, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_type,record_version,message,created_at FROM staff_notifications ORDER BY id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows.len(), 2, "promise notify rows: {rows:?}");
        assert_eq!(rows[0].0, "staff-record-notice-command-notify-buyer-branch");
        assert_eq!(rows[1].0, "staff-record-notice-command-notify-buyer-user");
        for row in &rows {
            assert_eq!(row.2, "supplier_promise");
            assert_eq!(row.3, 2);
            assert_eq!(
                row.4,
                "Supplier delivery confirmation changed: review remaining quantities and dates"
            );
            assert_eq!(row.5, NOW.get());
        }
        let ledger: (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM command_receipts WHERE command_id='command-notify'),\
             (SELECT count(*) FROM audit_events WHERE command_id='command-notify'),\
             (SELECT count(*) FROM outbox_events WHERE command_id='command-notify' AND payload_json::jsonb IS NOT NULL)",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(ledger, (1, 1, 1));
    })
    .await;
}
