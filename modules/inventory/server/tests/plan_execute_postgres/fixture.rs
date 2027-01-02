use erpx_inventory_server::public::inventory_plan_execute::PgInventoryPlanExecutor;
use erpx_inventory_server::public::native_command_http::{
    InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;

pub(super) async fn seed_core(pool: &DatabasePool) {
    let mut seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES('company-1','company','company-1','Company','company-1');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES('branch-1','branch','branch-1','Branch','company-1','company-1','branch-1');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('warehouse-1','company-1','branch-1','W1','Main warehouse','active');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('w-é','company-1','branch-1','WU','Unicode warehouse','active');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,status)VALUES('product-1','company-1','SKU-1','Tracked product',2500,'active');\
         INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,expiry_date,created_by,created_at)VALUES('lot-1','company-1','product-1','lot','L-1','2027-01-01','maker',0);\
         INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor)VALUES('lot-1','warehouse-1',2000,2000);\
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at)VALUES('count-1','company-1','branch-1','warehouse-1','CNT-1','2026-01-10','Cycle count','draft',1,0,'maker','maker',1700000000000,1700000000000);",
    )
    .execute(&mut *seed)
    .await
    .unwrap();
    seed.commit().await.unwrap();
}

pub(super) async fn run_kind(
    pool: &DatabasePool,
    headers: &HeaderMap,
    kind: &'static str,
    values: Vec<serde_json::Value>,
) -> Result<serde_json::Value, BusinessError> {
    PgInventoryPlanExecutor::new(pool.clone())
        .execute_plan(InventoryPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company_id: "",
            headers,
            kind,
            values: &values,
            actor: None,
        })
        .await
}
