use erpx_inventory_server::public::inventory_plan_execute::{
    PgInventoryPlanExecutor, execute_plan, execute_plan_statement,
    transaction_required,
};
use erpx_inventory_server::public::native_command_http::{
    InventoryPlanExecutePort, InventoryPlanExecuteRequest,
};
use erpx_inventory_server::public::native_transit_reads::{
    InventoryTransitRead, PgInventoryTransitRead, TransitDetailRequest,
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

fn url_password_nonempty(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest
        .split(|c| c == '/' || c == '?' || c == '#')
        .next()
        .unwrap_or_default();
    let Some((userinfo, _)) = authority.rsplit_once('@') else {
        return false;
    };
    userinfo
        .split_once(':')
        .is_some_and(|(_, password)| !password.is_empty())
}

fn approved_admin_options(url: &str) -> Option<(PgConnectOptions, bool)> {
    if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
        return None;
    }
    if url.contains('?') || url.contains('#') {
        return None;
    }
    let options = PgConnectOptions::from_str(url).ok()?;
    let forwarded = match options.get_port() {
        5432 => false,
        49152 => true,
        _ => return None,
    };
    if options.get_host() != "127.0.0.1"
        || options.get_socket().is_some()
        || options.get_options().is_some()
        || !url_password_nonempty(url)
        || options.get_username() != "erpx_test_admin"
        || options.get_database() != Some("postgres")
    {
        return None;
    }
    Some((
        options.ssl_mode(sqlx::postgres::PgSslMode::Disable),
        forwarded,
    ))
}

fn identity_port_approved(port: &str) -> bool {
    port == "5432"
}

#[test]
fn approved_admin_options_accepts_exact_loopback_endpoints() {
    for port in [5432, 49152] {
        let url = format!("postgres://erpx_test_admin:fixture@127.0.0.1:{port}/postgres");
        let (_, forwarded) = approved_admin_options(&url).unwrap();
        assert_eq!(forwarded, port == 49152);
    }
    assert!(
        approved_admin_options("postgresql://erpx_test_admin:fixture@127.0.0.1:49152/postgres")
            .is_some()
    );
    assert!(
        approved_admin_options("postgres://erpx_test_admin:fixture@127.0.0.1/postgres").is_some()
    );
}

#[test]
fn approved_admin_options_rejects_malformed_and_permuted_urls() {
    for url in [
        "",
        "postgres://",
        "mysql://erpx_test_admin:fixture@127.0.0.1:5432/postgres",
        "host=127.0.0.1 port=5432 user=erpx_test_admin dbname=postgres password=fixture",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49153/postgres",
        "postgres://erpx_test_admin:fixture@localhost:49152/postgres",
        "postgres://erpx_test_admin:fixture@[::1]:49152/postgres",
        "postgres://erpx_test_admin:fixture@127.0.0.2:49152/postgres",
        "postgres://erpx_test_admin:fixture@192.0.2.1:5432/postgres",
        "postgres://erpx_test_admin:fixture@127.0.0.1:5432/erpx_dev_control",
        "postgres://other:fixture@127.0.0.1:5432/postgres",
        "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
        "postgres://erpx_test_admin:@127.0.0.1:5432/postgres",
        "postgres://erpx_test_admin:fixture@127.0.0.1:5432/postgres?host=127.0.0.1",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres?port=5433",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres?sslmode=require",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres?options=-c%20a%3Db",
        "postgres://erpx_test_admin:fixture@127.0.0.1:49152/postgres#fragment",
    ] {
        assert!(approved_admin_options(url).is_none(), "{url}");
    }
}

#[test]
fn identity_port_approved_rejects_wrong_server_port() {
    assert!(identity_port_approved("5432"));
    assert!(!identity_port_approved("49152"));
    assert!(!identity_port_approved("5433"));
    assert!(!identity_port_approved(""));
}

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
    let (admin_options, forwarded) =
        approved_admin_options(&admin_url).expect("admin endpoint not approved");
    let mut admin =
        PgConnection::connect_with(&admin_options).await.expect("admin unavailable");
    if forwarded {
        let identity = sqlx::query(
            "SELECT current_user::text AS identity_user, current_database() AS identity_db, current_setting('port') AS identity_port",
        )
        .fetch_one(&mut admin)
        .await
        .expect("admin identity unavailable");
        assert_eq!(identity.get::<String, _>("identity_user"), "erpx_test_admin");
        assert_eq!(identity.get::<String, _>("identity_db"), "postgres");
        assert!(identity_port_approved(
            &identity.get::<String, _>("identity_port")
        ));
    }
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
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at)VALUES('count-1','company-1','branch-1','warehouse-1','CNT-1','2026-01-10','Cycle count','draft',1,0,'maker','maker',1700000000000,1700000000000);\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES('branch-2','branch','branch-2','Branch 2','company-1','company-1','branch-2');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('warehouse-2','company-1','branch-2','W2','Second warehouse','active');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('warehouse-3','company-1','branch-2','W3','Third warehouse','active');\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-1','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-1','2026-01-10','Fixture transfer','posted',3,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-6','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-6','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-1','transfer-1','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-6','transfer-6','company-2','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-10','company-1','warehouse-3','warehouse-2','branch-1','branch-2',1,1,'TR-10','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-11','company-1','warehouse-1','warehouse-2','branch-2','branch-2',1,1,'TR-11','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-12','company-1','warehouse-1','warehouse-3','branch-1','branch-2',1,1,'TR-12','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-13','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-13','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-14','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-14','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','direct',1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-10','transfer-10','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-11','transfer-11','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-12','transfer-12','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-13','transfer-13','company-1','warehouse-1','warehouse-2','branch-1','branch-1','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-14','transfer-14','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);",
    )
    .execute(&mut *seed)
    .await
    .unwrap();
    seed.commit().await.unwrap();
    let transit_reader = PgInventoryTransitRead::new(pool.clone());
    let transit_req = TransitDetailRequest {
        id: "transit-1".to_owned(),
        company: "company-1".to_owned(),
        branch: Some("branch-1".to_owned()),
    };
    let transit_detail = transit_reader
        .detail(&transit_req)
        .await
        .expect("transit detail executes on seeded row");
    assert_eq!(transit_detail.transit["id"], "transit-1");
    assert_eq!(transit_detail.transit["company_id"], "company-1");
    assert_eq!(transit_detail.transit["number"], "TR-1");
    assert_eq!(transit_detail.transit["source_name"], "Main warehouse");
    assert_eq!(transit_detail.transit["target_name"], "Second warehouse");
    assert!(transit_detail.lines.is_empty());
    assert!(transit_detail.lots.is_empty());
    assert!(transit_detail.events.is_empty());
    let cross_req = TransitDetailRequest {
        id: "transit-1".to_owned(),
        company: "company-2".to_owned(),
        branch: None,
    };
    let cross_company = transit_reader
        .detail(&cross_req)
        .await
        .expect_err("cross-company transit detail is not found");
    assert_eq!(cross_company.code, "TRANSIT_NOT_FOUND");
    let cross_seed_req = TransitDetailRequest {
        id: "transit-6".to_owned(),
        company: "company-1".to_owned(),
        branch: None,
    };
    let cross_company_seed = transit_reader
        .detail(&cross_seed_req)
        .await
        .expect_err("other-company seeded transit detail is not found");
    assert_eq!(cross_company_seed.code, "TRANSIT_NOT_FOUND");
    let mut detail_seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('detail-transfer-1','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-DETAIL-1','2026-01-10','Fixture detail transfer','posted',1,2000,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,dispatched_by,dispatch_date,version,created_at,updated_at)VALUES('transit-detail-1','detail-transfer-1','company-1','warehouse-1','warehouse-2','branch-1','branch-2','in_transit','2026-01-20','THB','chart-1','acct-1','maker','approver','maker','2026-01-11',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transfer_lines(id,transfer_id,product_id,product_version,description,unit,quantity_milli,value_minor,source_quantity_milli,source_value_minor,source_version,ordinal)VALUES('transfer-line-detail-1','detail-transfer-1','product-1',1,'Tracked product','each',2000,2000,2000,2000,1,1);\
         INSERT INTO inventory_transit_lines(id,transit_id,source_line_id,product_id,quantity_milli,value_minor,received_milli,lost_milli,settled_value_minor)VALUES('transit-line-detail-1','transit-detail-1','transfer-line-detail-1','product-1',2000,2000,0,0,0);\
         INSERT INTO inventory_transit_lots(id,transit_line_id,lot_id,quantity_milli,value_minor,received_milli,lost_milli,settled_value_minor)VALUES('transit-lot-detail-1','transit-line-detail-1','lot-1',2000,2000,0,0,0);\
         INSERT INTO inventory_transit_events(id,transit_id,line_id,kind,quantity_milli,value_minor,movement_date,evidence,actor_id,reviewed_version,proposal_id,journal_id,created_at)VALUES('transit-event-detail-dispatch','transit-detail-1','transit-line-detail-1','dispatch',2000,2000,'2026-01-11','Fixture dispatch note','maker',1,NULL,NULL,1700000100000);\
         INSERT INTO inventory_transit_events(id,transit_id,line_id,kind,quantity_milli,value_minor,movement_date,evidence,actor_id,reviewed_version,proposal_id,journal_id,created_at)VALUES('transit-event-detail-loss-a','transit-detail-1','transit-line-detail-1','loss_requested',250,250,'2026-01-12','Fixture transit damage report','maker',1,NULL,NULL,1700000200000);\
         INSERT INTO inventory_transit_events(id,transit_id,line_id,kind,quantity_milli,value_minor,movement_date,evidence,actor_id,reviewed_version,proposal_id,journal_id,created_at)VALUES('transit-event-detail-loss-b','transit-detail-1','transit-line-detail-1','loss_requested',125,125,'2026-01-12','Fixture transit damage report','maker',1,NULL,NULL,1700000300000);\
         INSERT INTO inventory_transit_events(id,transit_id,line_id,kind,quantity_milli,value_minor,movement_date,evidence,actor_id,reviewed_version,proposal_id,journal_id,created_at)VALUES('transit-event-detail-loss-decision','transit-detail-1','transit-line-detail-1','loss_rejected',0,0,'2026-01-13','Fixture loss review','approver',1,'transit-event-detail-loss-b',NULL,1700000400000);\
         INSERT INTO inventory_transit_lot_events(id,event_id,transit_lot_id,quantity_milli,value_minor)VALUES('transit-lot-event-detail-a','transit-event-detail-loss-a','transit-lot-detail-1',250,250);\
         INSERT INTO inventory_transit_lot_events(id,event_id,transit_lot_id,quantity_milli,value_minor)VALUES('transit-lot-event-detail-b','transit-event-detail-loss-b','transit-lot-detail-1',125,125);",
    )
    .execute(&mut *detail_seed)
    .await
    .unwrap();
    detail_seed.commit().await.unwrap();
    let detail_req = TransitDetailRequest {
        id: "transit-detail-1".to_owned(),
        company: "company-1".to_owned(),
        branch: Some("branch-1".to_owned()),
    };
    let detail = transit_reader
        .detail(&detail_req)
        .await
        .expect("nonempty transit detail executes");
    assert_eq!(detail.transit["id"], "transit-detail-1");
    assert_eq!(detail.transit["company_id"], "company-1");
    assert_eq!(detail.transit["number"], "TR-DETAIL-1");
    assert_eq!(detail.transit["status"], "in_transit");
    assert_eq!(detail.transit["source_name"], "Main warehouse");
    assert_eq!(detail.transit["target_name"], "Second warehouse");
    assert_eq!(detail.transit["pending_losses"], json!(1));
    assert_eq!(detail.transit["pending_loss_authors"], "[\"maker\"]");
    assert_eq!(detail.transit["receivable_count"], json!(1));
    assert_eq!(detail.lines.len(), 1);
    let detail_line = &detail.lines[0];
    assert_eq!(detail_line["id"], "transit-line-detail-1");
    assert_eq!(detail_line["transit_id"], "transit-detail-1");
    assert_eq!(detail_line["source_line_id"], "transfer-line-detail-1");
    assert_eq!(detail_line["product_id"], "product-1");
    assert_eq!(detail_line["sku"], "SKU-1");
    assert_eq!(detail_line["name"], "Tracked product");
    assert_eq!(detail_line["quantity_milli"], json!(2000));
    assert_eq!(detail_line["value_minor"], json!(2000));
    assert_eq!(detail_line["received_milli"], json!(0));
    assert_eq!(detail_line["lost_milli"], json!(0));
    assert_eq!(detail_line["pending_loss_milli"], json!(250));
    assert_eq!(detail.lots.len(), 1);
    let detail_lot = &detail.lots[0];
    assert_eq!(detail_lot["id"], "transit-lot-detail-1");
    assert_eq!(detail_lot["transit_line_id"], "transit-line-detail-1");
    assert_eq!(detail_lot["lot_id"], "lot-1");
    assert_eq!(detail_lot["lot_code"], "L-1");
    assert!(detail_lot["serial_number"].is_null());
    assert_eq!(detail_lot["expiry_date"], "2027-01-01");
    assert_eq!(detail_lot["quantity_milli"], json!(2000));
    assert_eq!(detail_lot["value_minor"], json!(2000));
    assert_eq!(detail_lot["pending_loss_milli"], json!(250));
    assert_eq!(detail.events.len(), 4);
    assert_eq!(detail.events[0]["id"], "transit-event-detail-dispatch");
    assert_eq!(detail.events[0]["kind"], "dispatch");
    assert_eq!(detail.events[0]["quantity_milli"], json!(2000));
    assert_eq!(detail.events[0]["actor_id"], "maker");
    assert!(detail.events[0]["resolution"].is_null());
    assert_eq!(detail.events[1]["id"], "transit-event-detail-loss-a");
    assert_eq!(detail.events[1]["kind"], "loss_requested");
    assert_eq!(detail.events[1]["quantity_milli"], json!(250));
    assert!(detail.events[1]["resolution"].is_null());
    assert_eq!(detail.events[2]["id"], "transit-event-detail-loss-b");
    assert_eq!(detail.events[2]["kind"], "loss_requested");
    assert_eq!(detail.events[2]["quantity_milli"], json!(125));
    assert_eq!(detail.events[2]["resolution"], "loss_rejected");
    assert_eq!(detail.events[3]["id"], "transit-event-detail-loss-decision");
    assert_eq!(detail.events[3]["kind"], "loss_rejected");
    assert_eq!(detail.events[3]["proposal_id"], "transit-event-detail-loss-b");
    let detail_cross_req = TransitDetailRequest {
        id: "transit-detail-1".to_owned(),
        company: "company-2".to_owned(),
        branch: None,
    };
    let detail_cross = transit_reader
        .detail(&detail_cross_req)
        .await
        .expect_err("cross-company nonempty transit detail is not found");
    assert_eq!(detail_cross.code, "TRANSIT_NOT_FOUND");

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

    let source = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            json!("branch-1"),
        ],
    )
    .await
    .expect("transit purchase source read");
    assert_eq!(source["rows"][0]["id"], "transit-1");
    assert_eq!(source["rows"][0]["transfer_id"], "transfer-1");
    assert_eq!(source["rows"][0]["company_id"], "company-1");
    assert_eq!(source["rows"][0]["source_warehouse_id"], "warehouse-1");
    assert_eq!(source["rows"][0]["source_branch_id"], "branch-1");

    let source_branchless = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-1"),
            json!("company-1"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("transit purchase source read without branch scope");
    assert_eq!(source_branchless["rows"][0]["id"], "transit-1");

    let source_company_join = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-6"),
            json!("company-2"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("cross-company transit purchase source returns no rows");
    assert_eq!(source_company_join["rows"], json!([]));

    let source_wrong_company = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-1"),
            json!("company-2"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("wrong-company transit purchase source returns no rows");
    assert_eq!(source_wrong_company["rows"], json!([]));

    let source_wrong_branch = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-1"),
            json!("company-1"),
            json!("branch-9"),
            json!("branch-9"),
            json!("branch-9"),
        ],
    )
    .await
    .expect("wrong-branch transit purchase source returns no rows");
    assert_eq!(source_wrong_branch["rows"], json!([]));

    let source_warehouse_mismatch = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-10"),
            json!("company-1"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("source-warehouse-mismatched transit purchase source returns no rows");
    assert_eq!(source_warehouse_mismatch["rows"], json!([]));

    let source_branch_mismatch = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-11"),
            json!("company-1"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("source-branch-mismatched transit purchase source returns no rows");
    assert_eq!(source_branch_mismatch["rows"], json!([]));

    let target_warehouse_mismatch = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-12"),
            json!("company-1"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("target-warehouse-mismatched transit purchase source returns no rows");
    assert_eq!(target_warehouse_mismatch["rows"], json!([]));

    let target_branch_mismatch = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-13"),
            json!("company-1"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("target-branch-mismatched transit purchase source returns no rows");
    assert_eq!(target_branch_mismatch["rows"], json!([]));

    let delivery_mode_mismatch = run_kind(
        "inventory_rd_transit_purchase_source",
        vec![
            json!("transit-14"),
            json!("company-1"),
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ],
    )
    .await
    .expect("delivery-mode-mismatched transit purchase source returns no rows");
    assert_eq!(delivery_mode_mismatch["rows"], json!([]));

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

    let reserve_insert = run_kind(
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

    let reserve_release = run_kind(
        "inventory_stmt_2",
        vec![json!(200_i64), json!("released fixture"), json!("res-1")],
    )
    .await
    .expect("reservation release writes");
    assert_eq!(reserve_release["affected"], 1);

    let reserve_missing = run_kind(
        "inventory_stmt_2",
        vec![json!(200_i64), json!("released fixture"), json!("res-missing")],
    )
    .await
    .expect("missing reservation release is a no-op write");
    assert_eq!(reserve_missing["affected"], 0);

    let balance_upsert = run_kind(
        "inventory_stmt_3",
        vec![json!("lot-1"), json!("warehouse-1"), json!(250_i64), json!(250_i64)],
    )
    .await
    .expect("lot balance upsert writes");
    assert_eq!(balance_upsert["affected"], 1);

    let balance_release = run_kind(
        "inventory_stmt_5",
        vec![json!(250_i64), json!(250_i64), json!("lot-1"), json!("warehouse-1")],
    )
    .await
    .expect("lot balance release writes");
    assert_eq!(balance_release["affected"], 1);

    let lot_activate = run_kind("inventory_stmt_4", vec![json!("lot-1")])
        .await
        .expect("lot activation writes");
    assert_eq!(lot_activate["affected"], 1);

    let lot_status = run_kind(
        "inventory_stmt_6",
        vec![json!("lot-1"), json!("lot-1")],
    )
    .await
    .expect("lot status derivation writes");
    assert_eq!(lot_status["affected"], 1);

    let lot_move = run_kind(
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

    let cancel_release = run_kind("inventory_stmt_8", vec![json!("order-1")])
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
