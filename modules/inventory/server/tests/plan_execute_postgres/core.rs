use erpx_inventory_server::public::inventory_plan_execute::{
    PgInventoryPlanExecutor, execute_plan, execute_plan_statement, transaction_required,
};
use erpx_inventory_server::public::native_command_http::{
    InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::json;

pub(super) async fn core(pool: &DatabasePool, headers: &HeaderMap) {
    let executor = PgInventoryPlanExecutor::new(pool.clone());
    let read = super::fixture::run_kind(pool, headers, "inventory_rd_count_status", vec![json!("count-1"), json!("company-1")])
        .await
        .expect("count status read");
    assert_eq!(read["rows"][0]["status"], "draft");

    let other_tenant = super::fixture::run_kind(pool, headers, "inventory_rd_count_status", vec![json!("count-1"), json!("company-2")])
        .await
        .expect("cross-tenant read returns no rows");
    assert_eq!(other_tenant["rows"], json!([]));

    let missing = super::fixture::run_kind(pool, headers, "inventory_rd_count_status", vec![json!("missing"), json!("company-1")])
        .await
        .expect("missing read returns no rows");
    assert_eq!(missing["rows"], json!([]));

    let guard_blocked = super::fixture::run_kind(pool, headers, "inventory_guard_no_lot_balance", vec![json!("lot-1"), json!("warehouse-1")])
        .await
        .expect("guard executes");
    assert_eq!(guard_blocked["rows"][0]["allowed"], false);
    let guard_open = super::fixture::run_kind(pool, headers, "inventory_guard_no_lot_balance", vec![json!("lot-x"), json!("warehouse-1")])
        .await
        .expect("guard executes");
    assert_eq!(guard_open["rows"][0]["allowed"], true);

    let lock = super::fixture::run_kind(pool, headers, "inventory_lock_count_attachment_count", vec![json!("count-1"), json!("company-1")])
        .await
        .expect("row lock executes in executor transaction");
    assert_eq!(lock["rows"][0]["id"], "count-1");
    let lock_other = super::fixture::run_kind(pool, headers, "inventory_lock_count_attachment_count", vec![json!("count-1"), json!("company-2")])
        .await
        .expect("cross-tenant lock returns no rows");
    assert_eq!(lock_other["rows"], json!([]));

    let table_lock = super::fixture::run_kind(pool, headers, "inventory_lock_company_package_grants", vec![])
        .await
        .expect("table lock executes in executor transaction");
    assert!(table_lock.get("affected").is_some() || table_lock.get("rows").is_some());

    let write = super::fixture::run_kind(pool, headers, 
        "inventory_write_attachment_version_counts",
        vec![json!(1700000001000_i64), json!("count-1"), json!(1)],
    )
    .await
    .expect("version step writes");
    assert_eq!(write["affected"], 1);
    let stale = super::fixture::run_kind(pool, headers, 
        "inventory_write_attachment_version_counts",
        vec![json!(1700000002000_i64), json!("count-1"), json!(1)],
    )
    .await
    .expect("stale version step is a no-op write");
    assert_eq!(stale["affected"], 0);

    let upsert = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_15",
        vec![json!("warehouse-1"), json!("product-1"), json!(1000_i64), json!(500_i64)],
    )
    .await
    .expect("stock upsert writes");
    assert_eq!(upsert["affected"], 1);
    let upsert_again = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_15",
        vec![json!("warehouse-1"), json!("product-1"), json!(1000_i64), json!(500_i64)],
    )
    .await
    .expect("stock upsert conflict increments");
    assert_eq!(upsert_again["affected"], 1);
    let unicode_upsert = super::fixture::run_kind(pool, headers, 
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

    let mut order_seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)VALUES('party-1','company-1','customer','CUS-1','Fixture customer','THB',1700000000000,1700000000000);\
         INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at)VALUES('order-1','company-1','branch-1','sales','ORD-1','party-1','warehouse-1','THB','2026-01-10','2026-01-12',2500,0,'maker',1700000000000,1700000000000);\
         INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal)VALUES('line-1','order-1','product-1','Fixture line',1000,2500,0,2500,0,1);",
    )
    .execute(&mut *order_seed)
    .await
    .unwrap();
    order_seed.commit().await.unwrap();

    let reserve_insert = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_1",
        vec![
            json!("res-1"),
            json!("line-1"),
            json!("warehouse-1"),
            json!("product-1"),
            json!(500_i64),
            json!(1700003600000_i64),
            json!("maker"),
            json!("fixture"),
            json!(1700000000000_i64),
        ],
    )
    .await
    .expect("reservation insert writes");
    assert_eq!(reserve_insert["affected"], 1);

    let reserve_release = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_2",
        vec![json!(200_i64), json!("released fixture"), json!("res-1")],
    )
    .await
    .expect("reservation release writes");
    assert_eq!(reserve_release["affected"], 1);

    let reserve_missing = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_2",
        vec![json!(200_i64), json!("released fixture"), json!("res-missing")],
    )
    .await
    .expect("missing reservation release is a no-op write");
    assert_eq!(reserve_missing["affected"], 0);

    let balance_upsert = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_3",
        vec![json!("lot-1"), json!("warehouse-1"), json!(250_i64), json!(250_i64)],
    )
    .await
    .expect("lot balance upsert writes");
    assert_eq!(balance_upsert["affected"], 1);

    let balance_release = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_5",
        vec![json!(250_i64), json!(250_i64), json!("lot-1"), json!("warehouse-1")],
    )
    .await
    .expect("lot balance release writes");
    assert_eq!(balance_release["affected"], 1);

    let lot_activate = super::fixture::run_kind(pool, headers, "inventory_stmt_4", vec![json!("lot-1")])
        .await
        .expect("lot activation writes");
    assert_eq!(lot_activate["affected"], 1);

    let lot_status = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_6",
        vec![json!("lot-1"), json!("lot-1")],
    )
    .await
    .expect("lot status derivation writes");
    assert_eq!(lot_status["affected"], 1);

    let lot_move = super::fixture::run_kind(pool, headers, 
        "inventory_stmt_7",
        vec![
            json!("move-1"),
            json!("lot-1"),
            json!("warehouse-1"),
            json!("fixture"),
            json!("src-1"),
            json!(250_i64),
            json!(250_i64),
            json!("2026-01-10"),
            json!("maker"),
            json!(1700000000000_i64),
        ],
    )
    .await
    .expect("lot move insert writes");
    assert_eq!(lot_move["affected"], 1);

    let cancel_release = super::fixture::run_kind(pool, headers, "inventory_stmt_8", vec![json!("order-1")])
        .await
        .expect("order cancellation release writes");
    assert_eq!(cancel_release["affected"], 1);

    let mut stmt_verify = pool.raw().acquire().await.unwrap();
    let reservation: (i64, Option<String>) = sqlx::query_as(
        "SELECT released_milli,release_reason FROM inventory_order_reservations WHERE id=$1",
    )
    .bind("res-1")
    .fetch_one(&mut *stmt_verify)
    .await
    .unwrap();
    assert_eq!(reservation, (500, Some("Source order cancelled".to_owned())));
    let balance: (i64, i64) = sqlx::query_as(
        "SELECT quantity_milli,value_minor FROM inventory_lot_balances WHERE lot_id=$1 AND warehouse_id=$2",
    )
    .bind("lot-1")
    .bind("warehouse-1")
    .fetch_one(&mut *stmt_verify)
    .await
    .unwrap();
    assert_eq!(balance, (2000, 2000));
    let lot_status_value: String =
        sqlx::query_scalar("SELECT status FROM inventory_lots WHERE id=$1")
            .bind("lot-1")
            .fetch_one(&mut *stmt_verify)
            .await
            .unwrap();
    assert_eq!(lot_status_value, "active");
    let move_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM inventory_lot_moves WHERE id=$1")
            .bind("move-1")
            .fetch_one(&mut *stmt_verify)
            .await
            .unwrap();
    assert_eq!(move_count, 1);

    let row = super::fixture::run_kind(pool, headers, "inventory_rd_stock_count_row", vec![json!("company-1"), json!("count-1")])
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
            actor: None,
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
            actor: None,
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
            actor: None,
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

    let transit_free = execute_plan(
        &mut *connection,
        "inventory_guard_attachment_owner_transit",
        &[],
    )
    .await
    .expect_err("free transit execution requires actor");
    assert_eq!(transit_free.code, "INVENTORY_ACTOR_FORBIDDEN");
    let parent_free = execute_plan(
        &mut *connection,
        "inventory_guard_attachment_owner_transfers_transit_parent",
        &[],
    )
    .await
    .expect_err("free parent execution requires actor");
    assert_eq!(parent_free.code, "INVENTORY_ACTOR_FORBIDDEN");
}
