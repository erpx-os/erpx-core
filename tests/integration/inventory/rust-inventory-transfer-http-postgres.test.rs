#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_platform_composition::{
    field_service_reservation_read_http::FieldServiceReadScopeHeaders,
    inventory_owner_commands_http::{
        InventoryTransferHttpTarget, inventory_transfer_http_router,
    },
    inventory_transfer_commands::InventoryTransferCommand,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use std::sync::Arc;
use tower::ServiceExt;

async fn seed_sources(pool: &DatabasePool, now: i64) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch','branch','branch','Branch','company','company','branch','active'),('branch-two','branch','branch-two','Second branch','company','company','branch-two','active');
      INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_transfer_operator','Synthetic transfer operator',false,1,'active');
      INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_transfer_operator',1,'[\"inventory.read\",\"inventory.prepare\",\"inventory.transfer.review\",\"module.inventory.read\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0);
      UPDATE assignments SET role='custom_transfer_operator',modules_json='[\"inventory\"]' WHERE id IN ('finance-fixture-a','finance-fixture-b');
      INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse','company','branch','W1','Main warehouse'),('warehouse-two','company','branch-two','W2','Second warehouse');
      INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('untracked','company','U1','Untracked product',1000,'none');
      INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor) VALUES('warehouse','untracked',7000,7000);
      INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('period-transfer','company','FY26','2026-01-01','2026-12-31','open',0);")
      .execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','supply',1,'active',0,$1,1,'Fixture purchase','Fixture evidence',$2),('company','supply-advanced',1,'active',0,$1,1,'Fixture purchase','Fixture evidence',$2)")
        .bind(now + 3_600_000).bind(now).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'grant-'||package_id,'company',package_id,'fixture-a','fixture-hash',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id IN ('supply','supply-advanced')")
        .bind(now).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let assignments: i64 = sqlx::query_scalar("SELECT count(*) FROM assignments WHERE id IN ('finance-fixture-a','finance-fixture-b') AND role='custom_transfer_operator'").fetch_one(pool.raw()).await.unwrap();
    assert_eq!(assignments, 2);
}

async fn post(
    router: &axum::Router,
    p: &review::Prepared,
    actor: &str,
    branch: Option<&str>,
    path: &str,
    key: &str,
    body: &str,
) -> (StatusCode, serde_json::Value) {
    let token = if actor == "fixture-a" {
        &p.maker_token
    } else {
        &p.reviewer_token
    };
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", format!("__Host-erpx-product={}", token.expose()))
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", format!("finance-{actor}"))
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3")
        .header("idempotency-key", key)
        .header("content-type", "application/json");
    if let Some(branch) = branch {
        request = request.header("x-erpx-workspace-branch", branch);
    }
    let request = request.body(Body::from(body.to_owned())).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
    )
}

async fn counts(pool: &DatabasePool, id: &str) -> (i64, i64, i64, i64, i64) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM inventory_transfers WHERE id=$1),\
         (SELECT count(*) FROM inventory_transfer_lines WHERE transfer_id=$1),\
         (SELECT count(*) FROM inventory_transfer_lot_allocations a JOIN inventory_transfer_lines l ON l.id=a.transfer_line_id WHERE l.transfer_id=$1),\
         (SELECT count(*) FROM inventory_transfer_moves WHERE transfer_id=$1),\
         (SELECT count(*) FROM inventory_transfer_decisions WHERE transfer_id=$1)",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await
    .unwrap()
}

async fn stock(pool: &DatabasePool, warehouse: &str) -> (i64, i64) {
    sqlx::query_as(
        "SELECT quantity_milli,value_minor FROM commerce_stock \
         WHERE warehouse_id=$1 AND product_id='untracked'",
    )
    .bind(warehouse)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn receipts(pool: &DatabasePool, key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn side_effects(pool: &DatabasePool, key: &str) -> (i64, i64) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM audit_events WHERE command_id=$1),\
         (SELECT count(*) FROM outbox_events WHERE command_id=$1)",
    )
    .bind(key)
    .fetch_one(&mut *connection)
    .await
    .unwrap()
}

#[tokio::test]
async fn transfer_post_denied_at_source_branch_without_writes_then_succeeds_at_target_branch_and_replays() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        seed_sources(pool, p.system.scenario.clock.now().get()).await;
        let command = InventoryTransferCommand {
            authorizer: p.authorizer.clone(), holding: HoldingId::new("h001").unwrap(),
            company: CompanyId::new("company").unwrap(),
            catalogue: Arc::new(current_package_catalogue().unwrap()),
            clock: p.system.scenario.clock.clone(),
        };
        let router = inventory_transfer_http_router(
            Arc::new(review::account::fixture::account::policy()), Arc::new(FieldServiceReadScopeHeaders),
            vec![InventoryTransferHttpTarget { host: "acme.example.test".into(), holding_slug: "acme".into(), command: Arc::new(command) }],
            false,
        ).unwrap();
        let create_body = r#"{"sourceWarehouseId":"warehouse","targetWarehouseId":"warehouse-two","transferDate":"2026-11-13","reason":"Move replenishment stock","lines":[{"productId":"untracked","quantity":"2"}]}"#;
        let (status, created) = post(&router, &p, "fixture-a", None, "/api/v1/holdings/acme/stock-transfers", "transfer-http-create", create_body).await;
        assert_eq!(status, StatusCode::CREATED, "transfer creation: {created}");
        let id = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(id.as_str(), "transfer-transfer-http-create");
        assert_eq!(created["data"], serde_json::json!({"id": id, "status": "draft", "version": 1}));
        let (status, submitted) = post(&router, &p, "fixture-a", None, &format!("/api/v1/holdings/acme/stock-transfers/{id}/submit"), "transfer-http-submit", r#"{"expectedVersion":1}"#).await;
        assert_eq!(status, StatusCode::OK, "transfer submit: {submitted}");
        assert_eq!(submitted["data"], serde_json::json!({"id": id, "status": "submitted", "version": 2}));
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 0, 0));
        let post_body = r#"{"expectedVersion":2,"reason":"Independent receipt review"}"#;
        let post_path = format!("/api/v1/holdings/acme/stock-transfers/{id}/post");
        let (status, denied) = post(&router, &p, "fixture-b", Some("branch"), &post_path, "transfer-http-post", post_body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "source-branch post: {denied}");
        assert_eq!(denied["error"]["code"], "TRANSFER_ACTION_FORBIDDEN");
        assert!(denied.get("data").is_none(), "source-branch post disclosed result: {denied}");
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 0, 0));
        assert_eq!(receipts(pool, "transfer-http-post").await, 0);
        assert_eq!(side_effects(pool, "transfer-http-post").await, (0, 0));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        let target_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(target_rows, 0);
        let state: (String, i64) = sqlx::query_as("SELECT status,version FROM inventory_transfers WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(state, ("submitted".into(), 2));
        let (status, posted) = post(&router, &p, "fixture-b", Some("branch-two"), &post_path, "transfer-http-post", post_body).await;
        assert_eq!(status, StatusCode::OK, "target-branch post: {posted}");
        assert_eq!(posted["data"], serde_json::json!({"id": id, "status": "posted", "version": 3}));
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 2, 1));
        assert_eq!(receipts(pool, "transfer-http-post").await, 1);
        assert_eq!(side_effects(pool, "transfer-http-post").await, (1, 1));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        assert_eq!(stock(pool, "warehouse-two").await, (2_000, 2_000));
        let row: (String, i64, String) = sqlx::query_as("SELECT status,version,approved_by FROM inventory_transfers WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(row, ("posted".into(), 3, "fixture-b".into()));
        let (status, replay) = post(&router, &p, "fixture-b", Some("branch-two"), &post_path, "transfer-http-post", post_body).await;
        assert_eq!(status, StatusCode::OK, "post replay: {replay}");
        assert_eq!(replay, posted);
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 2, 1));
        assert_eq!(receipts(pool, "transfer-http-post").await, 1);
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        assert_eq!(stock(pool, "warehouse-two").await, (2_000, 2_000));
        sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_transfer_operator',2,'[\"inventory.read\",\"inventory.prepare\",\"module.inventory.read\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0);UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_transfer_operator'").execute(pool.raw()).await.unwrap();
        let (status, revoked) = post(&router, &p, "fixture-b", Some("branch-two"), &post_path, "transfer-http-post", post_body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "replay without review permission: {revoked}");
        assert_eq!(revoked["error"]["code"], "PERMISSION_REQUIRED");
        assert!(revoked.get("data").is_none(), "revoked replay disclosed result: {revoked}");
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 2, 1));
        assert_eq!(receipts(pool, "transfer-http-post").await, 1);
        assert_eq!(side_effects(pool, "transfer-http-post").await, (1, 1));
        let state: (String, i64) = sqlx::query_as("SELECT status,version FROM inventory_transfers WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(state, ("posted".into(), 3));
    }).await;
}

#[tokio::test]
async fn transfer_reject_and_without_prepare_arms_without_writes_then_company_scoped_post() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        seed_sources(pool, p.system.scenario.clock.now().get()).await;
        let command = InventoryTransferCommand {
            authorizer: p.authorizer.clone(), holding: HoldingId::new("h001").unwrap(),
            company: CompanyId::new("company").unwrap(),
            catalogue: Arc::new(current_package_catalogue().unwrap()),
            clock: p.system.scenario.clock.clone(),
        };
        let router = inventory_transfer_http_router(
            Arc::new(review::account::fixture::account::policy()), Arc::new(FieldServiceReadScopeHeaders),
            vec![InventoryTransferHttpTarget { host: "acme.example.test".into(), holding_slug: "acme".into(), command: Arc::new(command) }],
            false,
        ).unwrap();
        let create_body = r#"{"sourceWarehouseId":"warehouse","targetWarehouseId":"warehouse-two","transferDate":"2026-11-13","reason":"Move replenishment stock","lines":[{"productId":"untracked","quantity":"2"}]}"#;
        let (status, created) = post(&router, &p, "fixture-a", None, "/api/v1/holdings/acme/stock-transfers", "transfer-http-reject-create", create_body).await;
        assert_eq!(status, StatusCode::CREATED, "reject transfer creation: {created}");
        let id = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(id.as_str(), "transfer-transfer-http-reject-create");
        let (status, submitted) = post(&router, &p, "fixture-a", None, &format!("/api/v1/holdings/acme/stock-transfers/{id}/submit"), "transfer-http-reject-submit", r#"{"expectedVersion":1}"#).await;
        assert_eq!(status, StatusCode::OK, "reject transfer submit: {submitted}");
        assert_eq!(submitted["data"], serde_json::json!({"id": id, "status": "submitted", "version": 2}));
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 0, 0));
        let reject_body = r#"{"expectedVersion":2,"reason":"Independent receipt review"}"#;
        let reject_path = format!("/api/v1/holdings/acme/stock-transfers/{id}/reject");
        let (status, denied) = post(&router, &p, "fixture-b", Some("branch"), &reject_path, "transfer-http-reject", reject_body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "source-branch reject: {denied}");
        assert_eq!(denied["error"]["code"], "TRANSFER_ACTION_FORBIDDEN");
        assert!(denied.get("data").is_none(), "source-branch reject disclosed result: {denied}");
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 0, 0));
        assert_eq!(receipts(pool, "transfer-http-reject").await, 0);
        assert_eq!(side_effects(pool, "transfer-http-reject").await, (0, 0));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        let (status, rejected) = post(&router, &p, "fixture-b", Some("branch-two"), &reject_path, "transfer-http-reject", reject_body).await;
        assert_eq!(status, StatusCode::OK, "target-branch reject: {rejected}");
        assert_eq!(rejected["data"], serde_json::json!({"id": id, "status": "rejected", "version": 3}));
        assert_eq!(counts(pool, &id).await, (1, 1, 0, 0, 1));
        assert_eq!(receipts(pool, "transfer-http-reject").await, 1);
        assert_eq!(side_effects(pool, "transfer-http-reject").await, (1, 1));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        let target_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(target_rows, 0);
        let state: (String, i64) = sqlx::query_as("SELECT status,version FROM inventory_transfers WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(state, ("rejected".into(), 3));
        let (status, created) = post(&router, &p, "fixture-a", None, "/api/v1/holdings/acme/stock-transfers", "transfer-http-company-create", create_body).await;
        assert_eq!(status, StatusCode::CREATED, "company transfer creation: {created}");
        let company_id = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(company_id.as_str(), "transfer-transfer-http-company-create");
        let (status, submitted) = post(&router, &p, "fixture-a", None, &format!("/api/v1/holdings/acme/stock-transfers/{company_id}/submit"), "transfer-http-company-submit", r#"{"expectedVersion":1}"#).await;
        assert_eq!(status, StatusCode::OK, "company transfer submit: {submitted}");
        assert_eq!(counts(pool, &company_id).await, (1, 1, 0, 0, 0));
        sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_transfer_operator',2,'[\"inventory.read\",\"inventory.transfer.review\",\"module.inventory.read\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0);UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_transfer_operator'").execute(pool.raw()).await.unwrap();
        let company_body = r#"{"expectedVersion":2,"reason":"Independent receipt review"}"#;
        let company_path = format!("/api/v1/holdings/acme/stock-transfers/{company_id}/post");
        let (status, denied) = post(&router, &p, "fixture-b", Some("branch-two"), &company_path, "transfer-http-company-post", company_body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "target-branch post without prepare: {denied}");
        assert_eq!(denied["error"]["code"], "TRANSFER_ACTION_FORBIDDEN");
        assert!(denied.get("data").is_none(), "target-branch post without prepare disclosed result: {denied}");
        assert_eq!(counts(pool, &company_id).await, (1, 1, 0, 0, 0));
        assert_eq!(receipts(pool, "transfer-http-company-post").await, 0);
        assert_eq!(side_effects(pool, "transfer-http-company-post").await, (0, 0));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        let state: (String, i64) = sqlx::query_as("SELECT status,version FROM inventory_transfers WHERE id=$1").bind(&company_id).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(state, ("submitted".into(), 2));
        let (status, posted) = post(&router, &p, "fixture-b", None, &company_path, "transfer-http-company-post", company_body).await;
        assert_eq!(status, StatusCode::OK, "company-scoped post without prepare: {posted}");
        assert_eq!(posted["data"], serde_json::json!({"id": company_id, "status": "posted", "version": 3}));
        assert_eq!(counts(pool, &company_id).await, (1, 1, 0, 2, 1));
        assert_eq!(receipts(pool, "transfer-http-company-post").await, 1);
        assert_eq!(side_effects(pool, "transfer-http-company-post").await, (1, 1));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        assert_eq!(stock(pool, "warehouse-two").await, (2_000, 2_000));
        let row: (String, i64, String) = sqlx::query_as("SELECT status,version,approved_by FROM inventory_transfers WHERE id=$1").bind(&company_id).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(row, ("posted".into(), 3, "fixture-b".into()));
    }).await;
}
