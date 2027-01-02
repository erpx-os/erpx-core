#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_platform_composition::holding_route_mounts::PosInitialStockDetailAuthority;
use std::sync::Arc;
use tower::ServiceExt;

fn cookie(token: &erpx_identity_access_server::public::OpaqueSecret) -> String {
    format!("__Host-erpx-product={}", token.expose())
}

fn bridge_request(
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment_version: &str,
) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri("/api/v1/holdings/acme/pos/initial-physical-stock/count-bridge")
        .header("host", "acme.example.test")
        .header("cookie", cookie(token))
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", assignment_version)
        .body(Body::empty())
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

async fn grant_bridge(p: &review::Prepared) {
    let permissions = vec![
        "inventory.read",
        "module.inventory.read",
        "module.pos.read",
        "pos.read",
    ];
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)")
        .bind(serde_json::to_string(&permissions).unwrap())
        .execute(p.system.holdings[0].raw()).await.unwrap();
    sqlx::raw_sql(
        "UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"pos\",\"inventory\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    ).execute(p.system.holdings[0].raw()).await.unwrap();
}

async fn seed_count(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES('warehouse','company','branch','W1','Warehouse','active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES('product','company','SKU-BRIDGE','Bridge product','ea',10000,700,'active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart-bridge','company','Chart','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES('inv-bridge','company','chart-bridge','120','Inventory','asset','THB','none','active',0,0),('acc-var-bridge','company','chart-bridge','5400','Variance','expense','THB','none','active',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart-bridge','THB','inv-bridge','inv-bridge','inv-bridge','inv-bridge','inv-bridge','inv-bridge','inv-bridge','inv-bridge','inv-bridge') ON CONFLICT DO NOTHING;\
         INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,cashier_discount_bps,accounting_prepared_by,accounting_approved_by,version) VALUES('company',true,'THB','Asia/Bangkok','{\"chartId\":\"chart-bridge\",\"inventory\":\"inv-bridge\"}',0,'fixture-a','fixture-b',1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) VALUES('register-bridge','company','branch','warehouse','POS','retail',true,1) ON CONFLICT DO NOTHING;\
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES('count-bridge','company','branch','warehouse','CNT-BRIDGE','2026-01-10','Opening','draft','fixture-a','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES('line-bridge','count-bridge','product',1,'Bridge product','ea',0,0,0,1500,1250,0) ON CONFLICT DO NOTHING;\
         INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES('goods-bridge-1','commerce.pos-posting-setup.initialize','fixture-a','hash-bridge-1','company','{\"id\":\"company\",\"status\":\"configured\",\"version\":\"1\"}',0,'{\"companyId\":\"company\"}') ON CONFLICT DO NOTHING;\
         INSERT INTO pos_receipts(id,company_id,request_hash,result_json,created_at) VALUES('pos-boot-bridge','company','bh-bridge','{\"id\":\"company\",\"registerId\":\"register-bridge\",\"warehouseId\":\"warehouse\"}',0),('pos-appr-bridge','company','ah-bridge','{\"id\":\"company\",\"state\":\"approved\"}',0) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_audit(id,company_id,actor_id,operation,record_id,details_json,created_at) VALUES('pos-boot-audit-bridge','company','fixture-a','settings.bootstrap','company','{\"result\":{\"id\":\"company\",\"registerId\":\"register-bridge\",\"warehouseId\":\"warehouse\"}}',0),('pos-appr-audit-bridge','company','fixture-b','accounting.approve','company','{\"result\":{\"id\":\"company\",\"state\":\"approved\"}}',0) ON CONFLICT DO NOTHING;\
         INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) SELECT 'bridge','inventory.count.create','fixture-a','req-bridge','count-bridge',jsonb_build_object('id','count-bridge','status','draft','version','1','_posInitialPhysicalStockCount',jsonb_build_object('kind','pos-initial-physical-stock-count','countId','count-bridge','companyId','company','branchId','branch','warehouseId','warehouse','productId','product','countCommandId','bridge','posSetupCommandId','goods-bridge-1','posSetupRequestHash','hash-bridge-1','posBootstrapReceiptId','pos-boot-bridge','posBootstrapRequestHash','bh-bridge','posBootstrapAuditId','pos-boot-audit-bridge','posApprovalReceiptId','pos-appr-bridge','posApprovalRequestHash','ah-bridge','posApprovalAuditId','pos-appr-audit-bridge','posAccountingImageHash',(SELECT encode(sha256(convert_to(jsonb_build_object('currency',s.currency,'accounts',s.accounts_json::jsonb,'preparedBy',s.accounting_prepared_by,'approvedBy',s.accounting_approved_by,'register',to_jsonb(r))::text,'UTF8')),'hex') FROM pos_settings s JOIN pos_registers r ON r.company_id=s.company_id AND r.active WHERE s.company_id='company' AND r.id='register-bridge'),'chartId','chart-bridge','inventoryAccountId','inv-bridge','varianceAccountId','acc-var-bridge','currency','THB'))::text,0,'{\"companyId\":\"company\"}' ON CONFLICT DO NOTHING;\
         INSERT INTO inventory_pos_initial_physical_sources(count_id,company_id,branch_id,warehouse_id,product_id,count_command_id,pos_setup_command_id,pos_bootstrap_receipt_id,pos_approval_receipt_id,chart_id,inventory_account_id,variance_account_id,currency,proof_json,created_by,created_at) SELECT 'count-bridge','company','branch','warehouse','product','bridge','goods-bridge-1','pos-boot-bridge','pos-appr-bridge','chart-bridge','inv-bridge','acc-var-bridge','THB',result_json::jsonb->'_posInitialPhysicalStockCount','fixture-a',0 FROM command_receipts WHERE command_id='bridge' ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn count_rows(p: &review::Prepared) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM inventory_counts WHERE id='count-bridge'")
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn pos_session_without_stamp_headers_reads_initial_stock_detail() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_bridge(&p).await;
        seed_count(&p).await;
        let authority: Arc<
            dyn erpx_inventory_server::public::native_r3_initial_stock_detail::InitialStockDetailAuthority,
        > = Arc::new(PosInitialStockDetailAuthority::new(
            Arc::new(review::account::fixture::account::policy()),
            p.authorizer.clone(),
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
        ));
        let app =
            erpx_inventory_server::public::native_r3_initial_stock_detail::router_for_holdings(
                vec![(
                    erpx_inventory_server::public::native_r3_initial_stock_detail::DetailTarget {
                        host: "acme.example.test".into(),
                        holding_slug: "acme".into(),
                    },
                    p.system.holdings[0].clone(),
                    authority,
                )],
            )
            .unwrap();
        assert_eq!(count_rows(&p).await, 1);

        let denied_version = app
            .clone()
            .oneshot(bridge_request(&p.maker_token, "99"))
            .await
            .unwrap();
        let denied_status = denied_version.status();
        let denied_body = json(denied_version).await;
        assert_ne!(denied_status, StatusCode::OK, "{denied_body}");
        assert_eq!(count_rows(&p).await, 1);

        let no_cookie = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/pos/initial-physical-stock/count-bridge")
            .header("host", "acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "4")
            .body(Body::empty())
            .unwrap();
        let unauthenticated = app.clone().oneshot(no_cookie).await.unwrap();
        let unauthenticated_status = unauthenticated.status();
        let unauthenticated_body = json(unauthenticated).await;
        assert_ne!(
            unauthenticated_status,
            StatusCode::OK,
            "{unauthenticated_body}"
        );
        assert_eq!(count_rows(&p).await, 1);

        let allowed = app
            .clone()
            .oneshot(bridge_request(&p.maker_token, "4"))
            .await
            .unwrap();
        let allowed_status = allowed.status();
        let allowed_body = json(allowed).await;
        assert_eq!(allowed_status, StatusCode::OK, "{allowed_body}");
        assert_eq!(allowed_body["data"]["id"], "count-bridge");
        assert_eq!(
            allowed_body["data"]["sourceKind"],
            "pos-initial-physical-stock-count"
        );
        assert_eq!(allowed_body["data"]["number"], "CNT-BRIDGE");
        assert_eq!(allowed_body["data"]["canSubmit"], true);
        assert_eq!(count_rows(&p).await, 1);

        let without_read = vec!["module.inventory.read", "module.pos.read", "pos.read"];
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',3,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)")
            .bind(serde_json::to_string(&without_read).unwrap())
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        sqlx::query("UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_finance_review'")
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        let denied_permission = app
            .oneshot(bridge_request(&p.maker_token, "4"))
            .await
            .unwrap();
        let denied_permission_status = denied_permission.status();
        let denied_permission_body = json(denied_permission).await;
        assert_eq!(
            denied_permission_status,
            StatusCode::FORBIDDEN,
            "{denied_permission_body}"
        );
        assert_eq!(count_rows(&p).await, 1);
    })
    .await;
}
