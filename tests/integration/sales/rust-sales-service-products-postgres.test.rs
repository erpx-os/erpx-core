#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_commerce_server::public::sales_service_products::{
    create_sales_service_product, list_sales_service_products,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;

const NOW: i64 = 1_800_000_000_000;
const COMPANY: &str = "company";
const ACTOR: &str = "actor-1";
const KEY: &str = "sales-service-product-key-1";

type Error = PgTransactionError<BusinessError>;

fn code(error: &Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "PERSISTENCE",
    }
}

fn raw(price: &str) -> Value {
    json!({
        "itemType": "service",
        "sku": "SVC-PG-1",
        "name": "Support plan",
        "price": price,
        "taxBps": 700,
    })
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_create(
    pool: &DatabasePool,
    company_id: &str,
    raw: Value,
    key: &str,
) -> Result<Value, Error> {
    let company_id = company_id.to_owned();
    let key = key.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let raw = raw.clone();
            let key = key.clone();
            Box::pin(async move {
                create_sales_service_product(
                    connection,
                    &company_id,
                    ACTOR,
                    &raw,
                    &key,
                    NOW,
                )
                .await
            })
        })
        .await
}

async fn run_list(pool: &DatabasePool, company_id: &str) -> Result<Value, Error> {
    let company_id = company_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            Box::pin(async move { list_sales_service_products(connection, &company_id).await })
        })
        .await
}

async fn counts(pool: &DatabasePool) -> (i64, i64) {
    let products: i64 =
        sqlx::query_scalar("SELECT count(*) FROM commerce_products WHERE company_id=$1")
            .bind(COMPANY)
            .fetch_one(pool.raw())
            .await
            .unwrap();
    let receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM command_receipts WHERE operation='commerce.products.create'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (products, receipts)
}

#[tokio::test]
async fn create_replay_and_changed_conflict_persist_exact_rows() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed(&pool).await;

        let created = run_create(&pool, COMPANY, raw("12.50"), KEY)
            .await
            .expect("service product create");
        let id = created
            .get("id")
            .and_then(Value::as_str)
            .expect("created id")
            .to_owned();
        assert_eq!(created.get("version").and_then(Value::as_i64), Some(1));
        assert_eq!(counts(&pool).await, (1, 1));

        let row = sqlx::query(
            "SELECT sku,name,unit,price_minor,tax_bps,status,item_type,tracking_mode \
             FROM commerce_products WHERE id=$1 AND company_id=$2",
        )
        .bind(&id)
        .bind(COMPANY)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("sku"), "SVC-PG-1");
        assert_eq!(row.get::<String, _>("name"), "Support plan");
        assert_eq!(row.get::<String, _>("unit"), "each");
        assert_eq!(row.get::<i64, _>("price_minor"), 1250);
        assert_eq!(row.get::<i64, _>("tax_bps"), 700);
        assert_eq!(row.get::<String, _>("status"), "active");
        assert_eq!(row.get::<String, _>("item_type"), "service");
        assert_eq!(row.get::<String, _>("tracking_mode"), "none");

        let listed = run_list(&pool, COMPANY)
            .await
            .expect("service product list");
        let products = listed
            .get("products")
            .and_then(Value::as_array)
            .expect("listed products");
        assert_eq!(products.len(), 1);
        assert_eq!(products[0].get("id").and_then(Value::as_str), Some(id.as_str()));
        assert_eq!(
            products[0].get("priceMinor").and_then(Value::as_i64),
            Some(1250)
        );

        let foreign = run_list(&pool, "company-foreign")
            .await
            .expect("foreign company list");
        assert_eq!(
            foreign
                .get("products")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0)
        );

        let replayed = run_create(&pool, COMPANY, raw("12.50"), KEY)
            .await
            .expect("same-key replay");
        assert_eq!(replayed, created);
        assert_eq!(counts(&pool).await, (1, 1));

        let changed = run_create(&pool, COMPANY, raw("13.00"), KEY)
            .await
            .expect_err("changed payload under same key must conflict");
        assert_eq!(code(&changed), "SALES_SERVICE_PRODUCT_SOURCE_CHANGED");
        assert_eq!(counts(&pool).await, (1, 1));

        let foreign_create = run_create(&pool, "company-foreign", raw("12.50"), KEY)
            .await
            .expect_err("foreign company must not replay or overwrite the catalog entry");
        assert_eq!(
            code(&foreign_create),
            "SALES_SERVICE_PRODUCT_SOURCE_CHANGED"
        );
        assert_eq!(counts(&pool).await, (1, 1));
        let foreign_products: i64 =
            sqlx::query_scalar("SELECT count(*) FROM commerce_products WHERE company_id=$1")
                .bind("company-foreign")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(foreign_products, 0);
        let price: i64 = sqlx::query_scalar(
            "SELECT price_minor FROM commerce_products WHERE id=$1 AND company_id=$2",
        )
        .bind(&id)
        .bind(COMPANY)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(price, 1250);
    })
    .await;
}
