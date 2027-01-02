use erpx_inventory_server::public::native_transit_reads::{
    InventoryTransitRead, PgInventoryTransitRead, TransitDetailRequest,
};
use erpx_inventory_server::public::transfer_record_purchase::{
    TransferRecordActor, transfer_source_read_scope_records_enforced,
};
use sqlx::Row;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::json;

pub(super) async fn seed_guard(pool: &DatabasePool) {
    let mut guard_seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES('branch-2','branch','branch-2','Branch 2','company-1','company-1','branch-2');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES('branch-9','branch','branch-9','Branch 9','company-1','company-1','branch-9');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('warehouse-2','company-1','branch-2','W2','Second warehouse','active');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES('warehouse-3','company-1','branch-2','W3','Third warehouse','active');\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('company-1','guard_full','Guard full',false,1,'active');\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('company-1','guard_readonly','Guard readonly',false,1,'active');\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('company-1','guard_prepare','Guard prepare',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('company-1','guard_full',1,'[\"inventory.read\",\"inventory.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','maker',1700000000000);\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('company-1','guard_readonly',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','maker',1700000000000);\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('company-1','guard_prepare',1,'[\"inventory.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','maker',1700000000000);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-1','user-1','guard_full','[]','company-1','branch-1',0,9007199254740991,NULL,'manual',1,'holding',NULL);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-2','user-1','guard_readonly','[]','company-1','branch-1',0,9007199254740991,NULL,'manual',1,'holding',NULL);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-3','user-1','guard_prepare','[]','company-1','branch-1',0,9007199254740991,NULL,'manual',1,'holding',NULL);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-4','user-1','guard_full','[]','company-1','branch-9',0,9007199254740991,NULL,'manual',1,'branch','branch-9');\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-5','user-1','guard_full','[]','company-1','branch-1',0,9007199254740991,1700000000000,'manual',1,'holding',NULL);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-6','user-suspended','guard_full','[]','company-1','branch-1',0,9007199254740991,NULL,'manual',1,'holding',NULL);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-7','user-1','guard_full','[]','company-1','branch-1',0,9007199254740991,NULL,'manual',1,'department','department-1');\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-8','user-1','guard_full','[]','company-1','branch-1',0,1,NULL,'manual',1,'holding',NULL);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,connection_id,identity_id,version,emergency_until)VALUES('company-1','user-suspended','principal-suspended',NULL,'suspended','local',NULL,NULL,1,NULL);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-1','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-1','2026-01-10','Fixture transfer','posted',3,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-plain','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-PLAIN','2026-01-10','Fixture transfer','draft',1,2500,'maker','maker','approver','direct',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-2','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-2','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-3','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-3','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-4','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-4','2026-01-10','Fixture transfer','draft',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-5','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-5','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','direct',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-6','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-6','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-7','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-7','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-8','company-1','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-8','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at)VALUES('transfer-9','company-1','warehouse-1','warehouse-2','branch-9','branch-9',1,1,'TR-9','2026-01-10','Fixture transfer','posted',1,2500,'maker','maker','approver','transit',1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-1','transfer-1','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-2','transfer-2','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','other-approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-3','transfer-3','company-1','warehouse-1','warehouse-2','branch-1','branch-2','in_transit','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-4','transfer-4','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-5','transfer-5','company-1','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-6','transfer-6','company-2','warehouse-1','warehouse-2','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-7','transfer-7','company-1','warehouse-1','warehouse-3','branch-1','branch-2','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-8','transfer-8','company-1','warehouse-1','warehouse-2','branch-2','branch-1','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at)VALUES('transit-9','transfer-9','company-1','warehouse-1','warehouse-2','branch-9','branch-9','awaiting_dispatch','2026-01-20','THB','chart-1','acct-1','maker','approver',1,1700000000000,1700000000000);\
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
    .execute(&mut *guard_seed)
    .await
    .unwrap();
    guard_seed.commit().await.unwrap();
}

pub(super) async fn detail_and_source(pool: &DatabasePool, headers: &HeaderMap) {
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
    let wrong_branch_req = TransitDetailRequest {
        id: "transit-1".to_owned(),
        company: "company-1".to_owned(),
        branch: Some("branch-9".to_owned()),
    };
    let wrong_branch = transit_reader
        .detail(&wrong_branch_req)
        .await
        .expect_err("wrong-branch transit detail is not found");
    assert_eq!(wrong_branch.code, "TRANSIT_NOT_FOUND");

    let source = super::fixture::run_kind(pool, headers, 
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

    let source_branchless = super::fixture::run_kind(pool, headers, 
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

    let source_company_join = super::fixture::run_kind(pool, headers, 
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

    let source_wrong_company = super::fixture::run_kind(pool, headers, 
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

    let source_wrong_branch = super::fixture::run_kind(pool, headers, 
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

    let source_warehouse_mismatch = super::fixture::run_kind(pool, headers, 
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

    let source_branch_mismatch = super::fixture::run_kind(pool, headers, 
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

    let target_warehouse_mismatch = super::fixture::run_kind(pool, headers, 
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

    let target_branch_mismatch = super::fixture::run_kind(pool, headers, 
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

    let delivery_mode_mismatch = super::fixture::run_kind(pool, headers, 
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

    workspace_record_scope(pool).await;
}

async fn scope_top_id(pool: &DatabasePool, actor: &TransferRecordActor) -> String {
    let (where_sql, binds) = transfer_source_read_scope_records_enforced(actor);
    assert_eq!(where_sql.matches('?').count(), binds.len());
    let mut numbered = String::new();
    let mut bind = 2usize;
    for ch in where_sql.chars() {
        if ch == '?' {
            numbered.push('$');
            numbered.push_str(&bind.to_string());
            bind += 1;
        } else {
            numbered.push(ch);
        }
    }
    let sql = format!(
        "SELECT id FROM workspace_records WHERE company_id=$1 AND {numbered} ORDER BY updated_at DESC LIMIT 1"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind("company-1");
    for bind in &binds {
        query = query.bind(bind.as_deref());
    }
    let row = query
        .fetch_one(pool.raw())
        .await
        .expect("workspace record scope query returns the top row");
    row.get::<String, _>(0)
}

pub(super) async fn workspace_record_scope(pool: &DatabasePool) {
    let mut seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,source,version,scope_kind,scope_node_id)VALUES('assignment-g15a','user-1','guard_full','[]','company-1','branch-1',0,9007199254740991,NULL,'manual',1,'holding',NULL);\
         INSERT INTO workspace_records(module_id,id,section_id,title,description,status,fields_json,company_id,created_by,updated_by,created_at,updated_at)VALUES('inventory','record-shared-g15a','transfers','Shared Stock reference','','draft','{}','company-1','user-1','user-1',1700000000100,1700000000100);\
         INSERT INTO workspace_records(module_id,id,section_id,title,description,status,fields_json,company_id,created_by,updated_by,created_at,updated_at)VALUES('inventory','transfer-1','transfers','Private approved warehouse transfer','','draft','{}','company-1','user-1','user-1',1700000000200,1700000000200);\
         INSERT INTO workspace_records(module_id,id,section_id,title,description,status,fields_json,company_id,created_by,updated_by,created_at,updated_at)VALUES('inventory','transit-1','transfers','Private warehouse transit','','draft','{}','company-1','user-1','user-1',1700000000300,1700000000300);",
    )
    .execute(&mut *seed)
    .await
    .unwrap();
    seed.commit().await.unwrap();

    let actor = TransferRecordActor {
        company_id: "company-1".to_owned(),
        branch_id: None,
        department_id: None,
        assignment_id: "assignment-g15a".to_owned(),
        user_id: "user-1".to_owned(),
        role: "guard_full".to_owned(),
        permissions: vec!["inventory.read".to_owned()],
    };
    assert_eq!(
        scope_top_id(pool, &actor).await,
        "record-shared-g15a",
        "enforced without supply grant keeps only the shared row"
    );

    let mut grant_seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company-1','supply',1,'active',0,9007199254740991,1,'Fixture purchase','Fixture evidence',1700000000000);\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'grant-g15a-'||package_id,'company-1',package_id,'fixture-a','fixture-hash',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1700000000000 FROM company_package_grants WHERE company_id='company-1' AND package_id='supply';",
    )
    .execute(&mut *grant_seed)
    .await
    .unwrap();
    grant_seed.commit().await.unwrap();
    assert_eq!(
        scope_top_id(pool, &actor).await,
        "transit-1",
        "active supply grant exposes the private transit row"
    );

    let mut drain_seed = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "UPDATE company_package_grants SET state='draining',version=version+1,updated_at=1700000001000 WHERE company_id='company-1' AND package_id='supply';\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'draining-g15a-'||package_id,'company-1',package_id,'fixture-a','fixture-draining',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1700000001000 FROM company_package_grants WHERE company_id='company-1' AND package_id='supply';",
    )
    .execute(&mut *drain_seed)
    .await
    .unwrap();
    drain_seed.commit().await.unwrap();
    assert_eq!(
        scope_top_id(pool, &actor).await,
        "transit-1",
        "draining supply grant retains the private transit history row"
    );

    sqlx::query(
        "UPDATE assignments SET revoked_at=floor(extract(epoch FROM clock_timestamp())*1000)::bigint,version=version+1 WHERE id='assignment-g15a'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    assert_eq!(
        scope_top_id(pool, &actor).await,
        "record-shared-g15a",
        "revoked assignment returns to the shared row only"
    );
}

pub(super) async fn seed_detail(pool: &DatabasePool) {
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
}

pub(super) async fn nonempty_detail(pool: &DatabasePool) {
    let transit_reader = PgInventoryTransitRead::new(pool.clone());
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
}
