#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
#[cfg(not(feature = "private-field-api"))]
use axum::http::HeaderMap;
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_identity_access_server::public::SystemAuthenticationSecrets;
#[cfg(not(feature = "private-field-api"))]
use erpx_identity_access_server::public::{
    RequestAudience, account_auth_router,
    account_sso::{
        AccountSso, PostgresAccountSso, SsoPolicy, SystemSsoCryptography, account_sso_router,
    },
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
};
#[cfg(not(feature = "private-field-api"))]
use erpx_inventory_server::public::{
    native_command::ActorScope,
    native_transit_reads::{TransitAuthority, TransitAuthorityFuture, TransitTarget},
};
use erpx_platform_composition::{
    field_service_reservation_read_http::FieldServiceReadScopeHeaders,
    inventory_owner_commands_http::{
        InventoryTransferHttpTarget, inventory_transfer_http_router,
    },
    inventory_transfer_commands::InventoryTransferCommand,
};
#[cfg(not(feature = "private-field-api"))]
use erpx_platform_composition::{
    http_scope::BusinessScopeSlugs,
    native_work_roles_http::{NativeWorkRoleTarget, native_work_roles_router},
};
#[cfg(feature = "private-field-api")]
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, DevelopmentApiRuntime, assemble_development_api,
};
#[cfg(all(feature = "business-http", feature = "private-field-api"))]
use erpx_platform_composition::private_development_api::transit_browser_bundle_router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
#[cfg(not(feature = "private-field-api"))]
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_client::{Context as ClientContext, Transport, TransportResponse};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use erpx_supply_product_ui::port::{HttpSupplyPort, SupplyError, SupplyPort};
use std::sync::mpsc;
use std::{collections::BTreeMap, sync::Arc};
use erpx_inventory_server::public::transit::{
    TransitReceiveInput, TransitReceiveLineInput, TransitReceivePlan, apply_transit_receive,
    lock_transit_sources, plan_receive, read_transit_source,
};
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

const EVIDENCE_DISPATCH_PATH: &str = "/api/v1/holdings/acme/stock-transit/transit-proof/dispatch";
const EVIDENCE_DISPATCH_KEY: &str = "dispatch-with-proof";
const EVIDENCE_DISPATCH_BODY: &str = r#"{
    "expectedVersion":1,"expectedTransferVersion":3,"attachmentSetIds":["dispatch-set"],
    "date":"2026-11-13","trackingReference":"SIM-PROOF","evidence":"Dispatch evidence"
}"#;

async fn dispatch_evidence_router(p: &review::Prepared, destination: &str) -> Router {
    use erpx_platform_composition::{
        inventory_transit_commands::InventoryTransitCommand,
        inventory_transit_http::{InventoryTransitHttpTarget, inventory_transit_http_router},
    };

    let pool = &p.system.holdings[0];
    seed_sources(pool, p.system.scenario.clock.now().get()).await;
    sqlx::raw_sql("UPDATE assignments SET valid_from=0,valid_until=4102444800000 WHERE id='finance-fixture-a';")
        .execute(pool.raw())
        .await
        .unwrap();
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name)
           VALUES('warehouse-spare','company','branch-two','W3','Alternate destination');
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,
           source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,
           number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,
           approved_by,submitted_at,posted_at,created_at,updated_at,delivery_mode,arrival_due_date)
           VALUES('transfer-proof','company','warehouse','warehouse-two','branch','branch-two',1,1,
             'TR-PROOF','2026-11-13','Synthetic replenishment','posted',3,2000,'fixture-a',
             'fixture-a','fixture-b',0,0,0,0,'transit','2026-11-15');
         INSERT INTO inventory_transfer_lines(id,transfer_id,product_id,product_version,description,
           unit,quantity_milli,value_minor,source_quantity_milli,source_value_minor,source_version,ordinal)
           SELECT 'transfer-line-proof','transfer-proof',p.id,p.version,'Synthetic item','unit',
             2000,2000,s.quantity_milli,s.value_minor,s.version,1
           FROM commerce_stock s JOIN commerce_products p ON p.id=s.product_id
           WHERE s.warehouse_id='warehouse' AND p.id='untracked' AND p.company_id='company';
         INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,
           component_ref,purpose_key,expected_target_version,policy_version,classification,
           audience_json,required_count,max_files,state,created_by,created_at,updated_at)
           VALUES('dispatch-set','company','branch','stock_transfer','transfer-proof','action',
             'dispatch','dispatch_evidence',3,1,'internal','[]',1,1,'draft','fixture-a',0,0);",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,
           target_warehouse_id,source_branch_id,target_branch_id,due_date,currency,chart_id,
           inventory_account_id,created_by,approved_by,created_at,updated_at)
           SELECT 'transit-proof',id,company_id,source_warehouse_id,$1,source_branch_id,
             target_branch_id,arrival_due_date,'THB','chart-1','account-1',created_by,approved_by,0,0
           FROM inventory_transfers WHERE id='transfer-proof'",
    )
    .bind(destination)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inventory_transit_lines(id,transit_id,source_line_id,product_id,quantity_milli,value_minor)
         VALUES('transit-line-proof','transit-proof','transfer-line-proof','untracked',2000,2000)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let command = InventoryTransitCommand {
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        company: CompanyId::new("company").unwrap(),
        catalogue: Arc::new(current_package_catalogue().unwrap()),
        clock: p.system.scenario.clock.clone(),
    };
    inventory_transit_http_router(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        vec![InventoryTransitHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            command: Arc::new(command),
        }],
    )
    .unwrap()
}

async fn add_ready_dispatch_file(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,
           declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,company_id)
           VALUES('dispatch-upload','holding','company','dispatch_evidence','proof.png','image/png',
             10,'dispatch-staging','ready','fixture-a',4102444800000,0,0,'company');
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
           original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,
           detected_media_type,source_state,scanned_at,scanner_definition_at)
           VALUES('dispatch-file','dispatch-upload','holding','company','dispatch_evidence',
             'dispatch-original',1,'proof.png','image/png',10,repeat('a',64),'fixture-a',0,
             'company','image/png','available',1,1);
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
           VALUES('dispatch-link','dispatch-set','dispatch-file','draft','fixture-a',0,4102444800000);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn publish_dispatch_role(pool: &DatabasePool, revision: i32, read: bool) {
    let permissions = if read {
        r#"["inventory.prepare","module.inventory.read","inventory.read"]"#
    } else {
        r#"["inventory.prepare","module.inventory.read"]"#
    };
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        r#"INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,
           grantable_json,scopes_json,created_by,created_at)
           VALUES('*','custom_transfer_operator',$1,$2::text::jsonb,'[]','["holding","branch"]','synthetic-fixture',0)"#,
    )
    .bind(revision)
    .bind(permissions)
    .execute(&mut *tx)
    .await
    .unwrap();
    let changed = sqlx::query(
        "UPDATE iam_roles SET published_revision=$1 WHERE company_id='*' AND id='custom_transfer_operator'",
    )
    .bind(revision)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn assert_dispatch_state(pool: &DatabasePool, destination: &str, link: Option<&str>) {
    let bound = link == Some("bound");
    let n = if bound { 1 } else { 0 };
    let key = EVIDENCE_DISPATCH_KEY;
    assert_eq!(receipts(pool, key).await, n);
    assert_eq!(side_effects(pool, key).await, (n, n));
    assert_eq!(counts(pool, "transfer-proof").await, (1, 1, 0, 0, 0));
    let balance = if bound { 5_000 } else { 7_000 };
    assert_eq!(stock(pool, "warehouse").await, (balance, balance));
    let (status, version, actor, transfer_version, set_state, command): (
        String,
        i64,
        Option<String>,
        i64,
        String,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT d.status,d.version,d.dispatched_by,t.version,s.state,s.bound_command_id
         FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id
         JOIN attachment_sets s ON s.target_id=t.id AND s.id='dispatch-set'
         WHERE d.id='transit-proof' AND t.id='transfer-proof' AND d.company_id='company'
           AND t.company_id=d.company_id AND t.status='posted' AND t.approved_by='fixture-b'
           AND d.approved_by=t.approved_by AND t.target_warehouse_id='warehouse-two'
           AND d.target_warehouse_id=$1 AND NOT EXISTS (SELECT 1 FROM commerce_stock
             WHERE warehouse_id IN ('warehouse-two','warehouse-spare') AND product_id='untracked')",
    )
    .bind(destination)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(
        status,
        if bound {
            "in_transit"
        } else {
            "awaiting_dispatch"
        }
    );
    assert_eq!(version, 1 + n);
    assert_eq!(actor.as_deref(), bound.then_some("fixture-a"));
    assert_eq!(transfer_version, 3 + n);
    assert_eq!(set_state, if bound { "bound" } else { "draft" });
    assert_eq!(command.as_deref(), bound.then_some(key));
    let links: Vec<(String, String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id,attachment_id,state,binding_type,binding_id FROM attachment_links WHERE set_id='dispatch-set'",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    assert_eq!(links.len(), if link.is_some() { 1 } else { 0 });
    if let Some(state) = link {
        assert_eq!(links[0].0, "dispatch-link");
        assert_eq!(links[0].1, "dispatch-file");
        assert_eq!(links[0].2, state);
        assert_eq!(
            links[0].3.as_deref(),
            bound.then_some("inventory_transit_dispatch")
        );
        assert_eq!(links[0].4, bound.then(|| format!("transit-dispatch-{key}")));
    }
    let events: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT kind,actor_id,quantity_milli,value_minor FROM inventory_transit_events
         WHERE transit_id='transit-proof'",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    let files: Vec<(String, String)> =
        sqlx::query_as("SELECT action,actor_id FROM attachment_events WHERE set_id='dispatch-set'")
            .fetch_all(pool.raw())
            .await
            .unwrap();
    assert_eq!(events.len(), n as usize);
    assert_eq!(files.len(), n as usize);
    if bound {
        assert_eq!(
            events[0],
            ("dispatch".into(), "fixture-a".into(), 2_000, 2_000)
        );
        assert_eq!(files[0], ("set.bound".into(), "fixture-a".into()));
    }
}

async fn dispatch_with_evidence(
    router: &Router,
    p: &review::Prepared,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        p,
        "fixture-a",
        Some("branch"),
        EVIDENCE_DISPATCH_PATH,
        EVIDENCE_DISPATCH_KEY,
        EVIDENCE_DISPATCH_BODY,
    )
    .await
}

fn assert_dispatch_error(
    response: (StatusCode, serde_json::Value),
    status: StatusCode,
    code: &str,
) {
    assert_eq!(response.0, status, "{}", response.1);
    assert_eq!(response.1["error"]["code"], code);
    assert!(response.1.get("data").is_none());
}

#[tokio::test]
async fn transit_evidence_dispatch_requires_current_read_and_replays_once() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, false).await;
        let stale = r#"{"expectedVersion":99,"attachmentSetIds":[],"date":"2026-11-13",
                         "trackingReference":"SIM-PROOF","evidence":"Dispatch evidence"}"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch"),
                EVIDENCE_DISPATCH_PATH,
                "dispatch-empty-control",
                stale,
            )
            .await,
            StatusCode::CONFLICT,
            "TRANSIT_SOURCE_CHANGED",
        );
        assert_eq!(receipts(pool, "dispatch-empty-control").await, 0);
        assert_eq!(side_effects(pool, "dispatch-empty-control").await, (0, 0));
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::FORBIDDEN,
            "PERMISSION_REQUIRED",
        );
        assert_dispatch_state(pool, "warehouse-two", None).await;
        publish_dispatch_role(pool, 3, true).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "ATTACHMENT_SET_EMPTY",
        );
        assert_dispatch_state(pool, "warehouse-two", None).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
        let (status, replay) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay, posted);
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
        publish_dispatch_role(pool, 4, false).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::FORBIDDEN,
            "PERMISSION_REQUIRED",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_changed_destination_at_same_version() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-spare").await;
        publish_dispatch_role(pool, 2, true).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "ATTACHMENT_TARGET_CHANGED",
        );
        assert_dispatch_state(pool, "warehouse-spare", None).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-spare", Some("draft")).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "ATTACHMENT_TARGET_CHANGED",
        );
        assert_dispatch_state(pool, "warehouse-spare", Some("draft")).await;
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_wrong_parent_transfer() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let wrong_version = r#"{
            "expectedVersion":1,"expectedTransferVersion":2,"attachmentSetIds":["dispatch-set"],
            "date":"2026-11-13","trackingReference":"SIM-PROOF","evidence":"Dispatch evidence"
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch"),
                EVIDENCE_DISPATCH_PATH,
                EVIDENCE_DISPATCH_KEY,
                wrong_version,
            )
            .await,
            StatusCode::CONFLICT,
            "ATTACHMENT_TARGET_CHANGED",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        sqlx::query(
            "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,\
             component_kind,component_ref,purpose_key,expected_target_version,policy_version,\
             classification,audience_json,required_count,max_files,state,created_by,created_at,\
             updated_at) VALUES('dispatch-set-other','company','branch','stock_transfer',\
             'transfer-other','action','dispatch','dispatch_evidence',3,1,'internal','[]',1,1,\
             'draft','fixture-a',0,0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let wrong_parent = r#"{
            "expectedVersion":1,"expectedTransferVersion":3,"attachmentSetIds":["dispatch-set-other"],
            "date":"2026-11-13","trackingReference":"SIM-PROOF","evidence":"Dispatch evidence"
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch"),
                EVIDENCE_DISPATCH_PATH,
                EVIDENCE_DISPATCH_KEY,
                wrong_parent,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "ATTACHMENT_SET_TARGET",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_binds_inventory_transfer_parent() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        let changed = sqlx::query(
            "UPDATE attachment_sets SET target_type='inventory_transfer' WHERE id='dispatch-set'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(changed.rows_affected(), 1);
        let target_type: String =
            sqlx::query_scalar("SELECT target_type FROM attachment_sets WHERE id='dispatch-set'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(target_type, "inventory_transfer");
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_revoked_assignment_access_changed() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let revoked = sqlx::query(
            "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='finance-fixture-a'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(revoked.rows_affected(), 1);
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::FORBIDDEN,
            "TRANSFER_ACCESS_CHANGED",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        assert_eq!(receipts(pool, EVIDENCE_DISPATCH_KEY).await, 0);
        assert_eq!(side_effects(pool, EVIDENCE_DISPATCH_KEY).await, (0, 0));
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_other_branch_and_company_scope_selection() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch-two"),
                EVIDENCE_DISPATCH_PATH,
                EVIDENCE_DISPATCH_KEY,
                EVIDENCE_DISPATCH_BODY,
            )
            .await,
            StatusCode::NOT_FOUND,
            "ATTACHMENT_SET_NOT_FOUND",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                None,
                EVIDENCE_DISPATCH_PATH,
                EVIDENCE_DISPATCH_KEY,
                EVIDENCE_DISPATCH_BODY,
            )
            .await,
            StatusCode::NOT_FOUND,
            "ATTACHMENT_SET_NOT_FOUND",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_stale_version_with_evidence() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let stale = r#"{
            "expectedVersion":99,"expectedTransferVersion":3,"attachmentSetIds":["dispatch-set"],
            "date":"2026-11-13","trackingReference":"SIM-PROOF","evidence":"Dispatch evidence"
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch"),
                EVIDENCE_DISPATCH_PATH,
                EVIDENCE_DISPATCH_KEY,
                stale,
            )
            .await,
            StatusCode::CONFLICT,
            "TRANSIT_SOURCE_CHANGED",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
}

async fn seed_transit_evidence_set(
    pool: &DatabasePool,
    set_id: &str,
    upload_id: &str,
    file_id: &str,
    link_id: &str,
    purpose: &str,
    component_ref: &str,
    actor: &str,
    checksum_char: char,
) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) VALUES('{set_id}','company','branch-two','inventory_transit','transit-proof','event','{component_ref}','{purpose}',2,1,'internal','[]',1,1,'draft','{actor}',0,0);\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,company_id) VALUES('{upload_id}','holding','company','{purpose}','proof.png','image/png',10,'{set_id}-staging','ready','{actor}',4102444800000,0,0,'company');\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES('{file_id}','{upload_id}','holding','company','{purpose}','{set_id}-original',1,'proof.png','image/png',10,repeat('{checksum_char}',64),'{actor}',0,'company','image/png','available',1,1);\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('{link_id}','{set_id}','{file_id}','draft','{actor}',0,4102444800000);"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn transit_evidence_set_state(
    pool: &DatabasePool,
    set_id: &str,
) -> (String, String, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT s.state,l.state,l.binding_type,l.binding_id FROM attachment_sets s \
         JOIN attachment_links l ON l.set_id=s.id WHERE s.id=$1",
    )
    .bind(set_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_set_for_another_dispatch() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        seed_transit_evidence_set(
            pool,
            "dispatch-set-other",
            "dispatch-upload-other",
            "dispatch-file-other",
            "dispatch-link-other",
            "dispatch_evidence",
            "another-dispatch",
            "fixture-a",
            'e',
        )
        .await;
        sqlx::query(
            "UPDATE attachment_sets SET branch_id='branch',component_kind='action',\
             expected_target_version=1 WHERE id='dispatch-set-other'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let wrong_dispatch = r#"{
            "expectedVersion":1,"expectedTransferVersion":3,"attachmentSetIds":["dispatch-set-other"],
            "date":"2026-11-13","trackingReference":"SIM-PROOF","evidence":"Wrong dispatch context must be rejected"
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch"),
                EVIDENCE_DISPATCH_PATH,
                "dispatch-other-dispatch",
                wrong_dispatch,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "ATTACHMENT_BINDING_CONTEXT",
        );
        assert_eq!(
            transit_evidence_set_state(pool, "dispatch-set-other").await,
            ("draft".to_owned(), "draft".to_owned(), None, None)
        );
        assert_eq!(receipts(pool, "dispatch-other-dispatch").await, 0);
        assert_eq!(side_effects(pool, "dispatch-other-dispatch").await, (0, 0));
        assert_dispatch_state(pool, "warehouse-two", None).await;
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("awaiting_dispatch".to_owned(), 1));
        add_ready_dispatch_file(pool).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_rejects_receipt_and_loss_sets_for_another_line() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
        seed_transit_evidence_set(
            pool,
            "receipt-set-other",
            "receipt-upload-other",
            "receipt-file-other",
            "receipt-link-other",
            "receipt_evidence",
            "receive:another-line",
            "fixture-b",
            'b',
        )
        .await;
        let wrong_receipt = r#"{
            "expectedVersion":2,"attachmentSetIds":["receipt-set-other"],
            "date":"2026-11-14","evidence":"Wrong receipt line context must be rejected",
            "lines":[{"lineId":"transit-line-proof","quantity":"1"}]
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                Some("branch-two"),
                "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
                "receipt-other-line",
                wrong_receipt,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "ATTACHMENT_BINDING_CONTEXT",
        );
        assert_eq!(
            transit_evidence_set_state(pool, "receipt-set-other").await,
            ("draft".to_owned(), "draft".to_owned(), None, None)
        );
        assert_eq!(receipts(pool, "receipt-other-line").await, 0);
        assert_eq!(side_effects(pool, "receipt-other-line").await, (0, 0));
        seed_transit_evidence_set(
            pool,
            "loss-set-other",
            "loss-upload-other",
            "loss-file-other",
            "loss-link-other",
            "loss_evidence",
            "loss:another-line",
            "fixture-b",
            'c',
        )
        .await;
        let wrong_loss = r#"{
            "expectedVersion":2,"attachmentSetIds":["loss-set-other"],
            "date":"2026-11-14","lineId":"transit-line-proof","quantity":"1",
            "evidence":"Wrong loss line context must be rejected"
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                Some("branch-two"),
                "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
                "loss-other-line",
                wrong_loss,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "ATTACHMENT_BINDING_CONTEXT",
        );
        assert_eq!(
            transit_evidence_set_state(pool, "loss-set-other").await,
            ("draft".to_owned(), "draft".to_owned(), None, None)
        );
        assert_eq!(receipts(pool, "loss-other-line").await, 0);
        assert_eq!(side_effects(pool, "loss-other-line").await, (0, 0));
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("in_transit".to_owned(), 2));
        seed_transit_evidence_set(
            pool,
            "loss-set",
            "loss-upload",
            "loss-file",
            "loss-link",
            "loss_evidence",
            "loss:transit-line-proof",
            "fixture-b",
            'd',
        )
        .await;
        let correct_loss = r#"{
            "expectedVersion":2,"attachmentSetIds":["loss-set"],
            "date":"2026-11-14","lineId":"transit-line-proof","quantity":"1",
            "evidence":"Carrier loss report bound to this exact line"
        }"#;
        let (status, requested) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "loss-exact-line",
            correct_loss,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{requested}");
        assert_eq!(
            requested["data"],
            serde_json::json!({"id":"transit-proof","proposalId":"loss-loss-exact-line","version":3})
        );
        assert_eq!(
            transit_evidence_set_state(pool, "loss-set").await,
            (
                "bound".to_owned(),
                "bound".to_owned(),
                Some("inventory_transit_loss".to_owned()),
                Some("loss-loss-exact-line".to_owned())
            )
        );
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("in_transit".to_owned(), 3));
    })
    .await;
}

async fn install_midcommand_approval_warehouse_drift(pool: &DatabasePool) {
    sqlx::raw_sql(
        r#"CREATE FUNCTION midcommand_drift_parent() RETURNS trigger LANGUAGE plpgsql AS $fn$
BEGIN
  UPDATE inventory_transfers
     SET approved_by='fixture-a',source_warehouse_id='warehouse-spare'
   WHERE id=NEW.id AND approved_by='fixture-b' AND source_warehouse_id='warehouse';
  RETURN NEW;
END;
$fn$;
CREATE TRIGGER midcommand_drift_trigger AFTER UPDATE OF version ON inventory_transfers
  FOR EACH ROW WHEN (NEW.version = OLD.version + 1)
  EXECUTE FUNCTION midcommand_drift_parent();"#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn transit_evidence_dispatch_rolls_back_midcommand_approval_warehouse_drift_at_retain() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        install_midcommand_approval_warehouse_drift(pool).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "ATTACHMENT_TARGET_CHANGED",
        );
        sqlx::raw_sql(
            "DROP TRIGGER IF EXISTS midcommand_drift_trigger ON inventory_transfers;\
             DROP FUNCTION IF EXISTS midcommand_drift_parent();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
    })
    .await;
}

async fn install_late_purchase_expiry(pool: &DatabasePool) {
    sqlx::raw_sql(
        r#"CREATE FUNCTION late_purchase_expiry_parent() RETURNS trigger LANGUAGE plpgsql AS $fn$
BEGIN
  UPDATE company_package_grants
     SET ends_at=1
   WHERE company_id='company' AND package_id IN ('supply','supply-advanced');
  INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
  SELECT 'late-expiry-'||package_id,company_id,package_id,'fixture-a','fixture-late-expiry',NULL,
    jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
  FROM company_package_grants
  WHERE company_id='company' AND package_id IN ('supply','supply-advanced');
  RETURN NEW;
END;
$fn$;
CREATE TRIGGER late_purchase_expiry_trigger AFTER INSERT ON command_receipts
  FOR EACH ROW WHEN (NEW.command_id = 'dispatch-with-proof')
  EXECUTE FUNCTION late_purchase_expiry_parent();"#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn drop_late_purchase_expiry(pool: &DatabasePool) {
    sqlx::raw_sql(
        "DROP TRIGGER IF EXISTS late_purchase_expiry_trigger ON command_receipts;\
         DROP FUNCTION IF EXISTS late_purchase_expiry_parent();",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn transit_evidence_dispatch_rolls_back_late_purchase_expiry_then_reuses_key() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        install_late_purchase_expiry(pool).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "PACKAGE_CAPABILITY_CHANGED",
        );
        drop_late_purchase_expiry(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        assert_eq!(receipts(pool, EVIDENCE_DISPATCH_KEY).await, 0);
        assert_eq!(side_effects(pool, EVIDENCE_DISPATCH_KEY).await, (0, 0));
        assert_eq!(stock(pool, "warehouse").await, (7000, 7000));
        let expired: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM company_package_grants WHERE company_id='company' AND package_id IN ('supply','supply-advanced') AND ends_at=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(expired, 0);
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
        let (status, replay) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay, posted);
    })
    .await;
}

async fn install_late_assignment_revocation(pool: &DatabasePool) {
    sqlx::raw_sql(
        r#"CREATE FUNCTION late_revocation_parent() RETURNS trigger LANGUAGE plpgsql AS $fn$
BEGIN
  UPDATE assignments
     SET revoked_at=1,version=version+1
   WHERE id='finance-fixture-b';
  RETURN NEW;
END;
$fn$;
CREATE TRIGGER late_revocation_trigger AFTER INSERT ON command_receipts
  FOR EACH ROW WHEN (NEW.command_id = 'receive-with-proof')
  EXECUTE FUNCTION late_revocation_parent();"#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn drop_late_assignment_revocation(pool: &DatabasePool) {
    sqlx::raw_sql(
        "DROP TRIGGER IF EXISTS late_revocation_trigger ON command_receipts;\
         DROP FUNCTION IF EXISTS late_revocation_parent();",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_ready_receipt_evidence(pool: &DatabasePool) {
    seed_transit_evidence_set(
        pool,
        "receive-set",
        "receive-upload",
        "receive-file",
        "receive-link",
        "receipt_evidence",
        "receive:transit-line-proof",
        "fixture-b",
        'a',
    )
    .await;
}

const RECEIVE_WITH_PROOF_BODY: &str = r#"{
    "expectedVersion":2,"date":"2026-11-14","evidence":"Independent physical receipt",
    "attachmentSetIds":["receive-set"],"lines":[{"lineId":"transit-line-proof","quantity":"2"}]
}"#;

async fn receive_with_evidence(
    router: &Router,
    p: &review::Prepared,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        p,
        "fixture-b",
        Some("branch-two"),
        "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
        "receive-with-proof",
        RECEIVE_WITH_PROOF_BODY,
    )
    .await
}

#[tokio::test]
async fn transit_receive_rolls_back_late_assignment_revocation_then_reuses_key() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        seed_ready_receipt_evidence(pool).await;
        install_late_assignment_revocation(pool).await;
        assert_dispatch_error(
            receive_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "WORK_ROLE_UNAVAILABLE",
        );
        drop_late_assignment_revocation(pool).await;
        let revoked: Option<i64> = sqlx::query_scalar(
            "SELECT revoked_at FROM assignments WHERE id='finance-fixture-b'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(revoked, None);
        let version_kept: bool = sqlx::query_scalar(
            "SELECT version=3 FROM assignments WHERE id='finance-fixture-b'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(version_kept);
        let target: Option<(i64, i64)> = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'",
        )
        .fetch_optional(pool.raw())
        .await
        .unwrap();
        assert_eq!(target, None);
        assert_eq!(receipts(pool, "receive-with-proof").await, 0);
        assert_eq!(side_effects(pool, "receive-with-proof").await, (0, 0));
        let set_state: String = sqlx::query_scalar(
            "SELECT state FROM attachment_sets WHERE id='receive-set'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(set_state, "draft");
        let (status, posted) = receive_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","version":3})
        );
        let (status, replay) = receive_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay, posted);
        assert_eq!(stock(pool, "warehouse-two").await, (2000, 2000));
    })
    .await;
}

#[tokio::test]
async fn transit_evidence_dispatch_rejects_company_mismatch_and_stale_selection_revision() {
    review::account::with_system(|system| async move {
        use erpx_platform_composition::{
            inventory_transit_commands::InventoryTransitCommand,
            inventory_transit_http::{InventoryTransitHttpTarget, inventory_transit_http_router},
        };
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let mismatch_router = inventory_transit_http_router(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            vec![InventoryTransitHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                command: Arc::new(InventoryTransitCommand {
                    authorizer: p.authorizer.clone(),
                    holding: HoldingId::new("h001").unwrap(),
                    company: CompanyId::new("other-company").unwrap(),
                    catalogue: Arc::new(current_package_catalogue().unwrap()),
                    clock: p.system.scenario.clock.clone(),
                }),
            }],
        )
        .unwrap();
        assert_dispatch_error(
            post(
                &mismatch_router,
                &p,
                "fixture-a",
                Some("branch"),
                EVIDENCE_DISPATCH_PATH,
                EVIDENCE_DISPATCH_KEY,
                EVIDENCE_DISPATCH_BODY,
            )
            .await,
            StatusCode::FORBIDDEN,
            "INVENTORY_SCOPE_REQUIRED",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let bumped = sqlx::query(
            "UPDATE active_work_contexts SET revision=8 WHERE company_id='company' AND user_id='fixture-a'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(bumped.rows_affected(), 1);
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "WORK_CONTEXT_CHANGED",
        );
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let restored = sqlx::query(
            "UPDATE active_work_contexts SET revision=7 WHERE company_id='company' AND user_id='fixture-a'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(restored.rows_affected(), 1);
        let (status, posted) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","status":"in_transit","version":2})
        );
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
    })
    .await;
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

const ACCOUNT_HOST: &str = "account.example.test";
const ACCOUNT_ORIGIN: &str = "https://account.example.test";
const ACME_HOST: &str = "acme.example.test";
const ACME_ORIGIN: &str = "https://acme.example.test";
const COMPANY: &str = "company";
const ASSIGNMENT: &str = "assignment-transit-a";

struct Reply {
    status: StatusCode,
    json: serde_json::Value,
    set_cookie: Vec<String>,
    location: Option<String>,
}

fn apply(jar: &mut BTreeMap<String, String>, reply: &Reply) {
    for raw in &reply.set_cookie {
        let pair = raw.split(';').next().unwrap_or("");
        if let Some((name, value)) = pair.split_once('=') {
            if value.is_empty() {
                jar.remove(name.trim());
            } else {
                jar.insert(name.trim().to_owned(), value.trim().to_owned());
            }
        }
    }
}

fn cookie_header(jar: &BTreeMap<String, String>) -> String {
    jar.iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

struct RouterTransport {
    router: Router,
    handle: tokio::runtime::Handle,
}

impl RouterTransport {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let path = url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|index| &rest[index..]))
            .ok_or_else(|| format!("unsupported url {url}"))?
            .to_owned();
        let mut request = Request::builder()
            .method(method)
            .uri(path.as_str())
            .header("host", ACME_HOST);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("host") {
                request = request.header(name.as_str(), value.as_str());
            }
        }
        let request = request
            .body(Body::from(body.unwrap_or_default().to_owned()))
            .map_err(|error| error.to_string())?;
        let router = self.router.clone();
        let (tx, rx) = mpsc::channel();
        self.handle.spawn(async move {
            let response = router.oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
            let _ = tx.send(TransportResponse {
                status,
                body: String::from_utf8(bytes.to_vec()).unwrap(),
            });
        });
        rx.recv_timeout(std::time::Duration::from_secs(30))
            .map_err(|error| format!("router transport task failed: {error}"))
    }
}

impl Transport for RouterTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

fn run_typed<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::sync::{Arc, Condvar, Mutex};
    use std::task::{Context as TaskContext, Poll, Wake, Waker};
    struct Park {
        ready: Mutex<bool>,
        empty: Condvar,
    }
    impl Wake for Park {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            *self.ready.lock().unwrap() = true;
            self.empty.notify_all();
        }
    }
    let park = Arc::new(Park {
        ready: Mutex::new(false),
        empty: Condvar::new(),
    });
    let waker = Waker::from(park.clone());
    let mut cx = TaskContext::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => {
                let mut ready = park.ready.lock().unwrap();
                if !*ready {
                    ready = park
                        .empty
                        .wait_timeout(ready, std::time::Duration::from_secs(30))
                        .unwrap()
                        .0;
                }
                *ready = false;
            }
        }
    }
}

async fn call(
    router: &Router,
    method: &str,
    host: &str,
    origin: Option<&str>,
    path: &str,
    jar: &BTreeMap<String, String>,
    extra: &[(&str, String)],
    body: Option<String>,
) -> Reply {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", host)
        .header("accept", "application/json");
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    if !jar.is_empty() {
        request = request.header("cookie", cookie_header(jar));
    }
    for (name, value) in extra {
        request = request.header(*name, value.as_str());
    }
    let body_bytes = body.unwrap_or_default();
    if !body_bytes.is_empty() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body_bytes)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let location = response
        .headers()
        .get(axum::http::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let set_cookie: Vec<String> = response
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_owned))
        .collect();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    Reply {
        status,
        json,
        set_cookie,
        location,
    }
}

fn location_path(location: &Option<String>) -> String {
    let raw = location.as_deref().expect("redirect location");
    let url = url::Url::parse(raw).expect("absolute redirect");
    let mut path = url.path().to_owned();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    path
}

async fn seed_transit(pool: &DatabasePool, now: i64) {
    let expires = now + 3_600_000;
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active'),('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT (id) DO NOTHING;\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_inventory_read','Synthetic inventory reader',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_inventory_read',1,'[\"inventory.read\",\"inventory.prepare\",\"module.inventory.read\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse-source','company','branch','SRC','Transit source'),('warehouse-target','company','branch','DST','Transit destination');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('product-1','company','TSKU1','Transit product',1000,'none');\
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,submitted_at,posted_at,created_at,updated_at,delivery_mode,arrival_due_date) VALUES('transfer-1','company','warehouse-source','warehouse-target','branch','branch',1,1,'TR-1','2026-09-02','Synthetic replenishment','posted',3,3000,'fixture-a','fixture-a','fixture-a',0,0,0,0,'transit','2026-09-04');\
         INSERT INTO inventory_transfer_lines(id,transfer_id,product_id,product_version,description,unit,quantity_milli,value_minor,source_quantity_milli,source_value_minor,source_version,ordinal) VALUES('transfer-line-1','transfer-1','product-1',1,'Synthetic line','unit',3000,3000,3000,3000,1,1);\
         INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,dispatched_by,dispatch_date,tracking_reference,version,created_at,updated_at) VALUES('transit-1','transfer-1','company','warehouse-source','warehouse-target','branch','branch','in_transit','2026-09-04','THB','chart-1','account-1','fixture-a','fixture-a','fixture-a','2026-09-02','SIM-1',1,0,0);\
         INSERT INTO inventory_transit_lines(id,transit_id,source_line_id,product_id,quantity_milli,value_minor) VALUES('transit-line-1','transit-1','transfer-line-1','product-1',3000,3000);",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES($1,'fixture-a','custom_inventory_read','[\"inventory\"]','company',$2,$3,3,'holding')")
        .bind(ASSIGNMENT)
        .bind(now - 1000)
        .bind(expires)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn seed_transit_browser_allocations(pool: &DatabasePool) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "UPDATE commerce_products SET tracking_mode='lot' WHERE id='product-1';\
         INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,serial_number,manufactured_date,expiry_date,status,created_by,created_at) VALUES('lot-1','company','product-1','lot','LOT-1',NULL,NULL,'2027-03-01','active','fixture-a',0);\
         INSERT INTO inventory_transit_lots(id,transit_line_id,lot_id,quantity_milli,value_minor,received_milli,lost_milli,settled_value_minor) VALUES('transit-lot-1','transit-line-1','lot-1',3000,3000,0,0,0);\
         INSERT INTO inventory_transit_events(id,transit_id,line_id,kind,quantity_milli,value_minor,movement_date,evidence,actor_id,reviewed_version,proposal_id,journal_id,created_at) VALUES('transit-event-1','transit-1','transit-line-1','dispatch',3000,3000,'2026-09-02','Synthetic dispatch','fixture-a',1,NULL,NULL,0);",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[cfg(not(feature = "private-field-api"))]
#[derive(Clone, Copy)]
struct NoopSources;

#[cfg(not(feature = "private-field-api"))]
impl HoldingWorkSourcePreparation for NoopSources {
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut sqlx::PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

#[cfg(not(feature = "private-field-api"))]
struct TestTransitAuthority {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    scopes: Arc<dyn BusinessScopeSlugs>,
}

#[cfg(not(feature = "private-field-api"))]
impl TransitAuthority for TestTransitAuthority {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> TransitAuthorityFuture<'a> {
        Box::pin(async move {
            let inbound =
                erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                    &self.policy,
                    headers,
                )?;
            if !matches!(
                inbound.audience(),
                RequestAudience::Holding { .. }
            ) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            if erpx_identity_access_server::public::account_inbound_http::unique_request_header(
                headers, "origin",
            )?
            .is_some_and(|value| value != inbound.expected_origin())
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
            let (branch, department) = self.scopes.slugs(headers)?;
            let captured =
                erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
                    headers,
                    branch,
                    department,
                );
            let actor = self
                .authorizer
                .execute_with_sources_deferred(
                    host,
                    inbound.into_proof(),
                    move || captured.resolve_rendered_read(),
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                        module: Some("inventory".into()),
                        destination: "inventory/transit".into(),
                        api: true,
                    },
                    NoopSources,
                    move |_connection, current| {
                        Box::pin(async move {
                            if current.holding_id() != &HoldingId::new("h001").unwrap() {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "INVENTORY_TRANSIT_SCOPE_REQUIRED",
                                    "Choose the current authorized Company workspace.",
                                )
                                .into());
                            }
                            let selection = current.selection();
                            let workspace = selection.workspace();
                            let assignment = selection.assignment();
                            let actor = ActorScope::from_session(
                                current.user_id().as_str().to_owned(),
                                workspace.company_id.as_str().to_owned(),
                                workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                assignment.id.as_str().to_owned(),
                                selection.revision(),
                                assignment.version,
                                current.command_iam_metadata().permissions.clone(),
                                current.modules().to_vec(),
                            )?;
                            Ok(actor)
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => BusinessError::new(
                        FailureKind::Unavailable,
                        "INVENTORY_TRANSIT_READ_UNAVAILABLE",
                        "The native Inventory transit reader is unavailable.",
                    ),
                })?;
            Ok(actor)
        })
    }
}

#[cfg(feature = "private-field-api")]
#[path = "../../support/runtime/private-session-config.rs"]
mod private_session_config;

#[cfg(feature = "private-field-api")]
fn lease_guard(database: &serde_json::Value) {
    let token = database["leaseToken"].as_str().unwrap_or_default();
    assert!(
        token.len() == 32
            && token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "transit lease token invalid"
    );
    let url = url::Url::parse(database["url"].as_str().unwrap_or_default()).unwrap();
    assert!(
        matches!(url.scheme(), "postgres" | "postgresql"),
        "transit lease scheme invalid"
    );
    assert!(
        matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "::1")
        ),
        "transit lease host invalid"
    );
    assert!(
        url.query().is_none() && url.fragment().is_none(),
        "transit lease url invalid"
    );
    assert!(
        url.path().trim_start_matches("/") == format!("erpx_dev_rust_{token}"),
        "transit lease database invalid"
    );
}

#[cfg(feature = "private-field-api")]
async fn transit_runtime(
    system: &review::account::System,
) -> DevelopmentApiRuntime {
    let mut shared = false;
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if key == "BETTER_AUTH_SECRET"
            || key == "RESEND_API_KEY"
            || key == "RESEND_FROM"
            || (key.starts_with("ERPX_") && key != "ERPX_TEST_ADMIN_URL")
        {
            shared = true;
            break;
        }
    }
    assert!(
        !shared,
        "transit test environment must use only the leased admin configuration"
    );
    let truthy = |name: &str| {
        std::env::var(name).ok().is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes"
            )
        })
    };
    assert!(
        !truthy("ERPX_MINIO_REQUIRED"),
        "transit minio must not be required"
    );
    assert!(
        !truthy("ERPX_POS_STRIPE_RUNTIME_ENABLED"),
        "transit stripe must be disabled"
    );
    assert!(
        std::env::var("ERPX_MINIO_ENDPOINT")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .is_none(),
        "transit minio endpoint must be unset"
    );
    let mut doc = private_session_config::document(&system.control, &system.holdings).await;
    lease_guard(&doc["control"]);
    lease_guard(&doc["holdings"][0]["database"]);
    lease_guard(&doc["holdings"][1]["database"]);
    for key in [
        "webBundleDir",
        "graphWebhook",
        "financeWorkflowManifest",
        "controlRead",
        "readDatabase",
        "projectionDatabase",
        "productDatabases",
    ] {
        assert!(doc.get(key).is_none(), "transit test document key must be absent");
    }
    doc["accountBootstrap"] = true.into();
    doc["financeJournalReads"] =
        serde_json::json!([{"holdingId": "h001", "companyId": COMPANY}]);
    doc["inventoryAvailabilityReads"] =
        serde_json::json!([{"holdingId": "h001", "companyId": COMPANY}]);
    let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
    assemble_development_api(
        config,
        system.scenario.clock.clone(),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn transit_gets_succeed_after_supported_sign_in_sso_and_work_selection() {
    review::account::with_system(|system| async move {
        let holding = system.holdings[0].clone();
        let now = review::account::fixture::account::NOW;
        seed_transit(&holding, now).await;
        #[cfg(feature = "private-field-api")]
        let runtime = transit_runtime(&system).await;
        #[cfg(feature = "private-field-api")]
        let router = runtime.router();
        #[cfg(not(feature = "private-field-api"))]
        let router = {
            let policy_value = review::account::fixture::account::policy();
        let policy = Arc::new(policy_value.clone());
        let registry = review::account::fixture::account::holding_registry();
        let clock = system.scenario.clock.clone();
        let sso_policy = SsoPolicy::new(policy_value.clone()).unwrap();
        let sso = Arc::new(AccountSso::new(
            sso_policy.clone(),
            Arc::new(PostgresAccountSso::from_control_database(
                system.control.clone(),
                sso_policy,
                clock.clone(),
                registry.clone(),
            )),
            Arc::new(SystemSsoCryptography),
            Arc::new(SystemAuthenticationSecrets),
            clock.clone(),
        ));
        let inspector = Arc::new(
            erpx_identity_access_server::public::work_context::HoldingWorkContextInspector::new(
                system.control.clone(),
                holding.clone(),
                HoldingId::new("h001").unwrap(),
                policy_value.clone(),
                clock.clone(),
                registry.clone(),
            )
            .unwrap(),
        );
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                system.control.clone(),
                holding.clone(),
                HoldingId::new("h001").unwrap(),
                policy_value.clone(),
                clock.clone(),
                registry.clone(),
            )
            .unwrap(),
        );
        let work_roles = native_work_roles_router(
            policy.clone(),
            registry.clone(),
            Arc::new(FieldServiceReadScopeHeaders),
            clock.clone(),
            vec![NativeWorkRoleTarget {
                control: system.control.clone(),
                host: ACME_HOST.into(),
                holding_slug: "acme".into(),
                inspector,
            }],
        )
        .unwrap();
        let transit = erpx_inventory_server::public::native_transit_reads::router_for_holdings_with_authority(
            vec![(
                TransitTarget {
                    host: ACME_HOST.into(),
                    holding_slug: "acme".into(),
                },
                holding.clone(),
                Arc::new(TestTransitAuthority {
                    policy: policy.clone(),
                    authorizer,
                    scopes: Arc::new(FieldServiceReadScopeHeaders),
                }) as Arc<dyn TransitAuthority>,
            )],
        )
        .unwrap();
            account_auth_router(system.scenario.auth.clone())
                .merge(account_sso_router(sso))
                .merge(work_roles)
                .merge(transit)
        };
        let body = async move {
        let mut account_jar: BTreeMap<String, String> = BTreeMap::new();
        let sign_in = call(
            &router,
            "POST",
            ACCOUNT_HOST,
            Some(ACCOUNT_ORIGIN),
            "/api/auth/sign-in/email",
            &account_jar,
            &[],
            Some(
                serde_json::json!({
                    "email": "a@example.test",
                    "password": review::account::fixture::PASSWORD,
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(sign_in.status, StatusCode::OK, "{}", sign_in.json);
        apply(&mut account_jar, &sign_in);
        assert!(
            account_jar.contains_key("__Secure-erpx-account.session_token"),
            "sign-in cookie missing"
        );
        let empty: BTreeMap<String, String> = BTreeMap::new();
        let start = call(
            &router,
            "GET",
            ACME_HOST,
            None,
            "/sso/start?next=%2F",
            &empty,
            &[],
            None,
        )
        .await;
        assert_eq!(start.status, StatusCode::SEE_OTHER, "{}", start.json);
        let mut browser_jar: BTreeMap<String, String> = BTreeMap::new();
        apply(&mut browser_jar, &start);
        let authorize_path = location_path(&start.location);
        let authorize = call(
            &router,
            "GET",
            ACCOUNT_HOST,
            None,
            &authorize_path,
            &account_jar,
            &[],
            None,
        )
        .await;
        assert_eq!(authorize.status, StatusCode::SEE_OTHER, "{}", authorize.json);
        let callback_path = location_path(&authorize.location);
        assert!(
            callback_path.starts_with("/sso/callback?"),
            "authorize must redirect to the Holding callback: {callback_path}"
        );
        let callback = call(
            &router,
            "GET",
            ACME_HOST,
            None,
            &callback_path,
            &browser_jar,
            &[],
            None,
        )
        .await;
        assert_eq!(callback.status, StatusCode::SEE_OTHER, "{}", callback.json);
        let mut product_jar: BTreeMap<String, String> = BTreeMap::new();
        apply(&mut product_jar, &callback);
        assert!(
            product_jar.contains_key("__Host-erpx-product"),
            "product cookie missing"
        );
        let company_header = [("x-erpx-context-company", COMPANY.to_owned())];
        let initialize = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/field-service/work-roles/initialize",
            &product_jar,
            &company_header,
            None,
        )
        .await;
        assert_eq!(initialize.status, StatusCode::OK, "{}", initialize.json);
        let mut selection = initialize.json["data"]["selection"].clone();
        if selection.is_null() {
            let current = call(
                &router,
                "GET",
                ACME_HOST,
                Some(ACME_ORIGIN),
                "/api/v1/holdings/acme/field-service/work-roles/current",
                &product_jar,
                &company_header,
                None,
            )
            .await;
            assert_eq!(current.status, StatusCode::OK, "{}", current.json);
            let revision = current.json["data"]["selection"]["revision"]
                .as_i64()
                .or_else(|| current.json["data"]["revision"].as_i64())
                .unwrap_or(0);
            let select = call(
                &router,
                "POST",
                ACME_HOST,
                Some(ACME_ORIGIN),
                "/api/v1/holdings/acme/field-service/work-roles",
                &product_jar,
                &company_header,
                Some(
                    serde_json::json!({
                        "assignmentId": ASSIGNMENT,
                        "assignmentVersion": 3,
                        "revision": revision,
                        "remember": true,
                    })
                    .to_string(),
                ),
            )
            .await;
            assert_eq!(select.status, StatusCode::OK, "{}", select.json);
            selection = select.json["data"]["selection"].clone();
        }
        assert_eq!(selection["assignmentId"], ASSIGNMENT, "{}", initialize.json);
        let revision = selection["revision"].as_i64().expect("selection revision");
        let assignment_version = selection["assignmentVersion"]
            .as_i64()
            .expect("selection assignment version");
        assert!(revision >= 1 && assignment_version >= 1);
        let stamps = |revision: i64| {
            vec![
                ("x-erpx-context-company", COMPANY.to_owned()),
                ("x-erpx-context-revision", revision.to_string()),
                ("x-erpx-context-assignment", ASSIGNMENT.to_owned()),
                (
                    "x-erpx-context-assignment-version",
                    assignment_version.to_string(),
                ),
            ]
        };
        let list = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit",
            &product_jar,
            &stamps(revision),
            None,
        )
        .await;
        assert_eq!(list.status, StatusCode::OK, "{}", list.json);
        let rows = list.json["data"].as_array().expect("transit list data");
        assert!(
            rows.iter().any(|row| row["id"] == "transit-1"),
            "seeded transit missing from list: {}",
            list.json
        );
        let detail = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &stamps(revision),
            None,
        )
        .await;
        assert_eq!(detail.status, StatusCode::OK, "{}", detail.json);
        assert_eq!(detail.json["data"]["transit"]["id"], "transit-1");
        assert!(detail.json["data"]["lines"].is_array());
        assert!(detail.json["data"]["lots"].is_array());
        assert!(detail.json["data"]["events"].is_array());
        let mut alien_tx = holding.raw().begin().await.unwrap();
        sqlx::raw_sql("INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,submitted_at,posted_at,created_at,updated_at,delivery_mode,arrival_due_date) VALUES('transfer-other','other-company','warehouse-source','warehouse-target','branch','branch',1,1,'TR-2','2026-09-02','Synthetic replenishment','posted',3,3000,'fixture-a','fixture-a','fixture-a',0,0,0,0,'transit','2026-09-04');INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,dispatched_by,dispatch_date,tracking_reference,version,created_at,updated_at) VALUES('transit-other','transfer-other','other-company','warehouse-source','warehouse-target','branch','branch','in_transit','2026-09-04','THB','chart-1','account-1','fixture-a','fixture-a','fixture-a','2026-09-02','SIM-2',1,0,0);")
            .execute(&mut *alien_tx)
            .await
            .unwrap();
        alien_tx.commit().await.unwrap();
        let typed_port = HttpSupplyPort::new(
            "http://acme.example.test",
            "acme",
            vec![
                ("origin".to_owned(), ACME_ORIGIN.to_owned()),
                ("cookie".to_owned(), cookie_header(&product_jar)),
            ],
            RouterTransport {
                router: router.clone(),
                handle: tokio::runtime::Handle::current(),
            },
        )
        .with_context(
            ClientContext::new(
                COMPANY,
                ASSIGNMENT,
                u64::try_from(revision).unwrap(),
                u64::try_from(assignment_version).unwrap(),
                None,
                None,
            )
            .unwrap(),
        );
        let anon_port = HttpSupplyPort::new(
            "http://acme.example.test",
            "acme",
            vec![("origin".to_owned(), ACME_ORIGIN.to_owned())],
            RouterTransport {
                router: router.clone(),
                handle: tokio::runtime::Handle::current(),
            },
        )
        .with_context(
            ClientContext::new(
                COMPANY,
                ASSIGNMENT,
                u64::try_from(revision).unwrap(),
                u64::try_from(assignment_version).unwrap(),
                None,
                None,
            )
            .unwrap(),
        );
        let stale_port = HttpSupplyPort::new(
            "http://acme.example.test",
            "acme",
            vec![
                ("origin".to_owned(), ACME_ORIGIN.to_owned()),
                ("cookie".to_owned(), cookie_header(&product_jar)),
            ],
            RouterTransport {
                router: router.clone(),
                handle: tokio::runtime::Handle::current(),
            },
        )
        .with_context(
            ClientContext::new(
                COMPANY,
                ASSIGNMENT,
                u64::try_from(revision + 1).unwrap(),
                u64::try_from(assignment_version).unwrap(),
                None,
                None,
            )
            .unwrap(),
        );
        let wrong_origin_port = HttpSupplyPort::new(
            "http://acme.example.test",
            "acme",
            vec![
                ("origin".to_owned(), "https://wrong.example.test".to_owned()),
                ("cookie".to_owned(), cookie_header(&product_jar)),
            ],
            RouterTransport {
                router: router.clone(),
                handle: tokio::runtime::Handle::current(),
            },
        )
        .with_context(
            ClientContext::new(
                COMPANY,
                ASSIGNMENT,
                u64::try_from(revision).unwrap(),
                u64::try_from(assignment_version).unwrap(),
                None,
                None,
            )
            .unwrap(),
        );
        let forged_port = HttpSupplyPort::new(
            "http://acme.example.test",
            "acme",
            vec![
                ("origin".to_owned(), ACME_ORIGIN.to_owned()),
                ("cookie".to_owned(), cookie_header(&product_jar)),
                ("x-erpx-context-company".to_owned(), "other-company".to_owned()),
                ("x-erpx-context-user".to_owned(), "fixture-b".to_owned()),
                (
                    "x-erpx-context-permissions".to_owned(),
                    "inventory.read,inventory.write".to_owned(),
                ),
                (
                    "x-erpx-context-modules".to_owned(),
                    "inventory,finance".to_owned(),
                ),
            ],
            RouterTransport {
                router: router.clone(),
                handle: tokio::runtime::Handle::current(),
            },
        )
        .with_context(
            ClientContext::new(
                COMPANY,
                ASSIGNMENT,
                u64::try_from(revision).unwrap(),
                u64::try_from(assignment_version).unwrap(),
                None,
                None,
            )
            .unwrap(),
        );
        let typed = tokio::task::spawn_blocking(move || {
            let page = run_typed(typed_port.list_transits()).expect("typed transit list");
            let typed_detail = run_typed(typed_port.get_transit_detail("transit-1"))
                .expect("typed transit detail")
                .expect("typed transit detail some");
            let missing = run_typed(typed_port.get_transit_detail("transit-9"))
                .expect("typed transit missing");
            let alien = run_typed(typed_port.get_transit_detail("transit-other"))
                .expect("typed transit alien");
            let invalid = run_typed(typed_port.get_transit_detail("bad id"));
            let anon_list = run_typed(anon_port.list_transits());
            let stale_detail = run_typed(stale_port.get_transit_detail("transit-1"));
            let wrong_origin = run_typed(wrong_origin_port.list_transits());
            let forged_page = run_typed(forged_port.list_transits())
                .expect("typed transit forged headers");
            (
                page,
                typed_detail,
                missing,
                alien,
                invalid,
                anon_list,
                stale_detail,
                wrong_origin,
                forged_page,
            )
        })
        .await
        .unwrap();
        assert!(typed.0.items.iter().any(|item| item.id == "transit-1"));
        assert_eq!(typed.1.transit.id, "transit-1");
        assert_eq!(typed.1.transit.number, "TR-1");
        assert_eq!(typed.1.transit.status, "in_transit");
        assert_eq!(typed.1.transit.version, 1);
        assert_eq!(typed.1.transit.transfer_id, "transfer-1");
        assert_eq!(typed.1.transit.currency, "THB");
        assert_eq!(typed.1.transit.due_date, "2026-09-04");
        assert_eq!(typed.1.lines.len(), 1);
        assert_eq!(typed.1.lines[0].id, "transit-line-1");
        assert_eq!(typed.1.lines[0].quantity_milli, 3000);
        assert_eq!(typed.2, None);
        assert_eq!(typed.1.transit.source_name, "Transit source");
        assert_eq!(typed.1.transit.target_name, "Transit destination");
        assert_eq!(typed.1.transit.dispatch_date.as_deref(), Some("2026-09-02"));
        assert_eq!(
            typed.1.transit.tracking_reference.as_deref(),
            Some("SIM-1")
        );
        assert_eq!(typed.1.transit.pending_losses, 0);
        assert_eq!(typed.1.transit.receivable_count, 1);
        assert_eq!(typed.1.lines[0].product_id, "product-1");
        assert_eq!(typed.1.lines[0].sku, "TSKU1");
        assert_eq!(typed.1.lines[0].name, "Transit product");
        assert_eq!(typed.1.lines[0].tracking_mode, "none");
        assert_eq!(typed.1.lines[0].received_milli, 0);
        assert_eq!(typed.1.lines[0].lost_milli, 0);
        assert_eq!(typed.1.lines[0].pending_loss_milli, 0);
        assert_eq!(typed.1.lines[0].value_minor, 3000);
        assert_eq!(typed.1.lines[0].settled_value_minor, 0);
        assert!(typed.1.lots.is_empty());
        assert!(typed.1.events.is_empty());
        let list_transit = typed
            .0
            .items
            .iter()
            .find(|item| item.id == "transit-1")
            .expect("typed transit list row");
        assert_eq!(list_transit, &typed.1.transit);
        assert_eq!(typed.3, None);
        assert!(!typed.0.items.iter().any(|item| item.id == "transit-other"));
        assert!(
            matches!(&typed.4, Err(SupplyError::Invalid(_))),
            "{:?}",
            typed.4
        );
        assert!(
            matches!(&typed.5, Err(SupplyError::Unauthorized)),
            "{:?}",
            typed.5
        );
        assert!(
            matches!(&typed.6, Err(SupplyError::Conflict { code: Some(code), .. }) if code.as_str() == "WORK_CONTEXT_CHANGED"),
            "{:?}",
            typed.6
        );
        assert!(
            matches!(&typed.7, Err(SupplyError::Forbidden)),
            "{:?}",
            typed.7
        );
        assert!(typed.8.items.iter().any(|item| item.id == "transit-1"));
        let anonymous = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &empty,
            &stamps(revision),
            None,
        )
        .await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED, "{}", anonymous.json);
        let stale = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &stamps(revision + 1),
            None,
        )
        .await;
        assert_eq!(stale.status, StatusCode::CONFLICT, "{}", stale.json);
        assert_eq!(stale.json["error"]["code"], "WORK_CONTEXT_CHANGED");
        let mut forged = stamps(revision);
        forged.push(("x-erpx-context-user", "fixture-b".to_owned()));
        forged.push((
            "x-erpx-context-permissions",
            "inventory.read,inventory.write".to_owned(),
        ));
        forged.push(("x-erpx-context-modules", "inventory,finance".to_owned()));
        let forged_no_session = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &empty,
            &forged,
            None,
        )
        .await;
        assert_eq!(forged_no_session.status, StatusCode::UNAUTHORIZED, "{}", forged_no_session.json);
        assert_eq!(forged_no_session.json["error"]["code"], "UNAUTHENTICATED");
        let mut forged_user_stamps = stamps(revision);
        forged_user_stamps.push(("x-erpx-context-user", "fixture-b".to_owned()));
        forged_user_stamps.push((
            "x-erpx-context-permissions",
            "inventory.read".to_owned(),
        ));
        forged_user_stamps.push(("x-erpx-context-modules", "inventory".to_owned()));
        let forged_user = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &forged_user_stamps,
            None,
        )
        .await;
        assert_eq!(forged_user.status, StatusCode::CONFLICT, "{}", forged_user.json);
        assert_eq!(forged_user.json["error"]["code"], "WORK_CONTEXT_CHANGED");
        let mut forged_permissions_stamps = stamps(revision);
        forged_permissions_stamps.push((
            "x-erpx-context-permissions",
            "inventory.read,inventory.write".to_owned(),
        ));
        let forged_permissions = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &forged_permissions_stamps,
            None,
        )
        .await;
        assert_eq!(forged_permissions.status, StatusCode::CONFLICT, "{}", forged_permissions.json);
        assert_eq!(forged_permissions.json["error"]["code"], "WORK_CONTEXT_CHANGED");
        let mut optional_stamps = stamps(revision);
        optional_stamps.push(("x-erpx-context-module", "inventory".to_owned()));
        optional_stamps.push(("x-erpx-context-destination", "inventory-transit".to_owned()));
        optional_stamps.push(("x-erpx-context-proof", "synthetic-proof".to_owned()));
        let optional_context = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &optional_stamps,
            None,
        )
        .await;
        assert_eq!(optional_context.status, StatusCode::OK, "{}", optional_context.json);
        assert_eq!(optional_context.json["data"]["transit"]["id"], "transit-1");
        let partial_core_stamps = vec![
            ("x-erpx-context-company", COMPANY.to_owned()),
            ("x-erpx-context-revision", revision.to_string()),
        ];
        let partial_core = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &partial_core_stamps,
            None,
        )
        .await;
        assert_eq!(partial_core.status, StatusCode::CONFLICT, "{}", partial_core.json);
        assert_eq!(partial_core.json["error"]["code"], "WORK_CONTEXT_CHANGED");
        let mut stale_version_stamps = stamps(revision);
        stale_version_stamps[3].1 = (assignment_version + 1).to_string();
        let stale_version = call(
            &router,
            "GET",
            ACME_HOST,
            Some(ACME_ORIGIN),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &product_jar,
            &stale_version_stamps,
            None,
        )
        .await;
        assert_eq!(stale_version.status, StatusCode::CONFLICT, "{}", stale_version.json);
        assert_eq!(stale_version.json["error"]["code"], "WORK_CONTEXT_CHANGED");
        };
        #[cfg(feature = "private-field-api")]
        {
            let result = tokio::spawn(body).await;
            runtime.close().await;
            match result {
                Ok(()) => {}
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(_) => panic!("transit test was cancelled"),
            }
        }
        #[cfg(not(feature = "private-field-api"))]
        body.await;
    })
    .await;
}

struct GuardBackend;

impl erpx_inventory_server::public::native_command_http::NativeCommandHttpBackend for GuardBackend {
    fn execute<'a>(
        &'a self,
        _request: erpx_inventory_server::public::native_command_http::NativeCommandHttpRequest<'a>,
    ) -> erpx_inventory_server::public::native_command_http::NativeCommandHttpFuture<'a> {
        Box::pin(async { Ok(serde_json::json!({"affected": 0})) })
    }
}

fn guard_router(pool: &DatabasePool) -> Router {
    use erpx_inventory_server::public::inventory_plan_execute::PgInventoryPlanExecutor;
    use erpx_inventory_server::public::native_command_http::native_company_command_router_with_plan_executor_and_origins;
    native_company_command_router_with_plan_executor_and_origins(
        vec![COMPANY.to_owned()],
        Arc::new(GuardBackend),
        Some(Arc::new(PgInventoryPlanExecutor::new(pool.clone()))),
        vec![(COMPANY.to_owned(), ACME_ORIGIN.to_owned())],
    )
    .unwrap()
}

async fn guard_call(
    router: &Router,
    company: &str,
    origin: Option<&str>,
    permissions: &str,
    body: &str,
    key: &str,
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/companies/{company}/inventory/guard-plan"
        ))
        .header("host", ACME_HOST)
        .header("x-erpx-context-user", "fixture-a")
        .header("x-erpx-context-company", COMPANY)
        .header("x-erpx-context-assignment", ASSIGNMENT)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3")
        .header("x-erpx-context-permissions", permissions)
        .header("x-erpx-context-modules", "inventory")
        .header("idempotency-key", key)
        .header("content-type", "application/json");
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

async fn seed_guard_plan(pool: &DatabasePool, now: i64) {
    seed_transit(pool, now).await;
    sqlx::raw_sql(
        "UPDATE assignments SET valid_from=0,valid_until=4102444800000 WHERE id='assignment-transit-a';UPDATE inventory_transit SET status='awaiting_dispatch' WHERE id='transit-1';INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,submitted_at,posted_at,created_at,updated_at,delivery_mode,arrival_due_date) VALUES('transfer-independent','company','warehouse-source','warehouse-target','branch','branch',1,1,'TR-IND','2026-09-02','Synthetic independent replenishment','posted',3,3000,'fixture-a','fixture-a','fixture-a',0,0,0,0,'transit','2026-09-04');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn assert_guard_error(
    response: (StatusCode, serde_json::Value),
    status: StatusCode,
    code: &str,
) {
    assert_eq!(response.0, status, "{}", response.1);
    assert_eq!(response.1["error"]["code"], code);
    assert!(response.1.get("data").is_none());
}

fn assert_guard_allowed(response: (StatusCode, serde_json::Value), allowed: bool) {
    assert_eq!(response.0, StatusCode::OK, "{}", response.1);
    assert_eq!(response.1["data"]["rows"][0]["allowed"], allowed);
}

#[tokio::test]
async fn company_guard_plan_origin_scoped_to_transit_kinds() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        seed_guard_plan(pool, review::account::fixture::account::NOW).await;
        let router = guard_router(pool);
        let read_prepare = "inventory.read,inventory.prepare";
        let transit_body = r#"{"kind":"inventory_guard_attachment_owner_transit","values":["transit-1","company",1,"assignment-transit-a","fixture-a","custom_inventory_read",3],"operation":"transit.dispatch"}"#;
        assert_guard_error(
            guard_call(&router, COMPANY, None, read_prepare, transit_body, "guard-transit-missing-origin").await,
            StatusCode::FORBIDDEN,
            "ORIGIN_FORBIDDEN",
        );
        assert_eq!(side_effects(pool, "guard-transit-missing-origin").await, (0, 0));
        assert_eq!(counts(pool, "transfer-1").await, (1, 1, 0, 0, 0));
        assert_guard_error(
            guard_call(&router, COMPANY, Some("https://wrong.example.test"), read_prepare, transit_body, "guard-transit-wrong-origin").await,
            StatusCode::FORBIDDEN,
            "ORIGIN_FORBIDDEN",
        );
        assert_guard_error(
            guard_call(&router, COMPANY, Some(ACME_ORIGIN), "inventory.read", transit_body, "guard-transit-read-only").await,
            StatusCode::FORBIDDEN,
            "INVENTORY_ACTOR_FORBIDDEN",
        );
        assert_eq!(side_effects(pool, "guard-transit-read-only").await, (0, 0));
        assert_guard_allowed(
            guard_call(&router, COMPANY, Some(ACME_ORIGIN), read_prepare, transit_body, "guard-transit-exact-origin").await,
            true,
        );
        let parent_body = r#"{"kind":"inventory_guard_attachment_owner_transfers_transit_parent","values":["transfer-1","company",3,"transit-1",1,null,null,"assignment-transit-a","fixture-a",3],"operation":"transit.dispatch"}"#;
        assert_guard_error(
            guard_call(&router, COMPANY, None, read_prepare, parent_body, "guard-parent-missing-origin").await,
            StatusCode::FORBIDDEN,
            "ORIGIN_FORBIDDEN",
        );
        assert_guard_allowed(
            guard_call(&router, COMPANY, Some(ACME_ORIGIN), read_prepare, parent_body, "guard-parent-exact-origin").await,
            true,
        );
        assert_guard_error(
            guard_call(&router, COMPANY, Some(ACME_ORIGIN), "inventory.read", parent_body, "guard-parent-read-only").await,
            StatusCode::FORBIDDEN,
            "INVENTORY_ACTOR_FORBIDDEN",
        );
        let unproven_body = r#"{"kind":"inventory_guard_attachment_owner_transfers_transit_parent","values":["transfer-independent","company",3,"transit-1",1,null,null,"assignment-transit-a","fixture-a",3],"operation":"transit.dispatch"}"#;
        assert_guard_allowed(
            guard_call(&router, COMPANY, Some(ACME_ORIGIN), read_prepare, unproven_body, "guard-parent-unproven").await,
            false,
        );
        assert_eq!(counts(pool, "transfer-1").await, (1, 1, 0, 0, 0));
        assert_eq!(counts(pool, "transfer-independent").await, (1, 0, 0, 0, 0));
    })
    .await;
}

#[tokio::test]
async fn company_guard_plan_ordinary_callers_retain_head_origin_behavior() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        seed_guard_plan(pool, review::account::fixture::account::NOW).await;
        let router = guard_router(pool);
        let with_write = "inventory.read,inventory.prepare,inventory.write";
        let transfer_body = r#"{"kind":"inventory_guard_attachment_owner_transfers","values":["transfer-independent","company",3],"operation":"transfer.post"}"#;
        assert_guard_allowed(
            guard_call(&router, COMPANY, None, with_write, transfer_body, "guard-ordinary-missing-origin").await,
            true,
        );
        assert_guard_allowed(
            guard_call(&router, COMPANY, Some("https://wrong.example.test"), with_write, transfer_body, "guard-ordinary-wrong-origin").await,
            true,
        );
        assert_guard_allowed(
            guard_call(&router, COMPANY, Some(ACME_ORIGIN), with_write, transfer_body, "guard-ordinary-exact-origin").await,
            true,
        );
        assert_guard_error(
            guard_call(&router, COMPANY, None, "inventory.read,inventory.prepare", transfer_body, "guard-ordinary-no-write").await,
            StatusCode::FORBIDDEN,
            "INVENTORY_ACTOR_FORBIDDEN",
        );
        assert_eq!(side_effects(pool, "guard-ordinary-no-write").await, (0, 0));
        let alien_body = r#"{"kind":"inventory_guard_attachment_owner_transfers","values":["transfer-independent","other-company",3],"operation":"transfer.post"}"#;
        assert_guard_allowed(
            guard_call(&router, COMPANY, None, with_write, alien_body, "guard-ordinary-alien-company").await,
            false,
        );
        let lot_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let missing = guard_call(&router, COMPANY, None, with_write, lot_body, "guard-lot-missing-origin").await;
        assert_eq!(missing.0, StatusCode::OK, "{}", missing.1);
        assert!(missing.1["data"]["rows"][0]["allowed"].is_boolean());
        let wrong = guard_call(&router, COMPANY, Some("https://wrong.example.test"), with_write, lot_body, "guard-lot-wrong-origin").await;
        assert_eq!(wrong.0, StatusCode::OK, "{}", wrong.1);
        assert!(wrong.1["data"]["rows"][0]["allowed"].is_boolean());
        let transit_body = r#"{"kind":"inventory_guard_attachment_owner_transit","values":["transit-1","company",1,"assignment-transit-a","fixture-a","custom_inventory_read",3],"operation":"transit.dispatch"}"#;
        assert_guard_error(
            guard_call(&router, "other-company", Some(ACME_ORIGIN), with_write, transit_body, "guard-transit-unknown-company").await,
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
        );
        assert_eq!(counts(pool, "transfer-independent").await, (1, 0, 0, 0, 0));
    })
    .await;
}

#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::UnavailableInvitationCredentialAuthority;
#[cfg(feature = "private-field-api")]
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, load_migrations, migrate_database,
};
#[cfg(feature = "private-field-api")]
use std::sync::atomic::AtomicI64;
#[cfg(all(feature = "private-field-api", unix))]
use std::os::unix::fs::PermissionsExt;
#[cfg(feature = "private-field-api")]
use std::path::{Path, PathBuf};

#[cfg(feature = "private-field-api")]
const BROWSER_ACCOUNT_HOST: &str = "account.erpxbrowser.test:3102";
#[cfg(feature = "private-field-api")]
const BROWSER_ACME_HOST: &str = "acme.erpxbrowser.test:3102";
#[cfg(feature = "private-field-api")]
const BROWSER_NORTHSTAR_HOST: &str = "northstar.erpxbrowser.test:3102";
#[cfg(feature = "private-field-api")]
const BROWSER_ADMIN_HOST: &str = "admin.erpxbrowser.test:3102";
#[cfg(feature = "private-field-api")]
const BROWSER_LISTEN: &str = "127.0.0.1:3102";

#[cfg(feature = "private-field-api")]
fn browser_invalidator(
    holdings: &[DatabasePool; 3],
    clock: Arc<review::account::fixture::MutableClock>,
) -> Arc<
    dyn erpx_identity_access_server::public::account_revocation::AccountWorkContextInvalidation,
> {
    use erpx_identity_access_server::public::account_revocation::{
        AccountHoldingWriter, PostgresAccountWorkContextInvalidation,
    };
    Arc::new(
        PostgresAccountWorkContextInvalidation::new(
            BTreeMap::from([
                (
                    HoldingId::new("h001").unwrap(),
                    AccountHoldingWriter {
                        write_binding: "HOLDING_H001_DB".into(),
                        pool: holdings[0].clone(),
                    },
                ),
                (
                    HoldingId::new("h002").unwrap(),
                    AccountHoldingWriter {
                        write_binding: "HOLDING_H002_DB".into(),
                        pool: holdings[1].clone(),
                    },
                ),
                (
                    HoldingId::new("h003").unwrap(),
                    AccountHoldingWriter {
                        write_binding: "HOLDING_H003_DB".into(),
                        pool: holdings[2].clone(),
                    },
                ),
            ]),
            clock,
        )
        .unwrap(),
    )
}

#[cfg(feature = "private-field-api")]
async fn with_browser_system<F, Fut>(test: F)
where
    F: FnOnce(review::account::System, DatabasePool) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok(),
        "transit browser fixture requires ERPX_TEST_ADMIN_URL when explicitly enabled"
    );
    review::account::database::with_database_scoped(3, "control_db", move |control| async move {
        review::account::database::with_database_scoped(3, "h001_db", move |a| async move {
            review::account::database::with_database_scoped(3, "h002_db", move |b| async move {
                review::account::database::with_database_scoped(3, "h003_db", move |c| async move {
                    let holdings = [a.clone(), b.clone()];
                    let invalidated = [a.clone(), b.clone(), c.clone()];
                    let files = load_migrations(
                        review::account::fixture::migration_root(),
                        MigrationTrack::HoldingWrite,
                    )
                    .await
                    .unwrap();
                    for pool in [&a, &b, &c] {
                        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
                            .await
                            .unwrap();
                    }
                    let clock = Arc::new(review::account::fixture::MutableClock(
                        AtomicI64::new(review::account::fixture::account::NOW),
                    ));
                    let scenario = review::account::fixture::setup_with_clock_and_invalidation(
                        &control,
                        Arc::new(UnavailableInvitationCredentialAuthority),
                        clock.clone(),
                        browser_invalidator(&invalidated, clock),
                    )
                    .await;
                    sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding) VALUES('h002','northstar','Synthetic Northstar','HOLDING_H002_DB','HOLDING_H002_READ_DB','HOLDING_H002_FILES')").execute(control.raw()).await.unwrap();
                    sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding) VALUES('h003','erpx','Synthetic Erpx','HOLDING_H003_DB','HOLDING_H003_READ_DB','HOLDING_H003_FILES')").execute(control.raw()).await.unwrap();
                    test(
                        review::account::System {
                            control,
                            holdings,
                            scenario,
                        },
                        c,
                    )
                    .await;
                })
                .await;
            })
            .await;
        })
        .await;
    })
    .await;
}

#[cfg(feature = "private-field-api")]
fn browser_fixture_env() -> Option<(String, String, String, PathBuf, PathBuf)> {
    if std::env::var("ERPX_TRANSIT_BROWSER_FIXTURE").ok().as_deref() != Some("1") {
        return None;
    }
    let allowed = [
        "ERPX_TEST_ADMIN_URL",
        "ERPX_TRANSIT_BROWSER_FIXTURE",
        "ERPX_TRANSIT_WEB_BUNDLE_DIR",
        "ERPX_TRANSIT_READY_FILE",
        "ERPX_TRANSIT_STOP_FILE",
        "ERPX_TRANSIT_TLS_CERT_FILE",
        "ERPX_TRANSIT_TLS_KEY_FILE",
    ];
    let denied = ["BETTER_AUTH_SECRET", "RESEND_API_KEY", "RESEND_FROM"];
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy().into_owned();
        assert!(
            key == "PATH"
                || allowed.contains(&key.as_str())
                || (!key.starts_with("ERPX_") && !denied.contains(&key.as_str())),
            "transit browser fixture environment is not lease-only"
        );
    }
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok(),
        "transit browser fixture requires ERPX_TEST_ADMIN_URL when explicitly enabled"
    );
    let bundle = std::env::var("ERPX_TRANSIT_WEB_BUNDLE_DIR")
        .expect("transit web bundle dir required");
    assert!(
        std::path::Path::new(&bundle).is_absolute(),
        "transit web bundle dir must be absolute"
    );
    let ready =
        std::env::var("ERPX_TRANSIT_READY_FILE").expect("transit ready file required");
    let stop = std::env::var("ERPX_TRANSIT_STOP_FILE").expect("transit stop file required");
    let scratch = Path::new(&ready)
        .parent()
        .expect("transit ready file must have a parent directory")
        .canonicalize()
        .expect("transit ready parent directory must exist");
    let stop_parent = Path::new(&stop)
        .parent()
        .expect("transit stop file must have a parent directory")
        .canonicalize()
        .expect("transit stop parent directory must exist");
    assert!(
        stop_parent == scratch,
        "transit ready and stop files must share the scratch directory"
    );
    let cert = tls_scratch_file(
        std::env::var("ERPX_TRANSIT_TLS_CERT_FILE").expect("transit TLS cert file required"),
        &scratch,
    );
    let key = tls_scratch_file(
        std::env::var("ERPX_TRANSIT_TLS_KEY_FILE").expect("transit TLS key file required"),
        &scratch,
    );
    assert!(cert != key, "transit TLS cert and key must be different files");
    Some((bundle, ready, stop, cert, key))
}

#[cfg(feature = "private-field-api")]
fn tls_scratch_file(raw: String, scratch: &Path) -> PathBuf {
    let path = Path::new(&raw);
    assert!(path.is_absolute(), "transit TLS path must be absolute");
    let linked = path
        .symlink_metadata()
        .expect("transit TLS path must exist");
    assert!(
        !linked.file_type().is_symlink(),
        "transit TLS path must not be a symlink"
    );
    assert!(linked.is_file(), "transit TLS path must be a regular file");
    let canonical = path.canonicalize().expect("transit TLS path must exist");
    assert!(canonical.is_file(), "transit TLS path must be a regular file");
    #[cfg(unix)]
    {
        assert_eq!(
            canonical.metadata().unwrap().permissions().mode() & 0o777,
            0o600,
            "transit TLS path must be 0600"
        );
    }
    assert!(
        canonical.parent() == Some(scratch),
        "transit TLS path must be in the scratch directory"
    );
    canonical
}

#[cfg(feature = "private-field-api")]
async fn transit_browser_document(
    control: &DatabasePool,
    holdings: &[DatabasePool; 3],
    bundle: &str,
) -> serde_json::Value {
    let doc = serde_json::json!({
        "version":1,"mode":"development","transport":"direct-loopback","listen":BROWSER_LISTEN,
        "accountHost":BROWSER_ACCOUNT_HOST,"requireEmailVerification":true,"passwordWorkers":1,"maximumRequests":8,"requestTimeoutMs":5000,
        "control":private_session_config::scoped(control,"control_db").await,
        "holdings":[
            {"holdingId":"h001","slug":"acme","host":BROWSER_ACME_HOST,"writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":private_session_config::scoped(&holdings[0],"h001_db").await},
            {"holdingId":"h002","slug":"northstar","host":BROWSER_NORTHSTAR_HOST,"writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":private_session_config::scoped(&holdings[1],"h002_db").await},
            {"holdingId":"h003","slug":"erpx","host":BROWSER_ADMIN_HOST,"writeBinding":"HOLDING_H003_DB","readBinding":"HOLDING_H003_READ_DB","filesBinding":"HOLDING_H003_FILES","database":private_session_config::scoped(&holdings[2],"h003_db").await}
        ],
        "webBundleDir":bundle,
        "accountBootstrap":true,
        "inventoryAvailabilityReads":[{"holdingId":"h001","companyId":COMPANY}]
    });
    lease_guard(&doc["control"]);
    for index in 0..3 {
        lease_guard(&doc["holdings"][index]["database"]);
    }
    for key in [
        "graphWebhook",
        "financeWorkflowManifest",
        "controlRead",
        "readDatabase",
        "projectionDatabase",
        "productDatabases",
        "financeJournalReads",
    ] {
        assert!(
            doc.get(key).is_none(),
            "transit browser document key must be absent"
        );
    }
    assert_eq!(
        doc["accountBootstrap"], true,
        "transit browser document must keep account bootstrap"
    );
    assert!(
        doc.get("inventoryAvailabilityReads").is_some(),
        "transit browser document must keep inventory reads"
    );
    assert_eq!(
        doc["accountHost"], BROWSER_ACCOUNT_HOST,
        "transit browser account host must be explicit 3102"
    );
    for index in 0..3 {
        assert!(
            doc["holdings"][index]["host"]
                .as_str()
                .is_some_and(|host| host.ends_with(":3102")),
            "transit browser holding host must carry 3102"
        );
    }
    doc
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
async fn transit_browser_runtime(
    system: &review::account::System,
    h003: DatabasePool,
    bundle: &str,
) -> DevelopmentApiRuntime {
    let holdings = [system.holdings[0].clone(), system.holdings[1].clone(), h003];
    let doc = transit_browser_document(&system.control, &holdings, bundle).await;
    let config = DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
        &doc.to_string(),
    )
    .expect("synthetic TLS fixture configuration");
    assemble_development_api(
        config,
        system.scenario.clock.clone(),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await
    .unwrap()
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
fn transit_browser_document_response(
    index: &[u8],
    headers: &axum::http::HeaderMap,
    expected_host: &str,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let mut values = headers.get_all(axum::http::header::HOST).iter();
    let host = match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    };
    if host != Some(expected_host) {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    (
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/html; charset=utf-8",
            ),
            (axum::http::header::CACHE_CONTROL, "no-cache"),
        ],
        index.to_vec(),
    )
        .into_response()
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
async fn transit_browser_account_document(
    axum::Extension(index): axum::Extension<Arc<Vec<u8>>>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    transit_browser_document_response(&index, &headers, BROWSER_ACCOUNT_HOST)
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
async fn transit_browser_acme_document(
    axum::Extension(index): axum::Extension<Arc<Vec<u8>>>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    transit_browser_document_response(&index, &headers, BROWSER_ACME_HOST)
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
fn transit_browser_document_router(bundle: &str) -> Router {
    let index = Arc::new(
        std::fs::read(Path::new(bundle).join("dom").join("index.html"))
            .expect("transit browser DOM index unreadable"),
    );
    Router::new()
        .route(
            "/login",
            axum::routing::get(transit_browser_account_document),
        )
        .route(
            "/dom/login",
            axum::routing::get(transit_browser_account_document),
        )
        .route(
            "/blitz/login",
            axum::routing::get(transit_browser_account_document),
        )
        .route(
            "/choose-work-role",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/dom/choose-work-role",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/blitz/choose-work-role",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/holdings/acme/inventory-quality/transit",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/dom/holdings/acme/inventory-quality/transit",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/blitz/holdings/acme/inventory-quality/transit",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/holdings/acme/inventory-quality/transit/transit-1/overview",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/dom/holdings/acme/inventory-quality/transit/transit-1/overview",
            axum::routing::get(transit_browser_acme_document),
        )
        .route(
            "/blitz/holdings/acme/inventory-quality/transit/transit-1/overview",
            axum::routing::get(transit_browser_acme_document),
        )
        .layer(axum::Extension(index))
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
#[tokio::test]
async fn transit_browser_document_routes_require_exact_browser_hosts() {
    let dir = std::env::temp_dir().join(format!(
        "erpx-transit-browser-doc-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("dom")).unwrap();
    std::fs::write(dir.join("dom").join("index.html"), b"transit-index").unwrap();
    let router = transit_browser_document_router(dir.to_str().unwrap());
    let mut results = Vec::new();
    for (path, host, expected) in [
        ("/login", BROWSER_ACCOUNT_HOST, StatusCode::OK),
        ("/dom/login", BROWSER_ACCOUNT_HOST, StatusCode::OK),
        ("/blitz/login", BROWSER_ACCOUNT_HOST, StatusCode::OK),
        ("/choose-work-role", BROWSER_ACME_HOST, StatusCode::OK),
        ("/dom/choose-work-role", BROWSER_ACME_HOST, StatusCode::OK),
        ("/blitz/choose-work-role", BROWSER_ACME_HOST, StatusCode::OK),
        (
            "/holdings/acme/inventory-quality/transit",
            BROWSER_ACME_HOST,
            StatusCode::OK,
        ),
        (
            "/dom/holdings/acme/inventory-quality/transit",
            BROWSER_ACME_HOST,
            StatusCode::OK,
        ),
        (
            "/blitz/holdings/acme/inventory-quality/transit",
            BROWSER_ACME_HOST,
            StatusCode::OK,
        ),
        (
            "/holdings/acme/inventory-quality/transit/transit-1/overview",
            BROWSER_ACME_HOST,
            StatusCode::OK,
        ),
        (
            "/dom/holdings/acme/inventory-quality/transit/transit-1/overview",
            BROWSER_ACME_HOST,
            StatusCode::OK,
        ),
        (
            "/blitz/holdings/acme/inventory-quality/transit/transit-1/overview",
            BROWSER_ACME_HOST,
            StatusCode::OK,
        ),
        ("/login", BROWSER_ACME_HOST, StatusCode::NOT_FOUND),
        ("/dom/login", BROWSER_ACME_HOST, StatusCode::NOT_FOUND),
        ("/blitz/login", BROWSER_ACME_HOST, StatusCode::NOT_FOUND),
        ("/choose-work-role", BROWSER_ACCOUNT_HOST, StatusCode::NOT_FOUND),
        ("/dom/choose-work-role", BROWSER_ACCOUNT_HOST, StatusCode::NOT_FOUND),
        ("/blitz/choose-work-role", BROWSER_ACCOUNT_HOST, StatusCode::NOT_FOUND),
        (
            "/dom/holdings/acme/inventory-quality/transit",
            BROWSER_ACCOUNT_HOST,
            StatusCode::NOT_FOUND,
        ),
        (
            "/blitz/holdings/acme/inventory-quality/transit/transit-1/overview",
            BROWSER_ACCOUNT_HOST,
            StatusCode::NOT_FOUND,
        ),
        ("/login", "account.erpxbrowser.test", StatusCode::NOT_FOUND),
        (
            "/dom/holdings/acme/inventory-quality/transit",
            "acme.erpxbrowser.test",
            StatusCode::NOT_FOUND,
        ),
        ("/launch", BROWSER_ACCOUNT_HOST, StatusCode::NOT_FOUND),
    ] {
        let request = Request::builder()
            .method("GET")
            .uri(path)
            .header("host", host)
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        results.push((path, host, expected, status, body));
    }
    let _ = std::fs::remove_dir_all(&dir);
    for (path, host, expected, status, body) in results {
        assert_eq!(
            status, expected,
            "transit browser document {path} host {host}"
        );
        if expected == StatusCode::OK {
            assert_eq!(
                &body[..],
                &b"transit-index"[..],
                "transit browser document body {path}"
            );
        }
    }
    let mut duplicate = axum::http::HeaderMap::new();
    duplicate.append(
        axum::http::header::HOST,
        axum::http::HeaderValue::from_static(BROWSER_ACCOUNT_HOST),
    );
    duplicate.append(
        axum::http::header::HOST,
        axum::http::HeaderValue::from_static(BROWSER_ACCOUNT_HOST),
    );
    assert_eq!(
        transit_browser_document_response(b"transit-index", &duplicate, BROWSER_ACCOUNT_HOST)
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        transit_browser_document_response(
            b"transit-index",
            &axum::http::HeaderMap::new(),
            BROWSER_ACCOUNT_HOST,
        )
        .status(),
        StatusCode::NOT_FOUND
    );
}

#[cfg(feature = "private-field-api")]
async fn browser_wait_stop(stop: &str) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(900);
    loop {
        if std::path::Path::new(stop).exists() {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

#[cfg(feature = "private-field-api")]
struct TlsListener {
    listener: tokio::net::TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
}

#[cfg(feature = "private-field-api")]
impl axum::serve::Listener for TlsListener {
    type Io = tokio_rustls::server::TlsStream<tokio::net::TcpStream>;
    type Addr = std::net::SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            match self.listener.accept().await {
                Ok((stream, address)) => {
                    match tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        self.acceptor.accept(stream),
                    )
                    .await
                    {
                        Ok(Ok(tls)) => return (tls, address),
                        _ => continue,
                    }
                }
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

#[cfg(feature = "private-field-api")]
fn browser_tls_acceptor(cert: &Path, key: &Path) -> Result<tokio_rustls::TlsAcceptor, &'static str> {
    let cert_bytes = std::fs::read(cert).map_err(|_| "transit TLS cert unreadable")?;
    if cert_bytes.is_empty() {
        return Err("transit TLS cert invalid");
    }
    let cert_der = rustls::pki_types::CertificateDer::from(cert_bytes);
    let key_bytes = std::fs::read(key).map_err(|_| "transit TLS key unreadable")?;
    if key_bytes.is_empty() {
        return Err("transit TLS key invalid");
    }
    let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(key_bytes.into());
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| "transit TLS config invalid")?
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key_der)
    .map_err(|_| "transit TLS cert and key mismatch")?;
    Ok(tokio_rustls::TlsAcceptor::from(Arc::new(config)))
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
#[tokio::test]
async fn transit_browser_loopback_serves_sign_in_sso_and_transit_in_actual_browser() {
    let Some((bundle, ready, stop, cert, key)) = browser_fixture_env() else {
        eprintln!("skipping transit browser fixture: ERPX_TRANSIT_BROWSER_FIXTURE=1 required");
        return;
    };
    with_browser_system(move |system, h003| async move {
        seed_transit(&system.holdings[0], review::account::fixture::account::NOW).await;
        seed_transit_browser_allocations(&system.holdings[0]).await;
        let document_router = transit_browser_document_router(&bundle);
        let runtime = transit_browser_runtime(&system, h003, &bundle).await;
        let forms_hosts = vec![
            (BROWSER_ACME_HOST.to_owned(), "acme".to_owned()),
            (BROWSER_NORTHSTAR_HOST.to_owned(), "northstar".to_owned()),
            (BROWSER_ADMIN_HOST.to_owned(), "erpx".to_owned()),
        ];
        let bundle_router = match transit_browser_bundle_router(
            std::path::PathBuf::from(&bundle),
            &forms_hosts,
        ) {
            Ok(router) => router,
            Err(error) => {
                runtime.close().await;
                panic!("transit browser bundle router failed: {error}");
            }
        };
        let router = runtime.router().merge(bundle_router).merge(document_router);
        let tls_acceptor = match browser_tls_acceptor(&cert, &key) {
            Ok(acceptor) => acceptor,
            Err(error) => {
                runtime.close().await;
                panic!("transit browser TLS acceptor failed: {error}");
            }
        };
        if runtime.listen_address().to_string() != BROWSER_LISTEN {
            runtime.close().await;
            panic!("transit browser listen must be loopback 3102 only");
        }
        let listener = match tokio::net::TcpListener::bind(runtime.listen_address()).await {
            Ok(listener) => TlsListener {
                listener,
                acceptor: tls_acceptor,
            },
            Err(error) => {
                runtime.close().await;
                panic!("transit browser loopback bind failed: {error}");
            }
        };
        let server_stop = stop.clone();
        let mut server = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    browser_wait_stop(&server_stop).await;
                })
                .await
        });
        let body_stop = stop.clone();
        let body = tokio::spawn(async move {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                if tokio::net::TcpStream::connect(BROWSER_LISTEN).await.is_ok() {
                    break;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "transit browser server readiness timeout"
                );
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            std::fs::write(&ready, b"ready").unwrap();
            browser_wait_stop(&body_stop).await;
        });
        let body_result = body.await;
        let _ = std::fs::write(&stop, b"stop");
        let server_result = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            &mut server,
        )
        .await;
        if server_result.is_err() {
            server.abort();
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                &mut server,
            )
            .await;
        }
        runtime.close().await;
        match body_result {
            Ok(()) => {}
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => panic!("transit browser fixture was cancelled"),
        }
        match server_result {
            Ok(result) => result.unwrap().unwrap(),
            Err(_) => panic!("transit browser server shutdown timeout"),
        }
    })
    .await;
}

#[cfg(all(feature = "business-http", feature = "private-field-api"))]
#[tokio::test]
async fn synthetic_inventory_only_mounts_transit_list_and_detail_without_writes() {
    with_browser_system(move |system, h003| async move {
        let dir = std::env::temp_dir().join(format!(
            "erpx-transit-inventory-only-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dom")).unwrap();
        std::fs::write(dir.join("dom").join("index.html"), b"transit-index").unwrap();
        let bundle = dir.to_str().unwrap().to_owned();
        let runtime = transit_browser_runtime(&system, h003, &bundle).await;
        let router = runtime.router();
        let origin = format!("https://{BROWSER_ACME_HOST}");
        let empty: BTreeMap<String, String> = BTreeMap::new();
        let list_reply = call(
            &router,
            "GET",
            BROWSER_ACME_HOST,
            Some(&origin),
            "/api/v1/holdings/acme/stock-transit",
            &empty,
            &[],
            None,
        )
        .await;
        let detail_reply = call(
            &router,
            "GET",
            BROWSER_ACME_HOST,
            Some(&origin),
            "/api/v1/holdings/acme/stock-transit/transit-1",
            &empty,
            &[],
            None,
        )
        .await;
        let post_reply = call(
            &router,
            "POST",
            BROWSER_ACME_HOST,
            Some(&origin),
            "/api/v1/holdings/acme/stock-transit/transit-1/dispatch",
            &empty,
            &[("x-erpx-context-company", COMPANY.to_owned())],
            None,
        )
        .await;
        let unrelated_reply = call(
            &router,
            "GET",
            BROWSER_ACME_HOST,
            Some(&origin),
            "/holdings/acme/knowledge/learning/settings/learners",
            &empty,
            &[],
            None,
        )
        .await;
        runtime.close().await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            list_reply.status,
            StatusCode::UNAUTHORIZED,
            "{}",
            list_reply.json
        );
        assert_eq!(
            detail_reply.status,
            StatusCode::UNAUTHORIZED,
            "{}",
            detail_reply.json
        );
        assert_eq!(
            post_reply.status,
            StatusCode::NOT_FOUND,
            "{}",
            post_reply.json
        );
        assert_eq!(
            unrelated_reply.status,
            StatusCode::NOT_FOUND,
            "{}",
            unrelated_reply.json
        );
    })
    .await;
}

fn transit_receive_business<T>(
    result: Result<
        T,
        erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>,
    >,
) -> Result<T, BusinessError> {
    match result {
        Ok(value) => Ok(value),
        Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
            error,
        )) => Err(error),
        Err(other) => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn transit_receive_attempt(
    pool: &DatabasePool,
    actor: &str,
    expected_version: i64,
    quantity: &str,
    command_key: &str,
    now: i64,
) -> Result<TransitReceivePlan, BusinessError> {
    let actor = actor.to_owned();
    let quantity = quantity.to_owned();
    let command_key = command_key.to_owned();
    transit_receive_business(
        erpx_platform_runtime_server::public::postgres::PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(
                erpx_platform_runtime_server::public::postgres::TransactionOptions::default(),
                move |c| {
                    let actor = actor.clone();
                    let quantity = quantity.clone();
                    let command_key = command_key.clone();
                    Box::pin(async move {
                        lock_transit_sources(c).await?;
                        let source = read_transit_source(c, "company", None, "transit-1").await?;
                        let input = TransitReceiveInput {
                            expected_version,
                            expected_transfer_version: None,
                            attachment_set_ids: vec![],
                            date: "2026-09-03".into(),
                            evidence: "Two cartons counted at receiving bay".into(),
                            lines: vec![TransitReceiveLineInput {
                                line_id: "transit-line-1".into(),
                                quantity,
                                allocations: vec![],
                            }],
                        };
                        let plan = plan_receive(&source, &input, &actor, &[])?;
                        apply_transit_receive(c, "transit-1", &plan, &command_key, &actor, now)
                            .await?;
                        Ok(plan)
                    })
                },
            )
            .await,
    )
}

#[tokio::test]
async fn transit_partial_receipt_rounding_independent_receiver_final_settlement() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = p.system.holdings[0].clone();
        let now = p.system.scenario.clock.now().get();
        seed_transit(&pool, now).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        sqlx::query(
            "UPDATE inventory_transit_lines SET value_minor=1000 WHERE id='transit-line-1'",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        drop(connection);
        let denied = transit_receive_attempt(
            &pool,
            "fixture-a",
            1,
            "1.000",
            "rt400-receive-denied",
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(denied.code, "INDEPENDENT_RECEIVER_REQUIRED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let target_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-target' AND product_id='product-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target_rows, 0);
        let first = transit_receive_attempt(
            &pool,
            "fixture-b",
            1,
            "1.000",
            "rt400-receive-first",
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.lines[0].value_minor, 333);
        let target: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse-target' AND product_id='product-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target, (1000, 333));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (1000, 0, 333));
        let transit: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit, ("in_transit".into(), 2));
        let second = transit_receive_attempt(
            &pool,
            "fixture-b",
            2,
            "2.000",
            "rt400-receive-final",
            now,
        )
        .await
        .unwrap();
        assert_eq!(second.lines[0].value_minor, 667);
        let target: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse-target' AND product_id='product-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target, (3000, 1000));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (3000, 0, 1000));
        let transit: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit, ("completed".into(), 3));
    })
    .await;
}

#[tokio::test]
async fn transit_http_partial_receipt_replay_conflicts_and_final_settlement() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        let adjusted = sqlx::query(
            "UPDATE inventory_transit_lines SET quantity_milli=3000,value_minor=1000 WHERE id='transit-line-proof'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(adjusted.rows_affected(), 1);
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        assert_eq!(receipts(pool, EVIDENCE_DISPATCH_KEY).await, 1);
        assert_eq!(side_effects(pool, EVIDENCE_DISPATCH_KEY).await, (1, 1));
        assert_eq!(counts(pool, "transfer-proof").await, (1, 1, 0, 0, 0));
        assert_eq!(stock(pool, "warehouse").await, (4000, 6000));
        assert_eq!(
            transit_evidence_set_state(pool, "dispatch-set").await,
            (
                "bound".to_owned(),
                "bound".to_owned(),
                Some("inventory_transit_dispatch".to_owned()),
                Some(format!("transit-dispatch-{EVIDENCE_DISPATCH_KEY}"))
            )
        );
        let events: Vec<(String, String, i64, i64)> = sqlx::query_as(
            "SELECT kind,actor_id,quantity_milli,value_minor FROM inventory_transit_events \
             WHERE transit_id='transit-proof'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            events,
            vec![(
                "dispatch".to_owned(),
                "fixture-a".to_owned(),
                3000,
                1000
            )]
        );
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (3000, 1000));
        seed_ready_receipt_evidence(pool).await;
        let denied = r#"{
            "expectedVersion":2,"attachmentSetIds":[],
            "date":"2026-11-14","evidence":"Dispatcher cannot confirm own receipt",
            "lines":[{"lineId":"transit-line-proof","quantity":"1"}]
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                Some("branch-two"),
                "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
                "case2-receive-denied",
                denied,
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_RECEIVER_REQUIRED",
        );
        assert_eq!(receipts(pool, "case2-receive-denied").await, 0);
        assert_eq!(side_effects(pool, "case2-receive-denied").await, (0, 0));
        let first = r#"{
            "expectedVersion":2,"date":"2026-11-14",
            "evidence":"First unit physically counted at receiving bay",
            "attachmentSetIds":["receive-set"],
            "lines":[{"lineId":"transit-line-proof","quantity":"1"}]
        }"#;
        let (status, posted) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "case2-receive-first",
            first,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","version":3})
        );
        assert_eq!(
            transit_evidence_set_state(pool, "receive-set").await,
            (
                "bound".to_owned(),
                "bound".to_owned(),
                Some("inventory_transit_receipt".to_owned()),
                Some("transit-receipt-case2-receive-first".to_owned())
            )
        );
        let (status, replay) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "case2-receive-first",
            first,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay, posted);
        assert_eq!(stock(pool, "warehouse-two").await, (1000, 333));
        let remaining: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(remaining, (2000, 667));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (1000, 0, 333));
        let transit: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit, ("in_transit".to_owned(), 3));
        let changed = r#"{
            "expectedVersion":2,"date":"2026-11-14",
            "evidence":"First unit physically counted at receiving bay",
            "attachmentSetIds":["receive-set"],
            "lines":[{"lineId":"transit-line-proof","quantity":"1.5"}]
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                Some("branch-two"),
                "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
                "case2-receive-first",
                changed,
            )
            .await,
            StatusCode::CONFLICT,
            "IDEMPOTENCY_CONFLICT",
        );
        let stale = r#"{
            "expectedVersion":2,"attachmentSetIds":[],
            "date":"2026-11-14","evidence":"First unit physically counted at receiving bay",
            "lines":[{"lineId":"transit-line-proof","quantity":"1"}]
        }"#;
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                Some("branch-two"),
                "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
                "case2-receive-stale",
                stale,
            )
            .await,
            StatusCode::CONFLICT,
            "TRANSIT_SOURCE_CHANGED",
        );
        assert_eq!(receipts(pool, "case2-receive-stale").await, 0);
        assert_eq!(side_effects(pool, "case2-receive-stale").await, (0, 0));
        let final_body = r#"{
            "expectedVersion":3,"attachmentSetIds":[],
            "date":"2026-11-14","evidence":"Remaining two units physically counted at receiving bay",
            "lines":[{"lineId":"transit-line-proof","quantity":"2"}]
        }"#;
        let (status, posted) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "case2-receive-final",
            final_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","version":4})
        );
        assert_eq!(stock(pool, "warehouse-two").await, (3000, 1000));
        assert_eq!(stock(pool, "warehouse").await, (4000, 6000));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (3000, 0, 1000));
        let transit: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit, ("completed".to_owned(), 4));
        let ledger: (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(sum(quantity_milli),0)::bigint,COALESCE(sum(value_minor),0)::bigint FROM inventory_ledger WHERE source_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(ledger, (0, 0));
        let remaining_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(remaining_rows, 0);
    })
    .await;
}

async fn install_late_outbox_receive_failure(pool: &DatabasePool) {
    sqlx::raw_sql(
        r#"CREATE FUNCTION late_outbox_receive_parent() RETURNS trigger LANGUAGE plpgsql AS $fn$
BEGIN
  IF NEW.command_id = 'receive-with-proof' THEN
    RAISE EXCEPTION 'INVENTORY_RECEIVE_LATE_FAILURE';
  END IF;
  RETURN NEW;
END;
$fn$;
CREATE TRIGGER late_outbox_receive_trigger AFTER INSERT ON outbox_events
  FOR EACH ROW EXECUTE FUNCTION late_outbox_receive_parent();"#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn drop_late_outbox_receive_failure(pool: &DatabasePool) {
    sqlx::raw_sql(
        "DROP TRIGGER IF EXISTS late_outbox_receive_trigger ON outbox_events;\
         DROP FUNCTION IF EXISTS late_outbox_receive_parent();",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn transit_receive_rolls_back_late_outbox_failure_then_reuses_key() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        assert_dispatch_state(pool, "warehouse-two", Some("bound")).await;
        seed_ready_receipt_evidence(pool).await;
        install_late_outbox_receive_failure(pool).await;
        assert_dispatch_error(
            receive_with_evidence(&router, &p).await,
            StatusCode::SERVICE_UNAVAILABLE,
            "INVENTORY_TRANSIT_UNAVAILABLE",
        );
        drop_late_outbox_receive_failure(pool).await;
        assert_eq!(receipts(pool, "receive-with-proof").await, 0);
        assert_eq!(side_effects(pool, "receive-with-proof").await, (0, 0));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        let target_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target_rows, 0);
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("in_transit".to_owned(), 2));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (0, 0, 0));
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (2_000, 2_000));
        assert_eq!(
            transit_evidence_set_state(pool, "receive-set").await,
            ("draft".to_owned(), "draft".to_owned(), None, None)
        );
        let receipt_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_transit_events WHERE transit_id='transit-proof' AND kind='receipt'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt_events, 0);
        let (status, posted) = receive_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{posted}");
        assert_eq!(
            posted["data"],
            serde_json::json!({"id":"transit-proof","version":3})
        );
        let (status, replay) = receive_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay, posted);
        assert_eq!(stock(pool, "warehouse-two").await, (2_000, 2_000));
        assert_eq!(
            transit_evidence_set_state(pool, "receive-set").await,
            (
                "bound".to_owned(),
                "bound".to_owned(),
                Some("inventory_transit_receipt".to_owned()),
                Some("transit-receipt-receive-with-proof".to_owned())
            )
        );
        let receipt_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_transit_events WHERE transit_id='transit-proof' AND kind='receipt'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt_events, 1);
    })
    .await;
}

#[tokio::test]
async fn transit_lifecycle_approve_dispatch_partial_final_stock_effects() {
    review::account::with_system(|system| async move {
        use erpx_platform_composition::{
            inventory_transit_commands::InventoryTransitCommand,
            inventory_transit_http::{InventoryTransitHttpTarget, inventory_transit_http_router},
        };
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        seed_sources(pool, p.system.scenario.clock.now().get()).await;
        sqlx::query("INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Primary','THB','fixture-a',0,0) ON CONFLICT (id) DO NOTHING")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('cash','company','chart','100','Cash','asset',0,0) ON CONFLICT (id) DO NOTHING")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart','THB','cash','cash','cash','cash','cash','cash','cash','cash','cash')")
            .execute(pool.raw())
            .await
            .unwrap();
        let transfer_router = inventory_transfer_http_router(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            vec![InventoryTransferHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                command: Arc::new(InventoryTransferCommand {
                    authorizer: p.authorizer.clone(),
                    holding: HoldingId::new("h001").unwrap(),
                    company: CompanyId::new("company").unwrap(),
                    catalogue: Arc::new(current_package_catalogue().unwrap()),
                    clock: p.system.scenario.clock.clone(),
                }),
            }],
            false,
        )
        .unwrap();
        let create_body = r#"{"sourceWarehouseId":"warehouse","targetWarehouseId":"warehouse-two","transferDate":"2026-11-13","deliveryMode":"transit","arrivalDueDate":"2026-11-15","reason":"Replenishment with separate transport custody","lines":[{"productId":"untracked","quantity":"3"}]}"#;
        let (status, created) = post(
            &transfer_router,
            &p,
            "fixture-a",
            None,
            "/api/v1/holdings/acme/stock-transfers",
            "lifecycle-transfer-create",
            create_body,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "transit transfer creation: {created}");
        let transfer_id = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["data"], serde_json::json!({"id": transfer_id, "status": "draft", "version": 1}));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        let (status, submitted) = post(
            &transfer_router,
            &p,
            "fixture-a",
            None,
            &format!("/api/v1/holdings/acme/stock-transfers/{transfer_id}/submit"),
            "lifecycle-transfer-submit",
            r#"{"expectedVersion":1}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "transit transfer submit: {submitted}");
        assert_eq!(submitted["data"], serde_json::json!({"id": transfer_id, "status": "submitted", "version": 2}));
        let (status, approved) = post(
            &transfer_router,
            &p,
            "fixture-b",
            Some("branch-two"),
            &format!("/api/v1/holdings/acme/stock-transfers/{transfer_id}/post"),
            "lifecycle-transfer-post",
            r#"{"expectedVersion":2,"reason":"Independent receipt review"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "transit transfer approval: {approved}");
        assert_eq!(approved["data"], serde_json::json!({"id": transfer_id, "status": "posted", "version": 3}));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        let target_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target_rows, 0);
        let transit_id: String = sqlx::query_scalar(
            "SELECT id FROM inventory_transit WHERE transfer_id=$1",
        )
        .bind(&transfer_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_id, format!("transit-{transfer_id}"));
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("awaiting_dispatch".to_owned(), 1));
        let line_id: String = sqlx::query_scalar(
            "SELECT id FROM inventory_transit_lines WHERE transit_id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        publish_dispatch_role(pool, 2, true).await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) VALUES('lifecycle-dispatch-set','company','branch','stock_transfer','{transfer_id}','action','dispatch','dispatch_evidence',3,1,'internal','[]',1,1,'draft','fixture-a',0,0);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,company_id) VALUES('lifecycle-dispatch-upload','holding','company','dispatch_evidence','proof.png','image/png',10,'lifecycle-dispatch-staging','ready','fixture-a',4102444800000,0,0,'company');\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES('lifecycle-dispatch-file','lifecycle-dispatch-upload','holding','company','dispatch_evidence','lifecycle-dispatch-original',1,'proof.png','image/png',10,repeat('a',64),'fixture-a',0,'company','image/png','available',1,1);\
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('lifecycle-dispatch-link','lifecycle-dispatch-set','lifecycle-dispatch-file','draft','fixture-a',0,4102444800000);"
        )))
        .execute(pool.raw())
        .await
        .unwrap();
        let router = inventory_transit_http_router(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            vec![InventoryTransitHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                command: Arc::new(InventoryTransitCommand {
                    authorizer: p.authorizer.clone(),
                    holding: HoldingId::new("h001").unwrap(),
                    company: CompanyId::new("company").unwrap(),
                    catalogue: Arc::new(current_package_catalogue().unwrap()),
                    clock: p.system.scenario.clock.clone(),
                }),
            }],
        )
        .unwrap();
        let dispatch_body = serde_json::json!({
            "expectedVersion": 1,
            "expectedTransferVersion": 3,
            "attachmentSetIds": ["lifecycle-dispatch-set"],
            "date": "2026-11-13",
            "trackingReference": "SIM-LIFECYCLE",
            "evidence": "Carrier collected all three units with sealed packaging"
        })
        .to_string();
        let (status, dispatched) = post(
            &router,
            &p,
            "fixture-a",
            Some("branch"),
            &format!("/api/v1/holdings/acme/stock-transit/{transit_id}/dispatch"),
            "lifecycle-dispatch",
            &dispatch_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "lifecycle dispatch: {dispatched}");
        assert_eq!(dispatched["data"], serde_json::json!({"id": transit_id, "status": "in_transit", "version": 2}));
        assert_eq!(receipts(pool, "lifecycle-dispatch").await, 1);
        assert_eq!(side_effects(pool, "lifecycle-dispatch").await, (1, 1));
        assert_eq!(stock(pool, "warehouse").await, (4_000, 4_000));
        let target_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target_rows, 0);
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (3_000, 3_000));
        assert_eq!(
            transit_evidence_set_state(pool, "lifecycle-dispatch-set").await,
            (
                "bound".to_owned(),
                "bound".to_owned(),
                Some("inventory_transit_dispatch".to_owned()),
                Some("transit-dispatch-lifecycle-dispatch".to_owned())
            )
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) VALUES('lifecycle-receive-set','company','branch-two','inventory_transit','{transit_id}','event','receive:{line_id}','receipt_evidence',2,1,'internal','[]',1,1,'draft','fixture-b',0,0);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,company_id) VALUES('lifecycle-receive-upload','holding','company','receipt_evidence','proof.png','image/png',10,'lifecycle-receive-staging','ready','fixture-b',4102444800000,0,0,'company');\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES('lifecycle-receive-file','lifecycle-receive-upload','holding','company','receipt_evidence','lifecycle-receive-original',1,'proof.png','image/png',10,repeat('b',64),'fixture-b',0,'company','image/png','available',1,1);\
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('lifecycle-receive-link','lifecycle-receive-set','lifecycle-receive-file','draft','fixture-b',0,4102444800000);"
        )))
        .execute(pool.raw())
        .await
        .unwrap();
        let receive_path = format!("/api/v1/holdings/acme/stock-transit/{transit_id}/receive");
        let first = serde_json::json!({
            "expectedVersion": 2,
            "date": "2026-11-14",
            "evidence": "First unit physically counted at receiving bay",
            "attachmentSetIds": ["lifecycle-receive-set"],
            "lines": [{"lineId": line_id, "quantity": "1"}]
        })
        .to_string();
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            &receive_path,
            "lifecycle-receive-first",
            &first,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "lifecycle partial receive: {received}");
        assert_eq!(received["data"], serde_json::json!({"id": transit_id, "version": 3}));
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(stock(pool, "warehouse").await, (4_000, 4_000));
        let remaining: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(remaining, (2_000, 2_000));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id=$1",
        )
        .bind(&line_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (1_000, 0, 1_000));
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("in_transit".to_owned(), 3));
        let (status, replay) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            &receive_path,
            "lifecycle-receive-first",
            &first,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "lifecycle partial replay: {replay}");
        assert_eq!(replay, received);
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(
            transit_evidence_set_state(pool, "lifecycle-receive-set").await,
            (
                "bound".to_owned(),
                "bound".to_owned(),
                Some("inventory_transit_receipt".to_owned()),
                Some("transit-receipt-lifecycle-receive-first".to_owned())
            )
        );
        let final_body = serde_json::json!({
            "expectedVersion": 3,
            "date": "2026-11-14",
            "evidence": "Remaining two units physically counted at receiving bay",
            "attachmentSetIds": [],
            "lines": [{"lineId": line_id, "quantity": "2"}]
        })
        .to_string();
        let (status, completed) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            &receive_path,
            "lifecycle-receive-final",
            &final_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "lifecycle final receive: {completed}");
        assert_eq!(completed["data"], serde_json::json!({"id": transit_id, "version": 4}));
        assert_eq!(stock(pool, "warehouse-two").await, (3_000, 3_000));
        assert_eq!(stock(pool, "warehouse").await, (4_000, 4_000));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id=$1",
        )
        .bind(&line_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (3_000, 0, 3_000));
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("completed".to_owned(), 4));
        let remaining_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_in_transit WHERE transit_id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(remaining_rows, 0);
        let ledger: (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(sum(quantity_milli),0)::bigint,COALESCE(sum(value_minor),0)::bigint FROM inventory_ledger WHERE source_id=$1",
        )
        .bind(&transit_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(ledger, (0, 0));
    })
    .await;
}

async fn set_supply_grants_draining(pool: &DatabasePool) {
    sqlx::raw_sql(
        "UPDATE company_package_grants SET state='draining',version=version+1,updated_at=0 WHERE company_id='company' AND package_id IN ('supply','supply-advanced');\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'draining-'||package_id,company_id,package_id,'fixture-a','fixture-draining',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id IN ('supply','supply-advanced');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn supply_obligation_pending(pool: &DatabasePool, now: i64, kind: &str, id: &str) -> bool {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    erpx_inventory_server::public::supply_package_obligations::lock_supply_inventory_package_sources(
        &mut *tx,
    )
    .await
    .unwrap();
    let report =
        erpx_inventory_server::public::supply_package_obligations::read_supply_inventory_package_obligations(
            &mut *tx, "company", "supply", 1, "inventory", now,
        )
        .await
        .unwrap();
    report
        .facts
        .iter()
        .any(|fact| fact.kind == kind && fact.id == id && fact.pending)
}

#[tokio::test]
async fn supply_required_blocks_new_work_and_draining_retains_history_and_settlement() {
    review::account::with_system(|system| async move {
        use erpx_platform_composition::inventory_owner_commands_http::{
            InventoryTransferHttpTarget, inventory_transfer_http_router,
        };
        use erpx_platform_composition::inventory_transfer_commands::InventoryTransferCommand;
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        seed_sources(pool, now).await;
        sqlx::query("INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Primary','THB','fixture-a',0,0) ON CONFLICT (id) DO NOTHING")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('cash','company','chart','100','Cash','asset',0,0) ON CONFLICT (id) DO NOTHING")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart','THB','cash','cash','cash','cash','cash','cash','cash','cash','cash')")
            .execute(pool.raw())
            .await
            .unwrap();
        let transfer_router = inventory_transfer_http_router(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            vec![InventoryTransferHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                command: Arc::new(InventoryTransferCommand {
                    authorizer: p.authorizer.clone(),
                    holding: HoldingId::new("h001").unwrap(),
                    company: CompanyId::new("company").unwrap(),
                    catalogue: Arc::new(current_package_catalogue().unwrap()),
                    clock: p.system.scenario.clock.clone(),
                }),
            }],
            false,
        )
        .unwrap();
        let create_body = r#"{"sourceWarehouseId":"warehouse","targetWarehouseId":"warehouse-two","transferDate":"2026-11-13","reason":"Supply gating settlement","lines":[{"productId":"untracked","quantity":"3"}]}"#;
        sqlx::raw_sql(
            "ALTER TABLE company_package_grants DISABLE TRIGGER company_package_revision_changed;\
             ALTER TABLE company_package_grant_events DISABLE TRIGGER company_package_grant_events_immutable;\
             ALTER TABLE company_package_history_rights DISABLE TRIGGER company_package_history_rights_immutable;\
             DELETE FROM company_package_history_rights WHERE company_id='company' AND package_id IN ('supply','supply-advanced');\
             DELETE FROM company_package_grant_events WHERE company_id='company' AND package_id IN ('supply','supply-advanced');\
             DELETE FROM company_package_grants WHERE company_id='company' AND package_id IN ('supply','supply-advanced');\
             ALTER TABLE company_package_grants ENABLE TRIGGER company_package_revision_changed;\
             ALTER TABLE company_package_grant_events ENABLE TRIGGER company_package_grant_events_immutable;\
             ALTER TABLE company_package_history_rights ENABLE TRIGGER company_package_history_rights_immutable;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_dispatch_error(
            post(
                &transfer_router,
                &p,
                "fixture-a",
                None,
                "/api/v1/holdings/acme/stock-transfers",
                "supply-create-denied",
                create_body,
            )
            .await,
            StatusCode::FORBIDDEN,
            "PACKAGE_REQUIRED",
        );
        assert_eq!(receipts(pool, "supply-create-denied").await, 0);
        let transfer_rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM inventory_transfers WHERE company_id='company'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(transfer_rows, 0);
        let mut reseed = pool.raw().begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','supply',1,'active',0,$1,1,'Fixture purchase','Fixture evidence',$2),('company','supply-advanced',1,'active',0,$1,1,'Fixture purchase','Fixture evidence',$2)")
            .bind(now + 3_600_000)
            .bind(now)
            .execute(&mut *reseed)
            .await
            .unwrap();
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'grant-'||package_id,'company',package_id,'fixture-a','fixture-hash',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id IN ('supply','supply-advanced')")
            .bind(now)
            .execute(&mut *reseed)
            .await
            .unwrap();
        reseed.commit().await.unwrap();
        let (status, created_first) = post(
            &transfer_router,
            &p,
            "fixture-a",
            None,
            "/api/v1/holdings/acme/stock-transfers",
            "supply-create-first",
            create_body,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "first create: {created_first}");
        let first_id = created_first["data"]["id"].as_str().unwrap().to_owned();
        let (status, created_second) = post(
            &transfer_router,
            &p,
            "fixture-a",
            None,
            "/api/v1/holdings/acme/stock-transfers",
            "supply-create-second",
            create_body,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "second create: {created_second}");
        let second_id = created_second["data"]["id"].as_str().unwrap().to_owned();
        let (status, submitted) = post(
            &transfer_router,
            &p,
            "fixture-a",
            None,
            &format!("/api/v1/holdings/acme/stock-transfers/{second_id}/submit"),
            "supply-submit-second",
            r#"{"expectedVersion":1}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "second submit: {submitted}");
        assert_eq!(submitted["data"], serde_json::json!({"id": second_id, "status": "submitted", "version": 2}));
        set_supply_grants_draining(pool).await;
        let (status, replay) = post(
            &transfer_router,
            &p,
            "fixture-a",
            None,
            "/api/v1/holdings/acme/stock-transfers",
            "supply-create-first",
            create_body,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "draining replay: {replay}");
        assert_eq!(replay, created_first);
        assert_dispatch_error(
            post(
                &transfer_router,
                &p,
                "fixture-a",
                None,
                "/api/v1/holdings/acme/stock-transfers",
                "supply-create-draining",
                create_body,
            )
            .await,
            StatusCode::FORBIDDEN,
            "PACKAGE_DRAINING",
        );
        assert_eq!(receipts(pool, "supply-create-draining").await, 0);
        assert_dispatch_error(
            post(
                &transfer_router,
                &p,
                "fixture-a",
                None,
                &format!("/api/v1/holdings/acme/stock-transfers/{first_id}/submit"),
                "supply-submit-draining",
                r#"{"expectedVersion":1}"#,
            )
            .await,
            StatusCode::FORBIDDEN,
            "PACKAGE_DRAINING",
        );
        assert_eq!(receipts(pool, "supply-submit-draining").await, 0);
        let first_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transfers WHERE id=$1",
        )
        .bind(&first_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(first_state, ("draft".to_owned(), 1));
        let (status, posted) = post(
            &transfer_router,
            &p,
            "fixture-b",
            Some("branch-two"),
            &format!("/api/v1/holdings/acme/stock-transfers/{second_id}/post"),
            "supply-post-second",
            r#"{"expectedVersion":2,"reason":"Complete the retained direct movement"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining post: {posted}");
        assert_eq!(posted["data"], serde_json::json!({"id": second_id, "status": "posted", "version": 3}));
        assert_eq!(stock(pool, "warehouse").await, (4_000, 4_000));
        assert_eq!(stock(pool, "warehouse-two").await, (3_000, 3_000));
    })
    .await;
}

#[tokio::test]
async fn supply_draining_blocks_first_dispatch_but_permits_unshipped_cancel() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        set_supply_grants_draining(pool).await;
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::FORBIDDEN,
            "PACKAGE_DRAINING",
        );
        assert_eq!(receipts(pool, EVIDENCE_DISPATCH_KEY).await, 0);
        assert_eq!(side_effects(pool, EVIDENCE_DISPATCH_KEY).await, (0, 0));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let (status, cancelled) = post(
            &router,
            &p,
            "fixture-a",
            Some("branch"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/cancel",
            "supply-cancel-unshipped",
            r#"{"expectedVersion":1,"reason":"Cancel the retained unshipped transport during draining"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining cancel: {cancelled}");
        let (status, replay) = post(
            &router,
            &p,
            "fixture-a",
            Some("branch"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/cancel",
            "supply-cancel-unshipped",
            r#"{"expectedVersion":1,"reason":"Cancel the retained unshipped transport during draining"}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "cancel replay: {replay}");
        assert_eq!(replay, cancelled);
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("cancelled".to_owned(), 2));
        assert_eq!(stock(pool, "warehouse").await, (7_000, 7_000));
        assert!(!supply_obligation_pending(pool, now, "transit", "transit-proof").await);
    })
    .await;
}

#[tokio::test]
async fn supply_obligations_pending_until_completion_and_forged_cancel_label_stays_pending() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert!(supply_obligation_pending(pool, now, "transit", "transit-proof").await);
        assert!(supply_obligation_pending(pool, now, "transfer", "transfer-proof").await);
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        seed_ready_receipt_evidence(pool).await;
        let (status, partial) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "supply-obligation-partial",
            r#"{"expectedVersion":2,"date":"2026-11-14","evidence":"First unit physically counted at receiving bay","attachmentSetIds":["receive-set"],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "partial receive: {partial}");
        assert!(supply_obligation_pending(pool, now, "transit", "transit-proof").await);
        sqlx::query(
            "UPDATE inventory_transfers SET status='cancelled',version=version+1 WHERE id='transfer-proof'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert!(supply_obligation_pending(pool, now, "transfer", "transfer-proof").await);
        let (status, completed) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "supply-obligation-final",
            r#"{"expectedVersion":3,"date":"2026-11-14","evidence":"Remaining unit physically counted at receiving bay","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "final receive: {completed}");
        assert!(!supply_obligation_pending(pool, now, "transit", "transit-proof").await);
        assert!(supply_obligation_pending(pool, now, "transfer", "transfer-proof").await);
        assert_eq!(stock(pool, "warehouse-two").await, (2_000, 2_000));
    })
    .await;
}

#[tokio::test]
async fn supply_draining_settles_partial_receipt_and_loss_request_with_independence_denials() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        sqlx::query("INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Primary','THB','fixture-a',0,0) ON CONFLICT (id) DO NOTHING")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('cash','company','chart','100','Cash','asset',0,0),('expense','company','chart','600','Transit loss expense','expense',0,0) ON CONFLICT (id) DO NOTHING")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart','THB','cash','cash','cash','cash','cash','cash','cash','cash','cash')")
            .execute(pool.raw())
            .await
            .unwrap();
        publish_dispatch_role(pool, 2, true).await;
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_transfer_operator',3,'[\"inventory.prepare\",\"module.inventory.read\",\"inventory.read\",\"finance.approve\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0)")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_transfer_operator'")
            .execute(pool.raw())
            .await
            .unwrap();
        add_ready_dispatch_file(pool).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        set_supply_grants_draining(pool).await;
        let (status, replay) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "draining dispatch replay: {replay}");
        assert_eq!(replay, dispatched);
        seed_ready_receipt_evidence(pool).await;
        let (status, partial) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "supply-loss-partial",
            r#"{"expectedVersion":2,"date":"2026-11-14","evidence":"First unit physically counted during retained settlement","attachmentSetIds":["receive-set"],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining partial receive: {partial}");
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        sqlx::raw_sql(
            "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) VALUES('supply-loss-set','company','branch-two','inventory_transit','transit-proof','event','loss:transit-line-proof','loss_evidence',3,1,'internal','[]',1,1,'draft','fixture-b',0,0);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,company_id) VALUES('supply-loss-upload','holding','company','loss_evidence','proof.png','image/png',10,'supply-loss-set-staging','ready','fixture-b',4102444800000,0,0,'company');\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES('supply-loss-file','supply-loss-upload','holding','company','loss_evidence','supply-loss-set-original',1,'proof.png','image/png',10,repeat('e',64),'fixture-b',0,'company','image/png','available',1,1);\
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('supply-loss-link','supply-loss-set','supply-loss-file','draft','fixture-a',0,4102444800000);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "supply-loss-request",
            r#"{"expectedVersion":3,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Carrier confirms one original unit is missing","attachmentSetIds":["supply-loss-set"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "supply-decide-dispatcher",
                &serde_json::json!({
                    "expectedVersion": 4,
                    "date": "2026-11-14",
                    "proposalId": proposal_id,
                    "decision": "approve",
                    "periodId": "period-transfer",
                    "expenseAccountId": "expense",
                    "evidence": "Dispatcher must not approve the retained loss"
                })
                .to_string(),
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_FINANCE_REQUIRED",
        );
        assert_eq!(receipts(pool, "supply-decide-dispatcher").await, 0);
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "supply-decide-requester",
                &serde_json::json!({
                    "expectedVersion": 4,
                    "date": "2026-11-14",
                    "proposalId": proposal_id.as_str(),
                    "decision": "approve",
                    "periodId": "period-transfer",
                    "expenseAccountId": "expense",
                    "evidence": "Requesting receiver must not approve the retained loss"
                })
                .to_string(),
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_FINANCE_REQUIRED",
        );
        assert_eq!(receipts(pool, "supply-decide-requester").await, 0);
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("in_transit".to_owned(), 4));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (1_000, 1_000));
        assert!(supply_obligation_pending(pool, now, "transit", "transit-proof").await);
        let grants: Vec<String> = sqlx::query_scalar(
            "SELECT state FROM company_package_grants WHERE company_id='company' AND package_id='supply'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(grants, vec!["draining".to_owned()]);
    })
    .await;
}

async fn seed_loss_finance(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart-1','company','Transit chart','THB','fixture-a',0,0) ON CONFLICT (id) DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('account-1','company','chart-1','140','Inventory in transit','asset',0,0),('expense','company','chart-1','640','Transit loss expense','expense',0,0) ON CONFLICT (id) DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn publish_finance_approve_role(pool: &DatabasePool) {
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_transfer_operator',3,'[\"inventory.prepare\",\"module.inventory.read\",\"inventory.read\",\"finance.approve\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0)")
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_transfer_operator'")
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn seed_third_finance_actor(p: &review::Prepared) -> String {
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::query(
        "INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES('fixture-c','fixture-c','c@example.test',1,$1,$1) ON CONFLICT(id) DO NOTHING",
    )
    .bind(now)
    .execute(p.system.control.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") SELECT 'fixture-c','fixture-c','credential','local:credential','fixture-c',password,$1,$1 FROM account WHERE id='fixture-a' ON CONFLICT(id) DO NOTHING",
    )
    .bind(now)
    .execute(p.system.control.raw())
    .await
    .unwrap();
    let central = review::account::login(&p.system, "c@example.test", None).await;
    let third = review::account::child(&p.system, &central, review::account::ACME).await;
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('finance-fixture-c','fixture-c','custom_transfer_operator','[\"inventory\"]','company',$1,$2,3,'holding')",
    )
    .bind(now - 1000)
    .bind(expires)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-c','company','finance-fixture-c',3,7,$2,$3)",
    )
    .bind(&third.result.session_id)
    .bind(expires)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    third.token.expose().to_owned()
}

async fn post_token(
    router: &Router,
    token: &str,
    assignment: &str,
    branch: Option<&str>,
    path: &str,
    key: &str,
    body: &str,
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", format!("__Host-erpx-product={token}"))
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", assignment)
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

async fn seed_loss_evidence_set(
    pool: &DatabasePool,
    set_id: &str,
    upload_id: &str,
    file_id: &str,
    link_id: &str,
    expected_version: i64,
) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) VALUES('{set_id}','company','branch-two','inventory_transit','transit-proof','event','loss:transit-line-proof','loss_evidence',{expected_version},1,'internal','[]',1,1,'draft','fixture-b',0,0);\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,company_id) VALUES('{upload_id}','holding','company','loss_evidence','proof.png','image/png',10,'{set_id}-staging','ready','fixture-b',4102444800000,0,0,'company');\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES('{file_id}','{upload_id}','holding','company','loss_evidence','{set_id}-original',1,'proof.png','image/png',10,repeat('e',64),'fixture-b',0,'company','image/png','available',1,1);\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('{link_id}','{set_id}','{file_id}','draft','fixture-b',0,4102444800000);"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn loss_journal_count(pool: &DatabasePool, proposal_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM finance_journals WHERE source_type='inventory_transit_loss' AND source_id=$1 AND company_id='company'",
    )
    .bind(proposal_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn loss_journal_lines(pool: &DatabasePool, journal_id: &str) -> Vec<(String, i64, i64)> {
    sqlx::query_as(
        "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY debit_minor DESC,account_id",
    )
    .bind(journal_id)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn loss_fixture_router(p: &review::Prepared) -> Router {
    let pool = &p.system.holdings[0];
    let router = dispatch_evidence_router(p, "warehouse-two").await;
    seed_loss_finance(pool).await;
    publish_dispatch_role(pool, 2, true).await;
    publish_finance_approve_role(pool).await;
    add_ready_dispatch_file(pool).await;
    router
}

#[tokio::test]
async fn transit_loss_reserve_reject_then_independent_approve_posts_balanced_gl() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        seed_loss_evidence_set(pool, "gl-loss-set-1", "gl-loss-upload-1", "gl-loss-file-1", "gl-loss-link-1", 2).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "gl-loss-first",
            r#"{"expectedVersion":2,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Carrier incident report reserves one missing unit","attachmentSetIds":["gl-loss-set-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request reserves: {loss}");
        let proposal_1 = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let (status, reserved) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "gl-loss-reserved-receive",
            r#"{"expectedVersion":3,"date":"2026-11-14","evidence":"Cannot receive quantity reserved by discrepancy","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"2"}]}"#,
        )
        .await;
        assert_ne!(status, StatusCode::OK, "reserved receive must fail: {reserved}");
        assert_eq!(reserved["error"]["code"], "TRANSIT_QUANTITY_EXCEEDED");
        assert_eq!(receipts(pool, "gl-loss-reserved-receive").await, 0);
        let (status, rejected) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "gl-loss-reject",
            &serde_json::json!({
                "expectedVersion": 3,
                "date": "2026-11-14",
                "proposalId": proposal_1,
                "decision": "reject",
                "evidence": "Carrier found the carton on recheck"
            })
            .to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "independent reject: {rejected}");
        assert_eq!(rejected["data"]["version"], 4);
        assert_eq!(loss_journal_count(pool, &proposal_1).await, 0);
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (2_000, 2_000));
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "gl-loss-receive-one",
            r#"{"expectedVersion":4,"date":"2026-11-14","evidence":"One unit physically counted after rejected discrepancy","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "receive after reject: {received}");
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        seed_loss_evidence_set(pool, "gl-loss-set-2", "gl-loss-upload-2", "gl-loss-file-2", "gl-loss-link-2", 5).await;
        let (status, loss2) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "gl-loss-second",
            r#"{"expectedVersion":5,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Carrier signed loss report for the remaining unit","attachmentSetIds":["gl-loss-set-2"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "second loss request: {loss2}");
        let proposal_2 = loss2["data"]["proposalId"].as_str().unwrap().to_owned();
        let approve_body = |proposal_id: &str| {
            serde_json::json!({
                "expectedVersion": 6,
                "date": "2026-11-14",
                "proposalId": proposal_id,
                "decision": "approve",
                "periodId": "period-transfer",
                "expenseAccountId": "expense",
                "evidence": "Independent Finance verified carrier loss and cost basis"
            })
            .to_string()
        };
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "gl-loss-approve-dispatcher",
                &approve_body(&proposal_2),
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_FINANCE_REQUIRED",
        );
        assert_eq!(receipts(pool, "gl-loss-approve-dispatcher").await, 0);
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "gl-loss-approve-requester",
                &approve_body(&proposal_2),
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_FINANCE_REQUIRED",
        );
        assert_eq!(receipts(pool, "gl-loss-approve-requester").await, 0);
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "gl-loss-approve",
            &approve_body(&proposal_2),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "independent approve posts GL: {approved}");
        let journal_id = approved["data"]["journalId"].as_str().unwrap().to_owned();
        assert_eq!(approved["data"]["version"], 7);
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("completed".to_owned(), 7));
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        let in_transit_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit_rows, 0);
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (1_000, 1_000, 2_000));
        let journal: (String, String, String, String, String) = sqlx::query_as(
            "SELECT source_type,source_id,status,chart_id,period_id FROM finance_journals WHERE id=$1",
        )
        .bind(&journal_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            journal,
            (
                "inventory_transit_loss".to_owned(),
                proposal_2.clone(),
                "posted".to_owned(),
                "chart-1".to_owned(),
                "period-transfer".to_owned()
            )
        );
        assert_eq!(
            loss_journal_lines(pool, &journal_id).await,
            vec![
                ("expense".to_owned(), 1_000, 0),
                ("account-1".to_owned(), 0, 1_000)
            ]
        );
        let (status, replay) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "gl-loss-approve",
            &approve_body(&proposal_2),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "approve replay: {replay}");
        assert_eq!(replay, approved);
        assert_eq!(loss_journal_count(pool, &proposal_2).await, 1);
    })
    .await;
}

async fn install_late_outbox_loss_failure(pool: &DatabasePool) {
    sqlx::raw_sql(
        r#"CREATE FUNCTION late_outbox_loss_parent() RETURNS trigger LANGUAGE plpgsql AS $fn$
BEGIN
  IF NEW.command_id = 'gl10-loss-approve' THEN
    RAISE EXCEPTION 'INVENTORY_LOSS_LATE_FAILURE';
  END IF;
  RETURN NEW;
END;
$fn$;
CREATE TRIGGER late_outbox_loss_trigger AFTER INSERT ON outbox_events
  FOR EACH ROW EXECUTE FUNCTION late_outbox_loss_parent();"#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn drop_late_outbox_loss_failure(pool: &DatabasePool) {
    sqlx::raw_sql(
        "DROP TRIGGER IF EXISTS late_outbox_loss_trigger ON outbox_events;\
         DROP FUNCTION IF EXISTS late_outbox_loss_parent();",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn transit_loss_approve_rolls_back_on_late_outbox_failure_then_retries_and_replays() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        seed_loss_evidence_set(pool, "gl10-loss-set", "gl10-loss-upload", "gl10-loss-file", "gl10-loss-link", 2).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "gl10-loss-request",
            r#"{"expectedVersion":2,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"2","evidence":"Carrier confirms both units missing with independent evidence","attachmentSetIds":["gl10-loss-set"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let approve_body = serde_json::json!({
            "expectedVersion": 3,
            "date": "2026-11-14",
            "proposalId": proposal_id,
            "decision": "approve",
            "periodId": "period-transfer",
            "expenseAccountId": "expense",
            "evidence": "Independent Finance authorizes the reviewed loss and cost basis"
        })
        .to_string();
        install_late_outbox_loss_failure(pool).await;
        assert_dispatch_error(
            post_token(
                &router,
                &third_token,
                "finance-fixture-c",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "gl10-loss-approve",
                &approve_body,
            )
            .await,
            StatusCode::SERVICE_UNAVAILABLE,
            "INVENTORY_TRANSIT_UNAVAILABLE",
        );
        drop_late_outbox_loss_failure(pool).await;
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("in_transit".to_owned(), 3));
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (2_000, 2_000));
        assert_eq!(loss_journal_count(pool, &proposal_id).await, 0);
        let decision_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_transit_events WHERE transit_id='transit-proof' AND kind IN ('loss_approved','loss_rejected')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(decision_events, 0);
        assert_eq!(receipts(pool, "gl10-loss-approve").await, 0);
        assert_eq!(side_effects(pool, "gl10-loss-approve").await, (0, 0));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (0, 0, 0));
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "gl10-loss-approve",
            &approve_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "retry after rollback: {approved}");
        let journal_id = approved["data"]["journalId"].as_str().unwrap().to_owned();
        assert_eq!(approved["data"]["version"], 4);
        assert_eq!(
            loss_journal_lines(pool, &journal_id).await,
            vec![
                ("expense".to_owned(), 2_000, 0),
                ("account-1".to_owned(), 0, 2_000)
            ]
        );
        let decision_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_transit_events WHERE transit_id='transit-proof' AND kind='loss_approved'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(decision_events, 1);
        let (status, replay) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "gl10-loss-approve",
            &approve_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "approve replay: {replay}");
        assert_eq!(replay, approved);
        assert_eq!(loss_journal_count(pool, &proposal_id).await, 1);
    })
    .await;
}

#[tokio::test]
async fn supply_draining_partial_receipt_and_independent_loss_approve_posts_gl() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        set_supply_grants_draining(pool).await;
        let (status, replay) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "draining dispatch replay: {replay}");
        assert_eq!(replay, dispatched);
        seed_ready_receipt_evidence(pool).await;
        let (status, partial) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "gl13-receive-partial",
            r#"{"expectedVersion":2,"date":"2026-11-14","evidence":"First unit physically counted during retained settlement","attachmentSetIds":["receive-set"],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining partial receive: {partial}");
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        seed_loss_evidence_set(pool, "gl13-loss-set", "gl13-loss-upload", "gl13-loss-file", "gl13-loss-link", 3).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "gl13-loss-request",
            r#"{"expectedVersion":3,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Carrier signed a retained one unit loss report","attachmentSetIds":["gl13-loss-set"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let approve_body = serde_json::json!({
            "expectedVersion": 4,
            "date": "2026-11-14",
            "proposalId": proposal_id,
            "decision": "approve",
            "periodId": "period-transfer",
            "expenseAccountId": "expense",
            "evidence": "Independent Finance validates original Supply valuation and loss"
        })
        .to_string();
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-a",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "gl13-approve-dispatcher",
                &approve_body,
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_FINANCE_REQUIRED",
        );
        assert_eq!(receipts(pool, "gl13-approve-dispatcher").await, 0);
        assert_dispatch_error(
            post(
                &router,
                &p,
                "fixture-b",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "gl13-approve-requester",
                &approve_body,
            )
            .await,
            StatusCode::FORBIDDEN,
            "INDEPENDENT_FINANCE_REQUIRED",
        );
        assert_eq!(receipts(pool, "gl13-approve-requester").await, 0);
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "gl13-loss-approve",
            &approve_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "draining independent approve: {approved}");
        let journal_id = approved["data"]["journalId"].as_str().unwrap().to_owned();
        assert_eq!(approved["data"]["version"], 5);
        let transit_state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(transit_state, ("completed".to_owned(), 5));
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(
            loss_journal_lines(pool, &journal_id).await,
            vec![
                ("expense".to_owned(), 1_000, 0),
                ("account-1".to_owned(), 0, 1_000)
            ]
        );
        assert!(!supply_obligation_pending(pool, now, "transit", "transit-proof").await);
        let grants: Vec<String> = sqlx::query_scalar(
            "SELECT state FROM company_package_grants WHERE company_id='company' AND package_id='supply'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(grants, vec!["draining".to_owned()]);
    })
    .await;
}

async fn residual_event_rows(pool: &DatabasePool) -> Vec<(String, String, i64, i64)> {
    sqlx::query_as(
        "SELECT id,kind,quantity_milli,value_minor FROM inventory_transit_events WHERE transit_id='transit-proof' ORDER BY created_at,id",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

async fn residual_transit_state(pool: &DatabasePool) -> (String, i64) {
    sqlx::query_as("SELECT status,version FROM inventory_transit WHERE id='transit-proof'")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn residual_target_stock_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn residual_supply_report(pool: &DatabasePool, now: i64) -> (bool, usize, String, String) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    erpx_inventory_server::public::supply_package_obligations::lock_supply_inventory_package_sources(
        &mut *tx,
    )
    .await
    .unwrap();
    let report =
        erpx_inventory_server::public::supply_package_obligations::read_supply_inventory_package_obligations(
            &mut *tx, "company", "supply", 1, "inventory", now,
        )
        .await
        .unwrap();
    let fact = report
        .facts
        .iter()
        .find(|fact| fact.kind == "transit" && fact.id == "transit-proof")
        .unwrap();
    (
        fact.pending,
        report.outstanding,
        report.revision.clone(),
        fact.fact_json.clone(),
    )
}

#[tokio::test]
async fn transit_loss_approve_denied_in_closed_period_then_reject_and_revoked_receiver_denied() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        seed_loss_evidence_set(pool, "res-loss-set-1", "res-loss-upload-1", "res-loss-file-1", "res-loss-link-1", 2).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "res-loss-request",
            r#"{"expectedVersion":2,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"2","evidence":"Carrier reports all cartons missing in transport","attachmentSetIds":["res-loss-set-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request reserves: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        sqlx::query("UPDATE finance_periods SET state='closed' WHERE id='period-transfer'")
            .execute(pool.raw())
            .await
            .unwrap();
        let approve_body = serde_json::json!({
            "expectedVersion": 3,
            "date": "2026-11-14",
            "proposalId": proposal_id,
            "decision": "approve",
            "periodId": "period-transfer",
            "expenseAccountId": "expense",
            "evidence": "Cannot expense loss into a closed accounting period"
        })
        .to_string();
        assert_dispatch_error(
            post_token(
                &router,
                &third_token,
                "finance-fixture-c",
                None,
                "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
                "res-loss-approve-closed",
                &approve_body,
            )
            .await,
            StatusCode::CONFLICT,
            "PERIOD_CLOSED",
        );
        assert_eq!(loss_journal_count(pool, &proposal_id).await, 0);
        assert_eq!(receipts(pool, "res-loss-approve-closed").await, 0);
        assert_eq!(
            residual_transit_state(pool).await,
            ("in_transit".to_owned(), 3)
        );
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (2_000, 2_000));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT received_milli,lost_milli,settled_value_minor FROM inventory_transit_lines WHERE id='transit-line-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(line, (0, 0, 0));
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_transit_events WHERE transit_id='transit-proof' AND kind='loss_requested'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(pending, 1);
        let (status, rejected) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "res-loss-reject-closed",
            &serde_json::json!({
                "expectedVersion": 3,
                "date": "2026-11-14",
                "proposalId": proposal_id,
                "decision": "reject",
                "evidence": "Carrier located goods; confirm receiving instead"
            })
            .to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "reject after closed denial: {rejected}");
        assert_eq!(rejected["data"]["version"], 4);
        assert_eq!(loss_journal_count(pool, &proposal_id).await, 0);
        sqlx::query("UPDATE finance_periods SET state='open' WHERE id='period-transfer'")
            .execute(pool.raw())
            .await
            .unwrap();
        let revoked = sqlx::query(
            "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='finance-fixture-b'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(revoked.rows_affected(), 1);
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "res-receive-revoked",
            r#"{"expectedVersion":4,"date":"2026-11-14","evidence":"Attempt by revoked receiving operator","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"2"}]}"#,
        )
        .await;
        assert_ne!(status, StatusCode::OK, "revoked receive must fail: {received}");
        assert_eq!(receipts(pool, "res-receive-revoked").await, 0);
        assert_eq!(residual_target_stock_count(pool).await, 0);
        assert_eq!(
            residual_transit_state(pool).await,
            ("in_transit".to_owned(), 4)
        );
        let in_transit: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit, (2_000, 2_000));
    })
    .await;
}

#[tokio::test]
async fn transit_loss_journal_and_events_immutable_after_later_operations() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        seed_loss_evidence_set(pool, "res-imm-set-1", "res-imm-upload-1", "res-imm-file-1", "res-imm-link-1", 2).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "res-imm-loss-request",
            r#"{"expectedVersion":2,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Carrier signed loss report for one missing unit","attachmentSetIds":["res-imm-set-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let approve_body = serde_json::json!({
            "expectedVersion": 3,
            "date": "2026-11-14",
            "proposalId": proposal_id,
            "decision": "approve",
            "periodId": "period-transfer",
            "expenseAccountId": "expense",
            "evidence": "Independent Finance verified carrier loss and cost basis"
        })
        .to_string();
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "res-imm-approve",
            &approve_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "independent approve: {approved}");
        let journal_id = approved["data"]["journalId"].as_str().unwrap().to_owned();
        assert_eq!(approved["data"]["version"], 4);
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "res-imm-receive",
            r#"{"expectedVersion":4,"date":"2026-11-14","evidence":"Remaining unit physically counted after approved loss","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "later receive completes: {received}");
        assert_eq!(
            residual_transit_state(pool).await,
            ("completed".to_owned(), 5)
        );
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        let events_before = residual_event_rows(pool).await;
        assert!(events_before.iter().any(|row| row.1 == "loss_approved"));
        let journal_before: (String, String, String, String, String) = sqlx::query_as(
            "SELECT status,source_type,source_id,chart_id,period_id FROM finance_journals WHERE id=$1",
        )
        .bind(&journal_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let lines_before = loss_journal_lines(pool, &journal_id).await;
        assert_eq!(
            lines_before,
            vec![
                ("expense".to_owned(), 1_000, 0),
                ("account-1".to_owned(), 0, 1_000)
            ]
        );
        let (status, replay) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "res-imm-approve",
            &approve_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "approve replay: {replay}");
        assert_eq!(replay, approved);
        sqlx::query(
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,source_id,memo,status,created_by,created_at,updated_at) VALUES('forged-loss-journal','company','chart-1','period-transfer','FORGED-RES-1','2026-11-14','THB','inventory_transit_loss',$1,'Declared adversarial label without owner event link','posted','fixture-a',0,0)",
        )
        .bind(&proposal_id)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(loss_journal_count(pool, &proposal_id).await, 2);
        let linked: Vec<String> = sqlx::query_scalar(
            "SELECT j.id FROM inventory_transit_events e JOIN finance_journals j ON j.id=e.journal_id WHERE e.kind='loss_approved' AND e.transit_id='transit-proof' ORDER BY j.id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(linked, vec![journal_id.clone()]);
        let deleted = sqlx::query("DELETE FROM inventory_transit_events WHERE transit_id='transit-proof'")
            .execute(pool.raw())
            .await
            .unwrap_err();
        assert!(
            deleted.to_string().contains("TRANSIT_EVENT_IMMUTABLE"),
            "{deleted}"
        );
        let updated = sqlx::query(
            "UPDATE inventory_transit_events SET evidence='rewritten history' WHERE transit_id='transit-proof'",
        )
        .execute(pool.raw())
        .await
        .unwrap_err();
        assert!(
            updated.to_string().contains("TRANSIT_EVENT_IMMUTABLE"),
            "{updated}"
        );
        assert_eq!(residual_event_rows(pool).await, events_before);
        let journal_after: (String, String, String, String, String) = sqlx::query_as(
            "SELECT status,source_type,source_id,chart_id,period_id FROM finance_journals WHERE id=$1",
        )
        .bind(&journal_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journal_after, journal_before);
        assert_eq!(loss_journal_lines(pool, &journal_id).await, lines_before);
    })
    .await;
}

#[tokio::test]
async fn supply_transit_outstanding_read_shape_through_partial_receipt_and_reviewed_loss() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (pending, outstanding_before, revision, _) =
            residual_supply_report(pool, now).await;
        assert!(pending);
        assert!(outstanding_before >= 1);
        assert_eq!(revision.chars().count(), 64);
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        let (pending, _, _, _) = residual_supply_report(pool, now).await;
        assert!(pending);
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "res-out-receive-one",
            r#"{"expectedVersion":2,"date":"2026-11-14","evidence":"Actual independent receiving observes one original carton","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "partial receive: {received}");
        let (pending, _, _, _) = residual_supply_report(pool, now).await;
        assert!(pending);
        seed_loss_evidence_set(pool, "res-out-set-1", "res-out-upload-1", "res-out-file-1", "res-out-link-1", 3).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "res-out-loss-request",
            r#"{"expectedVersion":3,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Actual carrier evidence confirms one original missing carton","attachmentSetIds":["res-out-set-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let (pending, _, _, fact_json) = residual_supply_report(pool, now).await;
        assert!(pending);
        assert!(fact_json.contains("loss_requested"), "{fact_json}");
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "res-out-loss-approve",
            &serde_json::json!({
                "expectedVersion": 4,
                "date": "2026-11-14",
                "proposalId": proposal_id,
                "decision": "approve",
                "periodId": "period-transfer",
                "expenseAccountId": "expense",
                "evidence": "Actual independent Finance approves original captured lost value"
            })
            .to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "independent approve: {approved}");
        let (pending, outstanding_after, revision_after, _) =
            residual_supply_report(pool, now).await;
        assert!(!pending);
        assert_eq!(outstanding_after + 1, outstanding_before);
        assert_ne!(revision_after, revision);
        assert_eq!(
            residual_transit_state(pool).await,
            ("completed".to_owned(), 5)
        );
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
        let in_transit_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_in_transit WHERE transit_id='transit-proof'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(in_transit_rows, 0);
    })
    .await;
}

async fn finance_supply_outstanding_g18a(pool: &DatabasePool) -> (usize, String) {
    use erpx_finance_server::public::finance_actor_context::FinanceActorContext;
    use erpx_finance_server::public::finance_owner_write_http::{
        FinancePlanExecutePort, FinancePlanExecuteRequest,
    };
    use erpx_finance_server::public::finance_plan_execute::PgFinancePlanExecutor;
    use erpx_finance_server::public::native_finance_read::read_statement;

    let statement = read_statement("finance_rd_supply_package_obligations")
        .expect("finance supply obligations registry kind resolves by literal");
    assert_eq!(statement.bind_count, 4);
    let values = vec![
        serde_json::json!("company"),
        serde_json::json!(true),
        serde_json::json!(false),
        serde_json::json!(false),
    ];
    let headers = axum::http::HeaderMap::new();
    let result = PgFinancePlanExecutor::new(pool.clone())
        .execute_plan(FinancePlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &headers,
            kind: "finance_rd_supply_package_obligations",
            sql: statement.sql,
            values: &values,
            actor: FinanceActorContext::new(
                "fixture-a",
                "finance-fixture-a",
                "company",
                None,
                None,
                vec!["finance.read".to_owned()],
            ),
        })
        .await
        .expect("finance registry read through finance executor");
    let rows = result["rows"].as_array().expect("registry rows array");
    let outstanding = rows
        .iter()
        .filter(|row| row["pending"] != serde_json::json!(false))
        .count();
    let facts = rows
        .iter()
        .map(|row| {
            format!(
                "{}:{}:pending={}",
                row["kind"].as_str().unwrap_or("?"),
                row["id"].as_str().unwrap_or("?"),
                row["pending"]
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    (outstanding, facts)
}

#[tokio::test]
async fn transit_loss_finance_supply_outstanding_zero_through_partial_receipt_and_reviewed_loss() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let (outstanding_before, facts_before) = finance_supply_outstanding_g18a(pool).await;
        assert_eq!(
            outstanding_before, 0,
            "finance registry outstanding before transit: {facts_before}"
        );
        let router = loss_fixture_router(&p).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "g18a-receive-one",
            r#"{"expectedVersion":2,"date":"2026-11-14","evidence":"Actual independent receiving observes one original carton","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "partial receive: {received}");
        seed_loss_evidence_set(pool, "g18a-set-1", "g18a-upload-1", "g18a-file-1", "g18a-link-1", 3).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "g18a-loss-request",
            r#"{"expectedVersion":3,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Actual carrier evidence confirms one original missing carton","attachmentSetIds":["g18a-set-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "g18a-loss-approve",
            &serde_json::json!({
                "expectedVersion": 4,
                "date": "2026-11-14",
                "proposalId": proposal_id,
                "decision": "approve",
                "periodId": "period-transfer",
                "expenseAccountId": "expense",
                "evidence": "Actual independent Finance approves original captured lost value"
            })
            .to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "independent approve: {approved}");
        let journal_id = approved["data"]["journalId"].as_str().unwrap().to_owned();
        assert_eq!(loss_journal_count(pool, &proposal_id).await, 1);
        assert_eq!(
            loss_journal_lines(pool, &journal_id).await,
            vec![
                ("expense".to_owned(), 1_000, 0),
                ("account-1".to_owned(), 0, 1_000)
            ]
        );
        let (outstanding_after, facts_after) = finance_supply_outstanding_g18a(pool).await;
        assert_eq!(
            outstanding_after, 0,
            "finance registry outstanding after partial receipt and reviewed loss: {facts_after}"
        );
        assert_eq!(
            residual_transit_state(pool).await,
            ("completed".to_owned(), 5)
        );
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
    })
    .await;
}

async fn seed_secondary_book_g17a(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart-secondary-g17a','company','Transit secondary chart','THB','fixture-a',0,0) ON CONFLICT (id) DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) SELECT id||'-secondary',company_id,'chart-secondary-g17a',code,name,category,created_at,updated_at FROM finance_accounts WHERE chart_id='chart-1' ON CONFLICT (id) DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query("INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,prepared_by,reason,opening_json,opening_hash,opening_period_id,created_at)VALUES('rule-g17a','company','chart-1','chart-secondary-g17a','2026-11-01','maker','Reviewed rule','[]','synthetic-opening-hash','period-transfer',0)")
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO finance_book_account_mappings(rule_id,primary_account_id,secondary_account_id)VALUES('rule-g17a','account-1','account-1-secondary'),('rule-g17a','expense','expense-secondary')")
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("UPDATE finance_book_rules SET status='approved',reviewed_by='reviewer',reviewed_at=1 WHERE id='rule-g17a'")
        .execute(pool.raw())
        .await
        .unwrap();
    let mappings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_book_account_mappings WHERE rule_id='rule-g17a'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(mappings, 2);
}

#[tokio::test]
async fn transit_loss_approve_mirrors_secondary_book_journal() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = loss_fixture_router(&p).await;
        seed_secondary_book_g17a(pool).await;
        let third_token = seed_third_finance_actor(&p).await;
        let (status, dispatched) = dispatch_with_evidence(&router, &p).await;
        assert_eq!(status, StatusCode::OK, "{dispatched}");
        let (status, received) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/receive",
            "g17a-receive-one",
            r#"{"expectedVersion":2,"date":"2026-11-14","evidence":"Actual independent receiving observes one original carton","attachmentSetIds":[],"lines":[{"lineId":"transit-line-proof","quantity":"1"}]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "partial receive: {received}");
        seed_loss_evidence_set(pool, "g17a-set-1", "g17a-upload-1", "g17a-file-1", "g17a-link-1", 3).await;
        let (status, loss) = post(
            &router,
            &p,
            "fixture-b",
            Some("branch-two"),
            "/api/v1/holdings/acme/stock-transit/transit-proof/loss",
            "g17a-loss-request",
            r#"{"expectedVersion":3,"date":"2026-11-14","lineId":"transit-line-proof","quantity":"1","evidence":"Actual carrier evidence confirms one original missing carton","attachmentSetIds":["g17a-set-1"]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "loss request: {loss}");
        let proposal_id = loss["data"]["proposalId"].as_str().unwrap().to_owned();
        let (status, approved) = post_token(
            &router,
            &third_token,
            "finance-fixture-c",
            None,
            "/api/v1/holdings/acme/stock-transit/transit-proof/decide-loss",
            "g17a-loss-approve",
            &serde_json::json!({
                "expectedVersion": 4,
                "date": "2026-11-14",
                "proposalId": proposal_id,
                "decision": "approve",
                "periodId": "period-transfer",
                "expenseAccountId": "expense",
                "evidence": "Actual independent Finance approves original captured lost value"
            })
            .to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "independent approve: {approved}");
        let journal_id = approved["data"]["journalId"].as_str().unwrap().to_owned();
        let secondary: Option<String> = sqlx::query_scalar(
            "SELECT secondary_journal_id FROM finance_book_postings WHERE primary_journal_id=$1",
        )
        .bind(&journal_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let secondary_id = secondary.expect("secondary journal mirror posted");
        assert_eq!(
            loss_journal_lines(pool, &secondary_id).await,
            vec![
                ("expense-secondary".to_owned(), 1_000, 0),
                ("account-1-secondary".to_owned(), 0, 1_000)
            ]
        );
        assert_eq!(
            residual_transit_state(pool).await,
            ("completed".to_owned(), 5)
        );
        assert_eq!(stock(pool, "warehouse-two").await, (1_000, 1_000));
        assert_eq!(stock(pool, "warehouse").await, (5_000, 5_000));
    })
    .await;
}

async fn parent_dispatch_snapshot(
    pool: &DatabasePool,
) -> (
    (String, i64),
    (String, i64),
    (String, String),
    (i64, i64),
    i64,
    (i64, i64),
    (i64, i64),
) {
    let transit: (String, i64) = sqlx::query_as(
        "SELECT status,version FROM inventory_transit WHERE id='transit-proof'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let transfer: (String, i64) = sqlx::query_as(
        "SELECT status,version FROM inventory_transfers WHERE id='transfer-proof'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let set_link: (String, String) = sqlx::query_as(
        "SELECT s.state,l.state FROM attachment_sets s \
         JOIN attachment_links l ON l.set_id=s.id WHERE s.id='dispatch-set'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let events: (i64, i64) = sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM inventory_transit_events WHERE transit_id='transit-proof'),\
         (SELECT count(*) FROM attachment_events WHERE set_id='dispatch-set')",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (
        transit,
        transfer,
        set_link,
        stock(pool, "warehouse").await,
        receipts(pool, EVIDENCE_DISPATCH_KEY).await,
        side_effects(pool, EVIDENCE_DISPATCH_KEY).await,
        events,
    )
}

#[tokio::test]
async fn transit_evidence_dispatch_denies_concurrently_invalidated_parent_without_effects() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        let router = dispatch_evidence_router(&p, "warehouse-two").await;
        publish_dispatch_role(pool, 2, true).await;
        add_ready_dispatch_file(pool).await;
        assert_dispatch_state(pool, "warehouse-two", Some("draft")).await;
        let invalidated = sqlx::query(
            "UPDATE inventory_transfers SET status='submitted',version=version+1 WHERE id='transfer-proof'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(invalidated.rows_affected(), 1);
        let before = parent_dispatch_snapshot(pool).await;
        assert_eq!(before.0, ("awaiting_dispatch".to_owned(), 1));
        assert_eq!(before.1, ("submitted".to_owned(), 4));
        assert_eq!(before.2, ("draft".to_owned(), "draft".to_owned()));
        assert_dispatch_error(
            dispatch_with_evidence(&router, &p).await,
            StatusCode::CONFLICT,
            "ATTACHMENT_TARGET_CHANGED",
        );
        assert_eq!(parent_dispatch_snapshot(pool).await, before);
        assert_eq!(receipts(pool, EVIDENCE_DISPATCH_KEY).await, 0);
        assert_eq!(side_effects(pool, EVIDENCE_DISPATCH_KEY).await, (0, 0));
    })
    .await;
}

async fn guard_call_actor(
    router: &Router,
    user: &str,
    assignment: &str,
    assignment_version: &str,
    permissions: &str,
    body: &str,
    key: &str,
) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/companies/{COMPANY}/inventory/guard-plan"))
        .header("host", ACME_HOST)
        .header("origin", ACME_ORIGIN)
        .header("x-erpx-context-user", user)
        .header("x-erpx-context-company", COMPANY)
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", assignment_version)
        .header("x-erpx-context-permissions", permissions)
        .header("x-erpx-context-modules", "inventory")
        .header("idempotency-key", key)
        .header("content-type", "application/json");
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

#[tokio::test]
async fn transit_parent_guard_admits_second_actor_and_owner_write_variants() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        seed_guard_plan(pool, review::account::fixture::account::NOW).await;
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
             VALUES('assignment-transit-b','fixture-b','custom_inventory_read','[\"inventory\"]','company',0,4102444800000,5,'holding')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let router = guard_router(pool);
        let owner_body = r#"{"kind":"inventory_guard_attachment_owner_transfers_transit_parent","values":["transfer-1","company",3,"transit-1",1,null,null,"assignment-transit-a","fixture-a",3],"operation":"transit.dispatch"}"#;
        let owner = guard_call(
            &router,
            COMPANY,
            Some(ACME_ORIGIN),
            "inventory.read,inventory.prepare",
            owner_body,
            "guard-parent-owner-control",
        )
        .await;
        assert_eq!(owner.0, StatusCode::OK, "owner control: {}", owner.1);
        assert_eq!(owner.1["data"]["rows"][0]["allowed"], true, "owner control: {}", owner.1);
        let second_body = r#"{"kind":"inventory_guard_attachment_owner_transfers_transit_parent","values":["transfer-1","company",3,"transit-1",1,null,null,"assignment-transit-b","fixture-b",5],"operation":"transit.dispatch"}"#;
        let second = guard_call_actor(
            &router,
            "fixture-b",
            "assignment-transit-b",
            "5",
            "inventory.read,inventory.prepare",
            second_body,
            "guard-parent-second-actor",
        )
        .await;
        assert_eq!(second.0, StatusCode::OK, "second actor: {}", second.1);
        assert_eq!(second.1["data"]["rows"][0]["allowed"], true, "second actor: {}", second.1);
        let with_write = guard_call(
            &router,
            COMPANY,
            Some(ACME_ORIGIN),
            "inventory.read,inventory.prepare,inventory.write",
            owner_body,
            "guard-parent-owner-write",
        )
        .await;
        assert_eq!(with_write.0, StatusCode::OK, "owner write: {}", with_write.1);
        assert_eq!(with_write.1["data"]["rows"][0]["allowed"], true, "owner write: {}", with_write.1);
        assert_eq!(counts(pool, "transfer-1").await, (1, 1, 0, 0, 0));
    })
    .await;
}
