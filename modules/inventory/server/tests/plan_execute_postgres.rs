use erpx_inventory_server::public::inventory_plan_execute::{
    PgInventoryPlanExecutor, execute_plan, execute_plan_statement,
    transaction_required,
};
use erpx_inventory_server::public::native_command_http::{
    InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
    migrate_database,
};
use serde_json::json;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::str::FromStr;
use std::time::Duration;

#[tokio::test]
async fn plan_executor_reads_guards_locks_and_writes_on_postgres() {
    let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
        eprintln!("skipping plan_execute_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    };
    if admin_url.trim().is_empty() {
        eprintln!("skipping plan_execute_postgres: ERPX_TEST_ADMIN_URL empty");
        return;
    }
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid admin URL");
    assert_eq!(admin_options.get_port(), 5432);
    assert_eq!(admin_options.get_database(), Some("postgres"));
    assert_eq!(admin_options.get_username(), "erpx_test_admin");
    let mut admin =
        PgConnection::connect_with(&admin_options).await.expect("admin unavailable");
    let token = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("erpx_dev_rust_{token}");
    let lease = format!("erpx-rust-test:{token}");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let cleanup_name = name.clone();
    let cleanup_options = admin_options.clone();
    let result = tokio::spawn(async move {
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 4,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        run(&pool, &name).await;
        (admin, name, lease)
    })
    .await;
    let (mut admin, name, lease) = match result {
        Ok(values) => values,
        Err(error) => {
            let mut cleanup_admin = PgConnection::connect_with(&cleanup_options)
                .await
                .unwrap();
            let drop_result = sqlx::raw_sql(AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS \"{cleanup_name}\""
            )))
            .execute(&mut cleanup_admin)
            .await;
            drop(drop_result);
            std::panic::resume_unwind(error.into_panic());
        }
    };
    let ownership = sqlx::query(
        "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
    )
    .bind(&name)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
    assert_eq!(ownership.get::<String, _>("lease"), lease);
    for attempt in 0..30 {
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
        {
            Ok(_) => break,
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55006")
                    && attempt < 29 =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(error) => panic!("cleanup failed: {error}"),
        }
    }
}

async fn run(pool: &DatabasePool, _name: &str) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite).await.unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations).await.unwrap();
    let mut seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES('company-1','company','company-1','Company','company-1');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES('branch-1','branch','branch-1','Branch','company-1','company-1','branch-1');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('warehouse-1','company-1','branch-1','W1','Main warehouse','active');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,status)VALUES('product-1','company-1','SKU-1','Tracked product',2500,'active');\
         INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,expiry_date,created_by,created_at)VALUES('lot-1','company-1','product-1','lot','L-1','2027-01-01','maker',0);\
         INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor)VALUES('lot-1','warehouse-1',2000,2000);\
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at)VALUES('count-1','company-1','branch-1','warehouse-1','CNT-1','2026-01-10','Cycle count','draft',1,0,'maker','maker',1700000000000,1700000000000);",
    )
    .execute(&mut *seed)
    .await
    .unwrap();
    seed.commit().await.unwrap();

    let headers = HeaderMap::new();
    let executor = PgInventoryPlanExecutor::new(pool.clone());
    let run_kind = |kind: &'static str, values: Vec<serde_json::Value>| {
        let executor = PgInventoryPlanExecutor::new(pool.clone());
        let headers_ref = &headers;
        async move {
            executor
                .execute_plan(InventoryPlanExecuteRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    company_id: "",
                    headers: headers_ref,
                    kind,
                    values: &values,
                })
                .await
        }
    };

    let read = run_kind("inventory_rd_count_status", vec![json!("count-1"), json!("company-1")])
        .await
        .expect("count status read");
    assert_eq!(read["rows"][0]["status"], "draft");

    let other_tenant = run_kind("inventory_rd_count_status", vec![json!("count-1"), json!("company-2")])
        .await
        .expect("cross-tenant read returns no rows");
    assert_eq!(other_tenant["rows"], json!([]));

    let missing = run_kind("inventory_rd_count_status", vec![json!("missing"), json!("company-1")])
        .await
        .expect("missing read returns no rows");
    assert_eq!(missing["rows"], json!([]));

    let guard_blocked = run_kind("inventory_guard_no_lot_balance", vec![json!("lot-1"), json!("warehouse-1")])
        .await
        .expect("guard executes");
    assert_eq!(guard_blocked["rows"][0]["allowed"], false);
    let guard_open = run_kind("inventory_guard_no_lot_balance", vec![json!("lot-x"), json!("warehouse-1")])
        .await
        .expect("guard executes");
    assert_eq!(guard_open["rows"][0]["allowed"], true);

    let lock = run_kind("inventory_lock_count_attachment_count", vec![json!("count-1"), json!("company-1")])
        .await
        .expect("row lock executes in executor transaction");
    assert_eq!(lock["rows"][0]["id"], "count-1");
    let lock_other = run_kind("inventory_lock_count_attachment_count", vec![json!("count-1"), json!("company-2")])
        .await
        .expect("cross-tenant lock returns no rows");
    assert_eq!(lock_other["rows"], json!([]));

    let table_lock = run_kind("inventory_lock_company_package_grants", vec![])
        .await
        .expect("table lock executes in executor transaction");
    assert!(table_lock.get("affected").is_some() || table_lock.get("rows").is_some());

    let write = run_kind(
        "inventory_write_attachment_version_counts",
        vec![json!(1700000001000_i64), json!("count-1"), json!(1)],
    )
    .await
    .expect("version step writes");
    assert_eq!(write["affected"], 1);
    let stale = run_kind(
        "inventory_write_attachment_version_counts",
        vec![json!(1700000002000_i64), json!("count-1"), json!(1)],
    )
    .await
    .expect("stale version step is a no-op write");
    assert_eq!(stale["affected"], 0);

    let upsert = run_kind(
        "inventory_stmt_15",
        vec![json!("warehouse-1"), json!("product-1"), json!(1000_i64), json!(500_i64)],
    )
    .await
    .expect("stock upsert writes");
    assert_eq!(upsert["affected"], 1);
    let upsert_again = run_kind(
        "inventory_stmt_15",
        vec![json!("warehouse-1"), json!("product-1"), json!(1000_i64), json!(500_i64)],
    )
    .await
    .expect("stock upsert conflict increments");
    assert_eq!(upsert_again["affected"], 1);
    let unicode_upsert = run_kind(
        "inventory_stmt_15",
        vec![json!("w-\u{00e9}"), json!("product-1"), json!(7_i64), json!(3_i64)],
    )
    .await
    .expect("unicode warehouse upsert writes");
    assert_eq!(unicode_upsert["affected"], 1);

    let mut verify = pool.raw().acquire().await.unwrap();
    let stock: (i64, i64, i64) = sqlx::query_as(
        "SELECT quantity_milli,value_minor,version FROM commerce_stock WHERE warehouse_id=$1 AND product_id=$2",
    )
    .bind("warehouse-1")
    .bind("product-1")
    .fetch_one(&mut *verify)
    .await
    .unwrap();
    assert_eq!(stock, (2000, 1000, 2));
    let unicode_stock: i64 = sqlx::query_scalar(
        "SELECT quantity_milli FROM commerce_stock WHERE warehouse_id=$1 AND product_id=$2",
    )
    .bind("w-\u{00e9}")
    .bind("product-1")
    .fetch_one(&mut *verify)
    .await
    .unwrap();
    assert_eq!(unicode_stock, 7);

    let row = run_kind("inventory_rd_stock_count_row", vec![json!("company-1"), json!("count-1")])
        .await
        .expect("stock count row read");
    assert_eq!(row["rows"][0]["version"], 2);
    assert_eq!(row["rows"][0]["status"], "draft");

    let forged = executor
        .execute_plan(InventoryPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: "",
            headers: &headers,
            kind: "inventory_rd_not_registered",
            values: &[json!("count-1")],
        })
        .await
        .expect_err("forged kind fails closed");
    assert_eq!(forged.code, "INVENTORY_PLAN_EXECUTE_INVALID");

    let wrong_arity = executor
        .execute_plan(InventoryPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: "",
            headers: &headers,
            kind: "inventory_rd_count_status",
            values: &[json!("count-1")],
        })
        .await
        .expect_err("wrong arity fails closed");
    assert_eq!(wrong_arity.code, "INVENTORY_PLAN_EXECUTE_INVALID");

    let oversized = executor
        .execute_plan(InventoryPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: "",
            headers: &headers,
            kind: "inventory_rd_count_status",
            values: &[json!("\u{00e9}".repeat(16 * 1024 + 1)), json!("company-1")],
        })
        .await
        .expect_err("oversized scalar text fails closed");
    assert_eq!(oversized.code, "INVENTORY_PLAN_EXECUTE_INVALID");

    let mut connection = pool.raw().acquire().await.unwrap();
    let lock_without_tx = execute_plan_statement(
        &mut connection,
        "SELECT id FROM inventory_counts WHERE id=? AND company_id=? FOR SHARE",
        &[json!("count-1"), json!("company-1")],
        false,
    )
    .await
    .expect_err("lock outside a transaction fails closed");
    assert_eq!(lock_without_tx.code, transaction_required().code);

    let direct = execute_plan(
        &mut *connection,
        "inventory_rd_count_status",
        &[json!("count-1"), json!("company-1")],
    )
    .await
    .expect("direct connection execution");
    assert_eq!(direct["rows"][0]["status"], "draft");
}
