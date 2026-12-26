#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{CompanyId, TimestampMillis};
use erpx_procurement_server::public::native_command::{
    NativeCommandRepository, PgNativeCommandRepository, statement,
};
use erpx_procurement_server::public::native_r3_rfq::{
    PgRfqWrite, RfqActor, RfqDemand, RfqInsertPlan, RfqProductFact, RfqWriteRepository,
};
use serde_json::json;
use sqlx::Connection;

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
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse-1','company','branch','WH-1','Warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
         ('product-1','company','SKU-1','Widget','each',100,0,'active',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn actor() -> RfqActor {
    RfqActor {
        user_id: "maker".into(),
        assignment_id: "grant-1".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some("branch".into()),
        department_id: None,
        revision: 1,
        assignment_version: 1,
        permissions: vec!["commerce.purchase".into()],
        expires_at: 1_800_000_060_000,
    }
}

#[tokio::test]
async fn standalone_create_binds_absent_source_versions_as_bigint_nulls() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let stmt = statement("procurement_stmt_13").expect("rfq insert");
        let mut repository = PgNativeCommandRepository::new(&mut tx);
        let rows = repository
            .execute(
                stmt.sql,
                vec![
                    json!("rfq-generic"),
                    json!("company"),
                    json!("branch"),
                    json!(null),
                    json!("warehouse-1"),
                    json!("THB"),
                    json!("Standalone generic"),
                    json!("No source request"),
                    json!("2027-02-01"),
                    json!("maker"),
                    json!(99),
                    json!(99),
                    json!(null),
                    json!(null),
                    json!(null),
                    json!(null),
                ],
                "key-generic",
            )
            .await
            .unwrap();
        assert_eq!(rows, 1);
        let nulls: (bool, bool) = sqlx::query_as(
            "SELECT request_version IS NULL, request_evidence_version IS NULL \
             FROM procurement_rfqs WHERE id='rfq-generic'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(nulls, (true, true));
        tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn standalone_create_binds_absent_source_versions_as_bigint_nulls_in_rfq_write() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let actor = actor();
        let plan = RfqInsertPlan {
            id: "rfq-native".into(),
            department_id: None,
            warehouse_id: "warehouse-1".into(),
            currency: "THB".into(),
            title: "Standalone native".into(),
            demand_evidence: "No source request".into(),
            needed_date: "2027-02-01".into(),
            source_request_id: None,
            source_request_version: None,
            source_evidence_version: None,
            source_items_json: None,
        };
        let demand = RfqDemand {
            ordinal: 0,
            product: RfqProductFact {
                id: "product-1".into(),
                name: "Widget".into(),
                unit: "each".into(),
                version: 1,
            },
            quantity_milli: 2000,
            mapping: None,
        };
        {
            let mut repository = PgRfqWrite::new(&mut tx);
            repository
                .insert_rfq(&actor, "branch", &plan, TimestampMillis::new(99))
                .await
                .unwrap();
            repository.insert_line("rfq-native", &demand).await.unwrap();
        }
        let nulls: (bool, bool) = sqlx::query_as(
            "SELECT request_version IS NULL, request_evidence_version IS NULL \
             FROM procurement_rfqs WHERE id='rfq-native'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(nulls, (true, true));
        let line_nulls: (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT request_item_ordinal IS NULL, request_quantity_milli IS NULL, \
             request_unit IS NULL, request_units_per_product_unit_milli IS NULL \
             FROM procurement_rfq_lines WHERE rfq_id='rfq-native'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(line_nulls, (true, true, true, true));
        tx.commit().await.unwrap();
    })
    .await;
}
