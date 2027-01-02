#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::FailureKind;
use erpx_procurement_server::public::native_command::native_procurement_planned_write;
use serde_json::json;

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
         ('branch','branch','branch','Branch','company','company','branch','active',1),\
         ('foreign','company','foreign','Foreign company',NULL,'foreign','foreign','active',1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('supplier','company','supplier','SUP-1','Bounded supplier','THB',10,10);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','WH-1','Warehouse','active',1);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
         ('order-1','company','branch',NULL,'purchase','PO-1','supplier','warehouse','THB','2026-11-01','2026-11-10',100,0,'maker',1,1);\
         INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
         ('ful-1','order-1','F-1','2026-11-02','maker',1);\
         INSERT INTO procurement_bill_matches(id,company_id,branch_id,department_id,order_id,fulfillment_id,supplier_id,currency,chart_id,clearing_account_id,payable_account_id,tax_account_id,reference,invoice_date,due_date,evidence,expected_subtotal_minor,subtotal_minor,tax_minor,quantity_matches,status,created_by,version,created_at,updated_at) VALUES \
         ('bill-1','company','branch',NULL,'order-1','ful-1','supplier','THB','ch-1','clearing','payable','tax','REF-1','2026-11-02','2026-11-10','Evidence',100,100,0,true,'review','maker',3,1,1);\
         INSERT INTO procurement_rfqs(id,company_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,version,created_at,updated_at) VALUES \
         ('rfq-1','company','branch',NULL,'warehouse','THB','Steel brackets','Production needs brackets','2026-11-12','collecting','maker',3,10,10),\
         ('rfq-foreign','foreign','branch',NULL,'warehouse','THB','Foreign brackets','Foreign demand','2026-11-12','collecting','maker',3,10,10)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn rfq_version(pool: &DatabasePool, id: &str) -> i64 {
    sqlx::query_scalar("SELECT version FROM procurement_rfqs WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn bill_version(pool: &DatabasePool, id: &str) -> i64 {
    sqlx::query_scalar("SELECT version FROM procurement_bill_matches WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn planned_writes_execute_cas_against_postgres() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let affected = native_procurement_planned_write(
            &pool,
            "procurement_write_attachment_version_rfq",
            vec![json!(99), json!("rfq-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(affected, 1);
        assert_eq!(rfq_version(&pool, "rfq-1").await, 4);
        let updated_at: i64 =
            sqlx::query_scalar("SELECT updated_at FROM procurement_rfqs WHERE id='rfq-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(updated_at, 99);
        let stale = native_procurement_planned_write(
            &pool,
            "procurement_write_attachment_version_rfq",
            vec![json!(100), json!("rfq-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(stale, 0);
        assert_eq!(rfq_version(&pool, "rfq-1").await, 4);
        let missing = native_procurement_planned_write(
            &pool,
            "procurement_write_attachment_version_rfq",
            vec![json!(100), json!("missing-rfq"), json!(4)],
        )
        .await
        .unwrap();
        assert_eq!(missing, 0);
        let bill = native_procurement_planned_write(
            &pool,
            "procurement_write_attachment_version_bill",
            vec![json!(99), json!("bill-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(bill, 1);
        assert_eq!(bill_version(&pool, "bill-1").await, 4);
        assert_eq!(rfq_version(&pool, "rfq-foreign").await, 3);
        let unknown = native_procurement_planned_write(
            &pool,
            "procurement_write_attachment_version",
            vec![json!(99), json!("rfq-1"), json!(4)],
        )
        .await
        .unwrap_err();
        assert_eq!(unknown.kind, FailureKind::InvalidInput);
        let read_kind = native_procurement_planned_write(
            &pool,
            "procurement_rd_record_rfq_exists",
            vec![json!("rfq-1")],
        )
        .await
        .unwrap_err();
        assert_eq!(read_kind.kind, FailureKind::InvalidInput);
        let arity = native_procurement_planned_write(
            &pool,
            "procurement_write_attachment_version_rfq",
            vec![json!(101), json!("rfq-1")],
        )
        .await
        .unwrap_err();
        assert_eq!(arity.kind, FailureKind::InvalidInput);
        assert_eq!(rfq_version(&pool, "rfq-1").await, 4);
    })
    .await;
}
