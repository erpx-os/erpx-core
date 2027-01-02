//! Composed native POS command HTTP over the real Account session/IAM and
//! PostgreSQL. This case proves a retail sale create with the real Organization
//! issuer and Finance period source; journal-posting commands remain gated.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::pos::{PosBackend, PosConfiguration, PosService};
use erpx_pos_server::public::commands_http::{PosCommandHttpTarget, pos_command_router};
use std::sync::Arc;
use tower::ServiceExt;

fn cookie(token: &erpx_identity_access_server::public::OpaqueSecret) -> String {
    format!("__Host-erpx-product={}", token.expose())
}

fn request_with(
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment: &str,
    assignment_version: &str,
    path: &str,
    body: &str,
    key: &str,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", cookie(token))
        .header("idempotency-key", key)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", assignment_version)
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn request_op(p: &review::Prepared, path: &str, body: &str, key: &str) -> Request<Body> {
    request_with(&p.maker_token, "finance-fixture-a", "4", path, body, key)
}

fn request(p: &review::Prepared, body: &str, key: &str) -> Request<Body> {
    request_op(
        p,
        "/api/v1/holdings/acme/pos/commands/sale.create",
        body,
        key,
    )
}

fn review_request(p: &review::Prepared, body: &str, key: &str) -> Request<Body> {
    request_with(
        &p.reviewer_token,
        "finance-fixture-b",
        "3",
        "/api/v1/holdings/acme/pos/commands/shift.review",
        body,
        key,
    )
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

async fn grant_pos(p: &review::Prepared) {
    grant_pos_with_configuration(p, false).await;
}

async fn grant_pos_with_configuration(p: &review::Prepared, configure: bool) {
    let mut permissions = vec![
        "finance.read",
        "finance.approve",
        "records.read",
        "pos.read",
        "pos.sell",
        "pos.approve",
        "pos.reports",
        "pos.manage",
        "pos.accounting.prepare",
        "module.pos.read",
    ];
    if configure {
        permissions.push("pos.configure");
    }
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)")
        .bind(serde_json::to_string(&permissions).unwrap())
        .execute(p.system.holdings[0].raw()).await.unwrap();
    sqlx::raw_sql(
        "UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"pos\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE assignments SET modules_json='[\"finance\",\"pos\"]' WHERE id='finance-fixture-b';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    ).execute(p.system.holdings[0].raw()).await.unwrap();
}

async fn seed_pos(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) \
         VALUES('warehouse','company','branch','W1','Retail warehouse') ON CONFLICT DO NOTHING;\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) \
         VALUES('chart','company','Chart','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) \
         VALUES('period-2027','company','2027','2027-01-01','2027-12-31',0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) \
         VALUES('cash','company','chart','100','Cash','asset',0,0),('difference','company','chart','590','Cash difference','expense',0,0),('advance','company','chart','210','POS customer advances','liability',0,0),('receivable','company','chart','120','Trade receivables','asset',0,0),('revenue','company','chart','401','Product revenue','revenue',0,0),('outputTax','company','chart','220','Output tax payable','liability',0,0),('cogs','company','chart','500','Cost of goods sold','expense',0,0),('inventory','company','chart','130','Inventory','asset',0,0),('bank','company','chart','110','Operating bank','asset',0,0),('refund','company','chart','230','POS customer refunds payable','liability',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_settings(company_id,enabled,currency,accounts_json,accounting_prepared_by,accounting_approved_by,version) \
         VALUES('company',true,'THB','{\"chartId\":\"chart\",\"cash\":\"cash\",\"cashTransfer\":\"transfer\",\"cashDifference\":\"difference\",\"edc\":\"edc\",\"receivable\":\"receivable\",\"advance\":\"advance\",\"bank\":\"bank\",\"revenue\":\"revenue\",\"outputTax\":\"outputTax\",\"cogs\":\"cogs\",\"inventory\":\"inventory\",\"refund\":\"refund\"}','fixture-a','fixture-b',1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) \
         VALUES('register','company','branch','warehouse','Retail','retail',true,1) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) \
         VALUES('product','company','SALE-ADD','Sale add product',10000,700,'active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_catalog(product_id,company_id,kind,station,recipe_json,modifiers_json,tax_inclusive,version,enabled) \
         VALUES('product','company','stock','Shop','[{\"productId\":\"product\",\"quantityMilli\":1000}]','[]',false,1,true) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_register_catalog(register_id,product_id,enabled) \
         VALUES('register','product',true) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) \
         VALUES('warehouse','product',5000,5000,1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date) \
         VALUES('shift','register','company','branch','fixture-a',1800000000000,100000,'open',1,'2027-01-15') ON CONFLICT DO NOTHING;\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date,closed_by,closed_at,counted_minor,expected_minor,variance_minor) \
         VALUES('shift-review','register','company','branch','fixture-a',1800000000000,100000,'closed',1,'2027-01-15','fixture-a',1800003600000,99000,100000,-1000) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn router(p: &review::Prepared) -> axum::Router {
    let service = PosService::new(
        p.authorizer.clone(),
        PosConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = PosBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    );
    let backend = Arc::new(backend);
    pos_command_router(vec![PosCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    }])
    .unwrap()
    .merge(
        erpx_pos_server::public::read_http::pos_workspace_router(vec![
            erpx_pos_server::public::read_http::PosWorkspaceHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend,
            },
        ])
        .unwrap(),
    )
}

#[tokio::test]
async fn pos_http_creates_a_retail_sale_with_real_organization_and_finance_sources() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        let app = router(&p);

        let created = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#,
                "pos-http-sale-1",
            ))
            .await
            .unwrap();
        let status = created.status();
        let created = json(created).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let id = created["data"]["id"].as_str().unwrap().to_owned();

        let sale: (String, String, i64, String, String) = sqlx::query_as(
            "SELECT state,currency,version,number,issuer_json FROM pos_sales WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(sale.0, "open");
        assert_eq!(sale.1, "THB");
        assert_eq!(sale.2, 1);
        assert!(sale.3.starts_with("POS-20270115-"), "{}", sale.3);
        assert!(sale.4.contains("Synthetic Acme"), "{}", sale.4);

        let replay = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#,
                "pos-http-sale-1",
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"]["id"], id);
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_sales WHERE company_id='company'")
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_eq!(count, 1);

        let added = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/sale.add",
                &format!(
                    r#"{{"id":"{id}","expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[],"discountMinor":0,"note":"Added line"}}"#
                ),
                "pos-http-sale-add-1",
            ))
            .await
            .unwrap();
        let status = added.status();
        let added = json(added).await;
        assert_eq!(status, StatusCode::OK, "{added}");
        assert_eq!(added["data"]["id"], id);
        assert_eq!(added["data"]["version"], 2);
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,subtotal_minor,tax_minor FROM pos_lines WHERE sale_id=$1",
        )
        .bind(&id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(line, (1000, 10_000, 700));
        let totals: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT subtotal_minor,tax_minor,total_minor,version FROM pos_sales WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(totals, (10_000, 700, 10_700, 2));

        let replay = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/sale.add",
                &format!(
                    r#"{{"id":"{id}","expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[],"discountMinor":0,"note":"Added line"}}"#
                ),
                "pos-http-sale-add-1",
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        let lines: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_lines WHERE sale_id=$1")
            .bind(&id)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_eq!(lines, 1);

        let paid = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/payment.create",
                &format!(
                    r#"{{"id":"{id}","expectedVersion":2,"method":"cash","amountMinor":10700,"tenderedMinor":10700,"reference":""}}"#
                ),
                "pos-http-payment-1",
            ))
            .await
            .unwrap();
        let status = paid.status();
        let paid = json(paid).await;
        assert_eq!(status, StatusCode::OK, "{paid}");
        assert_eq!(paid["data"]["saleId"], id);
        let payment_id = paid["data"]["id"].as_str().unwrap().to_owned();

        let payment: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT state,amount_minor,finance_payment_id FROM pos_payments WHERE id=$1 AND company_id='company'",
        )
        .bind(&payment_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(payment.0, "succeeded");
        assert_eq!(payment.1, 10_700);
        assert!(payment.2.is_some());
        let receipt: (String, i64, String) = sqlx::query_as(
            "SELECT status,amount_minor,journal_id FROM finance_payments WHERE id=$1",
        )
        .bind(payment.2.clone().unwrap())
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(receipt.0, "settled");
        assert_eq!(receipt.1, 10_700);
        assert_eq!(receipt.2, format!("journal-receipt:{payment_id}"));
        let journal: (String, i64, i64) = sqlx::query_as(
            "SELECT status,COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 GROUP BY j.status",
        )
        .bind(format!("journal-receipt:{payment_id}"))
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(journal.0, "posted");
        assert_eq!(journal.1, 10_700);
        assert_eq!(journal.2, 10_700);
        let sale_state: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM pos_sales WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(sale_state, ("payment_pending".into(), 3));

        let completed = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/sale.complete",
                &format!(r#"{{"id":"{id}","expectedVersion":3}}"#),
                "pos-http-complete-1",
            ))
            .await
            .unwrap();
        let status = completed.status();
        let completed = json(completed).await;
        assert_eq!(status, StatusCode::OK, "{completed}");
        assert_eq!(completed["data"]["id"], id);
        assert_eq!(completed["data"]["version"], 4);
        assert_eq!(completed["data"]["state"], "completed");
        let retried=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.complete",&format!(r#"{{"id":"{id}","expectedVersion":3}}"#),"pos-http-complete-1")).await.unwrap();
        assert_eq!(json(retried).await["data"],completed["data"]);
        let sale: (String, i64, Option<String>, i64) = sqlx::query_as(
            "SELECT state,version,invoice_id,total_minor FROM pos_sales WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(sale.0, "completed");
        assert_eq!(sale.1, 4);
        assert_eq!(sale.3, 10_700);
        let invoice_id = sale.2.expect("invoice attached");
        assert_eq!(completed["data"]["invoiceId"],invoice_id);
        let response=app.clone().oneshot(native_read_request(&p,&format!("/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports&sale={id}&q=receipt&cursor=read-identity"))).await.unwrap();let status=response.status();let selected=json(response).await;assert_eq!(status,StatusCode::OK,"{selected}");assert_eq!(selected["data"]["sale"]["id"],id);assert_eq!(selected["data"]["taxDocumentInvoiceId"],invoice_id);assert_eq!(selected["data"]["lines"].as_array().unwrap().len(),1);assert_eq!(selected["data"]["payments"][0]["sale_id"],id);
        let movement:String=sqlx::query_scalar("SELECT id FROM pos_stock_moves WHERE company_id='company' ORDER BY id LIMIT 1").fetch_one(p.system.holdings[0].raw()).await.unwrap();
        let response=app.clone().oneshot(native_read_request(&p,&format!("/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports&movement={movement}"))).await.unwrap();let status=response.status();let selected=json(response).await;assert_eq!(status,StatusCode::OK,"{selected}");assert_eq!(selected["data"]["sale"]["id"],id);

        let response=app.clone().oneshot(native_read_request(&p,"/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports")).await.unwrap();let status=response.status();let report=json(response).await;assert_eq!(status,StatusCode::OK,"{report}");let rows=report["data"]["reports"].as_array().unwrap();assert_eq!(rows.len(),1);assert_eq!(rows[0]["bills"],1);assert_eq!(rows[0]["total_minor"],10700);assert_eq!(report["data"]["paymentMix"][0]["received_minor"],10700);
        let response=app.clone().oneshot(native_read_request(&p,"/api/v1/holdings/acme/pos/day-report?branch=branch&date=2027-01-15")).await.unwrap();let status=response.status();let report=json(response).await;assert_eq!(status,StatusCode::OK,"{report}");assert_eq!(report["data"]["totals"]["netMinor"],10700);assert!(report["data"]["sources"]["journals"].as_array().unwrap().iter().any(|j|j["id"]==format!("journal-sale:{id}")));

        let invoice: (String, i64, String, String) = sqlx::query_as(
            "SELECT status,total_minor,journal_id,source_type FROM finance_invoices WHERE id=$1",
        )
        .bind(&invoice_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(invoice.0, "paid");
        assert_eq!(invoice.1, 10_700);
        assert_eq!(invoice.2, format!("journal-sale:{id}"));
        assert_eq!(invoice.3, "pos");
        for journal in [
            format!("journal-sale:{id}"),
            format!("journal-allocate:{id}"),
        ] {
            let row: (String, i64, i64) = sqlx::query_as(
                "SELECT status,COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 GROUP BY j.status",
            )
            .bind(&journal)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
            assert_eq!(row.0, "posted", "{journal}");
            assert_eq!(row.1, 10_700, "{journal}");
            assert_eq!(row.2, 10_700, "{journal}");
        }
        let fulfillment: (String, String, i64) = sqlx::query_as(
            "SELECT id,state,cost_minor FROM pos_fulfillments WHERE id IN (SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1)",
        )
        .bind(&id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(fulfillment.1, "delivered");
        assert_eq!(fulfillment.2, 1_000);
        let consume: (String, i64, i64) = sqlx::query_as(
            "SELECT status,COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 GROUP BY j.status",
        )
        .bind(format!("journal-consume:{}", fulfillment.0))
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(consume.0, "posted");
        assert_eq!(consume.1, 1_000);
        assert_eq!(consume.2, 1_000);
        let stock: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(stock, (4_000, 4_000));

        let line_id: String =
            sqlx::query_scalar("SELECT id FROM pos_lines WHERE sale_id=$1")
                .bind(&id)
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        let requested = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/refund.request",
                &format!(
                    r#"{{"id":"{id}","expectedVersion":4,"reason":"Customer return","payoutShiftId":"shift","lines":[{{"lineId":"{line_id}","quantityMilli":1000,"restock":true}}]}}"#
                ),
                "pos-http-refund-1",
            ))
            .await
            .unwrap();
        let status = requested.status();
        let requested = json(requested).await;
        assert_eq!(status, StatusCode::OK, "{requested}");
        let refund_id = requested["data"]["id"].as_str().unwrap().to_owned();
        let approved = app
            .clone()
            .oneshot(request_with(
                &p.reviewer_token,
                "finance-fixture-b",
                "3",
                "/api/v1/holdings/acme/pos/commands/refund.approve",
                &format!(
                    r#"{{"id":"{refund_id}","expectedVersion":1,"reason":"Return accepted"}}"#
                ),
                "pos-http-refund-approve-1",
            ))
            .await
            .unwrap();
        let status = approved.status();
        let approved = json(approved).await;
        assert_eq!(status, StatusCode::OK, "{approved}");
        let refund: (String, String, i64) = sqlx::query_as(
            "SELECT state,approved_by,version FROM pos_refunds WHERE id=$1",
        )
        .bind(&refund_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(refund, ("completed".into(), "fixture-b".into(), 2));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT returned_milli,refunded_minor,returned_cost_minor FROM pos_lines WHERE id=$1",
        )
        .bind(&line_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(line, (1_000, 10_700, 1_000));
        let payment: i64 =
            sqlx::query_scalar("SELECT refunded_minor FROM pos_payments WHERE id=$1")
                .bind(&payment_id)
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(payment, 10_700);
        let refund_payment: (i64, String) = sqlx::query_as(
            "SELECT amount_minor,state FROM pos_refund_payments WHERE refund_id=$1",
        )
        .bind(&refund_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(refund_payment, (10_700, "succeeded".into()));
        let stock: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(stock, (5_000, 5_000));
        for journal in [
            format!("journal-refund:{refund_id}"),
            format!("journal-return:{refund_id}:{line_id}"),
        ] {
            let row: (String, i64, i64) = sqlx::query_as(
                "SELECT status,COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 GROUP BY j.status",
            )
            .bind(&journal)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
            assert_eq!(row.0, "posted", "{journal}");
            assert_eq!(row.1, row.2, "{journal}");
        }
        let refund_finance: (i64, String) = sqlx::query_as(
            "SELECT amount_minor,kind FROM finance_payments WHERE payment_number LIKE 'POS-REF-%' AND company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(refund_finance, (10_700, "refund".into()));
        let missing:i64=sqlx::query_scalar("SELECT count(*) FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_type='pos' AND l.dimension_json::jsonb->>'branchId' IS DISTINCT FROM 'branch'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(missing,0,"Every fresh native sale/payment/consumption/refund journal must retain its actual branch.");

        let response=app.clone().oneshot(native_read_request(&p,"/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports")).await.unwrap();let status=response.status();let report=json(response).await;assert_eq!(status,StatusCode::OK,"{report}");assert_eq!(report["data"]["reports"][0]["refunds_minor"],10700);assert_eq!(report["data"]["paymentMix"][0]["refunded_minor"],10700);
        let response=app.oneshot(native_read_request(&p,"/api/v1/holdings/acme/pos/day-report?branch=branch&date=2027-01-15")).await.unwrap();let status=response.status();let report=json(response).await;assert_eq!(status,StatusCode::OK,"{report}");assert_eq!(report["data"]["totals"]["refundMinor"],10700);assert_eq!(report["data"]["totals"]["netMinor"],0);assert_eq!(report["data"]["totals"]["returned"]["cash"],10700);

    })
    .await;
}

/// A closed shift with a cash variance is reviewed by an independent Account
/// role. The native POS command posts a real Finance journal on the same
/// serializable transaction: balanced lines, deterministic id, POS posting
/// receipt and reviewed shift state.
#[tokio::test]
async fn pos_http_reviews_a_closed_shift_and_posts_a_balanced_native_journal() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        let app = router(&p);

        let reviewed = app
            .clone()
            .oneshot(review_request(
                &p,
                r#"{"id":"shift-review","expectedVersion":1,"reason":"Count reviewed"}"#,
                "pos-http-review-1",
            ))
            .await
            .unwrap();
        let status = reviewed.status();
        let reviewed = json(reviewed).await;
        assert_eq!(status, StatusCode::OK, "{reviewed}");
        assert_eq!(reviewed["data"]["id"], "shift-review");
        assert_eq!(reviewed["data"]["version"], 2);

        let shift: (String, Option<String>, i64) = sqlx::query_as(
            "SELECT state,reviewed_by,version FROM pos_shifts WHERE id='shift-review' AND company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(shift.0, "reviewed");
        assert_eq!(shift.1.as_deref(), Some("fixture-b"));
        assert_eq!(shift.2, 2);

        let journal: (String, String, String, String) = sqlx::query_as(
            "SELECT id,status,source_type,period_id FROM finance_journals WHERE company_id='company' AND source_type='pos' AND source_id='shift-review'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(journal.0, "journal-shift:shift-review");
        assert_eq!(journal.1, "posted");
        assert_eq!(journal.2, "pos");
        assert_eq!(journal.3, "period-2027");
        let (debit, credit, lines): (i64, i64, i64) = sqlx::query_as(
            "SELECT COALESCE(sum(debit_minor),0)::bigint,COALESCE(sum(credit_minor),0)::bigint,count(*) FROM finance_journal_lines WHERE journal_id='journal-shift:shift-review'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(lines, 2);
        assert_eq!(debit, 1000);
        assert_eq!(credit, 1000);
        let accounts: Vec<String> = sqlx::query_scalar(
            "SELECT account_id FROM finance_journal_lines WHERE journal_id='journal-shift:shift-review' ORDER BY ordinal",
        )
        .fetch_all(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(accounts, ["difference", "cash"]);

        let posting: String = sqlx::query_scalar(
            "SELECT journal_id FROM pos_postings WHERE source_key='shift:shift-review' AND company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(posting, "journal-shift:shift-review");

        let replay = app
            .clone()
            .oneshot(review_request(
                &p,
                r#"{"id":"shift-review","expectedVersion":1,"reason":"Count reviewed"}"#,
                "pos-http-review-1",
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_journals WHERE company_id='company' AND source_id='shift-review'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(journals, 1);
    })
    .await;
}

/// A pending bank transfer is verified against the imported Finance bank
/// transaction by an independent Account role: exact bank account, reference,
/// date, currency and amount, then the receipt journal and match are persisted.
#[tokio::test]
async fn pos_http_verifies_and_cancels_a_bank_transfer() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        let app = router(&p);

        sqlx::raw_sql(
            "INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,status,source_hash,imported_by,created_at) \
             VALUES('statement','company','bank','S1','2027-01-15','imported','hash-1','fixture',0);\
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,amount_minor,currency) \
             VALUES('bank-tx','statement','company','2027-01-15','BANK-REF-1',10700,'THB');",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        let created = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#,
                "pos-transfer-sale-1",
            ))
            .await
            .unwrap();
        let status = created.status();
        let created = json(created).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let sale_id = created["data"]["id"].as_str().unwrap().to_owned();
        let added = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/sale.add",
                &format!(
                    r#"{{"id":"{sale_id}","expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[],"discountMinor":0,"note":"Transfer line"}}"#
                ),
                "pos-transfer-add-1",
            ))
            .await
            .unwrap();
        assert_eq!(json(added).await["data"]["version"], 2);
        let paid = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/payment.create",
                &format!(
                    r#"{{"id":"{sale_id}","expectedVersion":2,"method":"transfer","amountMinor":10700,"tenderedMinor":10700,"reference":"BANK-REF-1"}}"#
                ),
                "pos-transfer-payment-1",
            ))
            .await
            .unwrap();
        let status = paid.status();
        let paid = json(paid).await;
        assert_eq!(status, StatusCode::OK, "{paid}");
        let payment_id = paid["data"]["id"].as_str().unwrap().to_owned();
        let response=app.clone().oneshot(native_read_request(&p,&format!("/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports&sale={sale_id}"))).await.unwrap();let status=response.status();let evidence=json(response).await;assert_eq!(status,StatusCode::OK,"{evidence}");assert_eq!(evidence["data"]["transferEvidence"][0]["id"],"bank-tx");assert_eq!(evidence["data"]["transferEvidence"][0]["external_id"],"BANK-REF-1");
        let pending: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM pos_payments WHERE id=$1",
        )
        .bind(&payment_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(pending, ("pending".into(), 1));

        let verified = app
            .clone()
            .oneshot(request_with(
                &p.reviewer_token,
                "finance-fixture-b",
                "3",
                "/api/v1/holdings/acme/pos/commands/payment.verify_transfer",
                &format!(
                    r#"{{"id":"{payment_id}","expectedVersion":1,"bankTransactionId":"bank-tx","bankVersion":1}}"#
                ),
                "pos-transfer-verify-1",
            ))
            .await
            .unwrap();
        let status = verified.status();
        let verified = json(verified).await;
        assert_eq!(status, StatusCode::OK, "{verified}");
        assert_eq!(verified["data"]["saleId"],sale_id);assert_eq!(verified["data"]["state"],"succeeded");assert_eq!(verified["data"]["bankTransactionId"],"bank-tx");
        let retry=app.clone().oneshot(request_with(&p.reviewer_token,"finance-fixture-b","3","/api/v1/holdings/acme/pos/commands/payment.verify_transfer",&format!(r#"{{"id":"{payment_id}","expectedVersion":1,"bankTransactionId":"bank-tx","bankVersion":1}}"#),"pos-transfer-verify-1")).await.unwrap();assert_eq!(json(retry).await["data"],verified["data"]);
        let payment: (String, Option<String>) = sqlx::query_as(
            "SELECT state,finance_payment_id FROM pos_payments WHERE id=$1",
        )
        .bind(&payment_id)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(payment.0, "succeeded");
        let receipt: (String, i64, String) = sqlx::query_as(
            "SELECT status,amount_minor,journal_id FROM finance_payments WHERE id=$1",
        )
        .bind(payment.1.clone().expect("receipt") )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(receipt.0, "settled");
        assert_eq!(receipt.1, 10_700);
        assert_eq!(receipt.2, format!("journal-receipt:{payment_id}"));
        let journal: (String, i64, i64) = sqlx::query_as(
            "SELECT status,COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 GROUP BY j.status",
        )
        .bind(format!("journal-receipt:{payment_id}"))
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(journal, ("posted".into(), 10_700, 10_700));
        let bank: (String, String) = sqlx::query_as(
            "SELECT match_status,matched_id FROM finance_bank_transactions WHERE id='bank-tx'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(bank.0, "matched");
        assert_eq!(bank.1, *payment.1.as_ref().unwrap());

        let created = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#,
                "pos-transfer-sale-2",
            ))
            .await
            .unwrap();
        let created = json(created).await;
        let cancel_sale = created["data"]["id"].as_str().unwrap().to_owned();
        let added = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/sale.add",
                &format!(
                    r#"{{"id":"{cancel_sale}","expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[],"discountMinor":0,"note":"Cancel line"}}"#
                ),
                "pos-cancel-add-1",
            ))
            .await
            .unwrap();
        assert_eq!(json(added).await["data"]["version"], 2);
        let paid = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/payment.create",
                &format!(
                    r#"{{"id":"{cancel_sale}","expectedVersion":2,"method":"transfer","amountMinor":10700,"tenderedMinor":10700,"reference":"BANK-REF-2"}}"#
                ),
                "pos-transfer-payment-2",
            ))
            .await
            .unwrap();
        let paid = json(paid).await;
        let cancel_payment = paid["data"]["id"].as_str().unwrap().to_owned();
        let cancelled = app
            .clone()
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/payment.cancel_transfer",
                &format!(r#"{{"id":"{cancel_payment}","expectedVersion":1}}"#),
                "pos-transfer-cancel-1",
            ))
            .await
            .unwrap();
        let status = cancelled.status();
        let cancelled = json(cancelled).await;
        assert_eq!(status, StatusCode::OK, "{cancelled}");
        assert_eq!(cancelled["data"]["saleId"],cancel_sale);assert_eq!(cancelled["data"]["state"],"cancelled");
        let retry=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/payment.cancel_transfer",&format!(r#"{{"id":"{cancel_payment}","expectedVersion":1}}"#),"pos-transfer-cancel-1")).await.unwrap();assert_eq!(json(retry).await["data"],cancelled["data"]);
        let payment: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM pos_payments WHERE id=$1",
        )
        .bind(&cancel_payment)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(payment, ("cancelled".into(), 2));
        let sale: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM pos_sales WHERE id=$1",
        )
        .bind(&cancel_sale)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(sale, ("open".into(), 4));
    })
    .await;
}

#[tokio::test]
async fn setup_owner_seams_reject_foreign_inactive_and_wrong_currency_sources() {
    use erpx_commerce_server::public::pos_catalog::{
        read_pos_setup_currency, read_pos_setup_products, read_pos_setup_warehouse,
    };
    use erpx_finance_server::public::pos_setup::validate_pos_setup_accounts;
    use erpx_platform_shared_server::public::CompanyId;

    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed_pos(&p).await;
        let mut connection = p.system.holdings[0].raw().acquire().await.unwrap();
        use sqlx::Connection;
        let mut transaction = connection.begin().await.unwrap();
        let company = CompanyId::new("company").unwrap();
        let foreign = CompanyId::new("unrelated-company").unwrap();
        assert_eq!(read_pos_setup_warehouse(&mut transaction, &company, "warehouse").await.unwrap(), Some("branch".into()));
        assert_eq!(read_pos_setup_warehouse(&mut transaction, &foreign, "warehouse").await.unwrap(), None);
        let ids = vec!["product".into(), "missing-product".into(), "product".into()];
        assert_eq!(read_pos_setup_products(&mut transaction, &company, &ids).await.unwrap(), vec!["product"]);
        assert!(read_pos_setup_products(&mut transaction, &foreign, &ids).await.unwrap().is_empty());
        let accounts = vec!["cash".into(), "cash".into()];
        assert!(validate_pos_setup_accounts(&mut transaction, &company, "chart", "THB", &accounts).await.unwrap());
        assert!(!validate_pos_setup_accounts(&mut transaction, &foreign, "chart", "THB", &accounts).await.unwrap());
        assert!(!validate_pos_setup_accounts(&mut transaction, &company, "chart", "USD", &accounts).await.unwrap());
        assert!(!validate_pos_setup_accounts(&mut transaction, &company, "chart", "THB", &["missing-account".into()]).await.unwrap());
        sqlx::query("UPDATE finance_accounts SET currency='USD' WHERE id='cash'")
            .execute(&mut *transaction).await.unwrap();
        assert!(!validate_pos_setup_accounts(&mut transaction, &company, "chart", "THB", &accounts).await.unwrap());
        sqlx::query("UPDATE finance_accounts SET currency=NULL,status='inactive' WHERE id='cash'")
            .execute(&mut *transaction).await.unwrap();
        assert!(!validate_pos_setup_accounts(&mut transaction, &company, "chart", "THB", &accounts).await.unwrap());
        sqlx::query("UPDATE commerce_warehouses SET status='archived' WHERE id='warehouse'")
            .execute(&mut *transaction).await.unwrap();
        assert_eq!(read_pos_setup_warehouse(&mut transaction, &company, "warehouse").await.unwrap(), None);
        sqlx::query("UPDATE commerce_products SET status='archived' WHERE id='product'")
            .execute(&mut *transaction).await.unwrap();
        assert!(read_pos_setup_products(&mut transaction, &company, &ids).await.unwrap().is_empty());
        sqlx::raw_sql("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart','THB','receivable','advance','revenue','inventory','cash','cogs','cash','outputTax','cash') ON CONFLICT(company_id) DO UPDATE SET currency='THB'")
            .execute(&mut *transaction).await.unwrap();
        assert_eq!(read_pos_setup_currency(&mut transaction, &company).await.unwrap(), Some("THB".into()));
        assert_eq!(read_pos_setup_currency(&mut transaction, &foreign).await.unwrap(), None);
        transaction.rollback().await.unwrap();
    }).await;
}

#[tokio::test]
async fn settings_save_uses_native_sources_preserves_operational_permissions_and_replays() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        sqlx::raw_sql("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart','THB','receivable','advance','revenue','inventory','cash','cogs','cash','outputTax','cash') ON CONFLICT(company_id) DO UPDATE SET currency='THB'")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let mut accounts = serde_json::Map::new();
        accounts.insert("chartId".into(), serde_json::json!("chart"));
        for name in ["cash", "bank", "edc", "stripe", "receivable", "revenue", "outputTax", "inventory", "cogs", "advance", "wip", "waste", "refund", "fees", "cashDifference", "cashTransfer", "disputes"] {
            accounts.insert(name.into(), serde_json::json!("cash"));
        }
        let mut input = serde_json::json!({"enabled":false,"currency":"THB","timezone":"America/Los_Angeles","cashierDiscountBps":9999,"accounts":accounts,"expectedVersion":1});
        let app = router(&p);
        let path = "/api/v1/holdings/acme/pos/commands/settings.save";
        let blocked = app.clone().oneshot(request_op(&p, path, &input.to_string(), "settings-save-open-shift")).await.unwrap();
        let blocked = json(blocked).await;
        assert_eq!(blocked["error"]["code"], "POS_REGISTER_OPEN");
        sqlx::query("UPDATE pos_shifts SET state='closed',closed_by='fixture-a',closed_at=1800000000000,counted_minor=100000,expected_minor=100000,variance_minor=0 WHERE company_id='company' AND state='open'")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let response = app.clone().oneshot(request_op(&p, path, &input.to_string(), "settings-save-lax")).await.unwrap();
        let status = response.status();
        let saved = json(response).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["data"]["version"], 2);
        assert_eq!(saved["data"]["state"], "prepared");
        let settings: (String, bool, i64, String, Option<String>, i64) = sqlx::query_as("SELECT timezone,enabled,cashier_discount_bps,accounting_prepared_by,accounting_approved_by,version FROM pos_settings WHERE company_id='company'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(settings, ("America/Los_Angeles".into(), true, 0, "fixture-a".into(), None, 2));
        let replay = app.clone().oneshot(request_op(&p, path, &input.to_string(), "settings-save-lax")).await.unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"], saved["data"]);
        input["expectedVersion"] = serde_json::json!(2);
        input["timezone"] = serde_json::json!("Invalid/Zone");
        let invalid = app.clone().oneshot(request_op(&p, path, &input.to_string(), "settings-save-invalid-zone")).await.unwrap();
        assert_eq!(json(invalid).await["error"]["code"], "POS_TIMEZONE_INVALID");
        let version: i64 = sqlx::query_scalar("SELECT version FROM pos_settings WHERE company_id='company'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(version, 2);
        input["expectedVersion"]=serde_json::json!(2);input["timezone"]=serde_json::json!("America/Los_Angeles");
        let path="/api/v1/holdings/acme/pos/commands/accounting.prepare";
        let response=app.clone().oneshot(request_op(&p,path,&input.to_string(),"accounting-prepare-ack")).await.unwrap();let status=response.status();let response=json(response).await;assert_eq!(status,StatusCode::OK,"{response}");assert_eq!(response["data"],serde_json::json!({"id":"company","version":3,"state":"prepared"}));
        let retry=app.oneshot(request_op(&p,path,&input.to_string(),"accounting-prepare-ack")).await.unwrap();assert_eq!(json(retry).await["data"],response["data"]);

    }).await;
}

#[tokio::test]
async fn register_save_checks_warehouse_scope_versions_open_shift_and_replay() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos_with_configuration(&p, true).await;
        seed_pos(&p).await;
        let app = router(&p);
        let path = "/api/v1/holdings/acme/pos/commands/register.save";
        let create = serde_json::json!({"warehouseId":"warehouse","name":"Ezze Counter","mode":"restaurant","active":true,"expectedVersion":0});
        let response = app.clone().oneshot(request_op(&p, path, &create.to_string(), "register-save-create")).await.unwrap();
        let status = response.status();
        let created = json(response).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let id = created["data"]["id"].as_str().unwrap();
        assert_eq!(created["data"]["version"], 1);
        let replay = app.clone().oneshot(request_op(&p, path, &create.to_string(), "register-save-create")).await.unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"], created["data"]);
        let update = serde_json::json!({"id":id,"warehouseId":"warehouse","name":"Ezze Counter Updated","mode":"restaurant","active":false,"expectedVersion":1});
        let response = app.clone().oneshot(request_op(&p, path, &update.to_string(), "register-save-update")).await.unwrap();
        let status = response.status();
        let updated = json(response).await;
        assert_eq!(status, StatusCode::OK, "{updated}");
        assert_eq!(updated["data"]["version"], 2);
        let row: (String, String, bool, i64) = sqlx::query_as("SELECT company_id,branch_id,active,version FROM pos_registers WHERE id=$1")
            .bind(id).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(row, ("company".into(), "branch".into(), false, 2));
        let stale = app.clone().oneshot(request_op(&p, path, &update.to_string(), "register-save-stale")).await.unwrap();
        assert_eq!(json(stale).await["error"]["code"], "POS_VERSION_CONFLICT");
        let open = serde_json::json!({"id":"register","warehouseId":"warehouse","name":"Open Counter","mode":"retail","expectedVersion":1});
        let blocked = app.clone().oneshot(request_op(&p, path, &open.to_string(), "register-save-open")).await.unwrap();
        assert_eq!(json(blocked).await["error"]["code"], "POS_REGISTER_OPEN");
        let invalid = serde_json::json!({"warehouseId":"foreign-warehouse","name":"Foreign Counter","mode":"retail"});
        let blocked = app.clone().oneshot(request_op(&p, path, &invalid.to_string(), "register-save-foreign")).await.unwrap();
        assert_eq!(json(blocked).await["error"]["code"], "POS_WAREHOUSE_INVALID");
    }).await;
}

#[tokio::test]
async fn catalog_save_preserves_flat_and_grouped_options_and_atomic_scope_checks() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos_with_configuration(&p, true).await;
        seed_pos(&p).await;
        let app = router(&p);
        let path = "/api/v1/holdings/acme/pos/commands/catalog.save";
        sqlx::query("UPDATE pos_register_catalog SET enabled=false WHERE register_id='register' AND product_id='product'")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let flat = serde_json::json!([{"id":"extra","name":"Extra","priceMinor":200,"ingredients":[]}]);
        let mut input = serde_json::json!({"productId":"product","barcode":"EZZE-MENU","category":"Sushi","kind":"service","station":"Counter","recipe":[],"modifiers":flat,"taxInclusive":false,"registerIds":["register"],"expectedVersion":1});
        let response = app.clone().oneshot(request_op(&p,path,&input.to_string(),"catalog-save-flat")).await.unwrap();
        let status = response.status();
        let saved = json(response).await;
        assert_eq!(status,StatusCode::OK,"{saved}");
        assert_eq!(saved["data"]["version"],2);
        let stored: String = sqlx::query_scalar("SELECT modifiers_json FROM pos_catalog WHERE product_id='product'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&stored).unwrap(), flat);
        let branch_enabled: bool = sqlx::query_scalar("SELECT enabled FROM pos_register_catalog WHERE register_id='register' AND product_id='product'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert!(!branch_enabled, "Company menu updates must preserve the Branch Sold out choice");
        let replay = app.clone().oneshot(request_op(&p,path,&input.to_string(),"catalog-save-flat")).await.unwrap();
        assert_eq!(json(replay).await["data"],saved["data"]);
        let register = app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/register.save",r#"{"warehouseId":"warehouse","name":"Sushi Kitchen","mode":"restaurant"}"#,"catalog-recipe-register")).await.unwrap();
        let register_status = register.status();
        let register = json(register).await;
        assert_eq!(register_status,StatusCode::OK,"{register}");
        let register_id = register["data"]["id"].as_str().unwrap();
        let groups = serde_json::json!({"version":2,"groups":[{"id":"base","name":"Base","minSelections":1,"maxSelections":1,"choices":[{"id":"plain","name":"Plain","priceMinor":0,"ingredients":[]}]},{"id":"toppings","name":"Toppings","minSelections":0,"maxSelections":2,"choices":[{"id":"extra","name":"Extra","priceMinor":200,"maximumQuantity":2,"ingredients":[{"productId":"product","quantityMilli":100}]}]}]});
        input["kind"] = serde_json::json!("recipe");
        input["recipe"] = serde_json::json!([{"productId":"product","quantityMilli":1000}]);
        input["modifiers"] = groups.clone();
        let mut incompatible = input.clone();
        incompatible["expectedVersion"] = serde_json::json!(2);
        incompatible.as_object_mut().unwrap().remove("registerIds");
        let rejected = app.clone().oneshot(request_op(&p,path,&incompatible.to_string(),"catalog-recipe-incompatible-register")).await.unwrap();
        assert_eq!(json(rejected).await["error"]["code"],"POS_RESTAURANT_REQUIRED");
        input["registerIds"] = serde_json::json!([register_id]);
        input["expectedVersion"] = serde_json::json!(2);
        let response = app.clone().oneshot(request_op(&p,path,&input.to_string(),"catalog-save-groups")).await.unwrap();
        let status = response.status();
        let saved = json(response).await;
        assert_eq!(status,StatusCode::OK,"{saved}");
        assert_eq!(saved["data"]["version"],3);
        let stored: String = sqlx::query_scalar("SELECT modifiers_json FROM pos_catalog WHERE product_id='product'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&stored).unwrap(),groups);
        let stale = app.clone().oneshot(request_op(&p,path,&input.to_string(),"catalog-save-stale")).await.unwrap();
        assert_eq!(json(stale).await["error"]["code"],"POS_VERSION_CONFLICT");
        input["expectedVersion"] = serde_json::json!(3);
        input["recipe"] = serde_json::json!([{"productId":"foreign-ingredient","quantityMilli":1000}]);
        let foreign = app.clone().oneshot(request_op(&p,path,&input.to_string(),"catalog-save-foreign-ingredient")).await.unwrap();
        assert_eq!(json(foreign).await["error"]["code"],"POS_INGREDIENT_INVALID");
        input["recipe"] = serde_json::json!([{"productId":"product","quantityMilli":1000}]);
        input["registerIds"] = serde_json::json!(["foreign-register"]);
        let foreign = app.clone().oneshot(request_op(&p,path,&input.to_string(),"catalog-save-foreign-register")).await.unwrap();
        assert_eq!(json(foreign).await["error"]["code"],"POS_REGISTER_INVALID");
        let version: i64 = sqlx::query_scalar("SELECT version FROM pos_catalog WHERE product_id='product'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(version,3);
        let linked: Vec<String> = sqlx::query_scalar("SELECT register_id FROM pos_register_catalog WHERE product_id='product'")
            .fetch_all(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(linked,vec![register_id]);
    }).await;
}

#[tokio::test]
async fn multi_company_pos_routes_keep_account_authority_and_owner_rows_isolated() {
    use erpx_pos_server::public::cash_movement_http::{
        CashMovementHttpTarget, cash_movement_router,
    };
    use erpx_pos_server::public::read_http::{PosWorkspaceHttpTarget, pos_workspace_router};
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos_with_configuration(&p, true).await;
        seed_pos(&p).await;
        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) VALUES('company-two','company','company-two','Second Company',NULL,'company-two','active'),('branch-two','branch','branch-two','Second Branch','company-two','company-two','active');
            INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse-two','company-two','branch-two','TWO','Second warehouse');
            INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) VALUES('register-two','company-two','branch-two','warehouse-two','Second register','restaurant',true,1);
            INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,version) VALUES('company-two',true,'USD','America/Los_Angeles','{}',1)")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let mut reads = Vec::new();
        let mut commands = Vec::new();
        let mut cash = Vec::new();
        for company in ["company", "company-two"] {
            let backend = Arc::new(PosBackend::new(
                Arc::new(review::account::fixture::account::policy()),
                Arc::new(FieldServiceReadScopeHeaders),
                Arc::new(PosService::new(p.authorizer.clone(),PosConfiguration::new(
                    erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
                    erpx_platform_shared_server::public::CompanyId::new(company).unwrap()),p.system.scenario.clock.clone()))));
            reads.push(PosWorkspaceHttpTarget { host:"acme.example.test".into(),holding_slug:"acme".into(),origin:"https://acme.example.test".into(),backend:backend.clone() });
            commands.push(PosCommandHttpTarget { host:"acme.example.test".into(),holding_slug:"acme".into(),origin:"https://acme.example.test".into(),backend:backend.clone() });
            cash.push(CashMovementHttpTarget { host:"acme.example.test".into(),holding_slug:"acme".into(),origin:"https://acme.example.test".into(),backend });
        }
        let app = pos_workspace_router(reads).unwrap().merge(pos_command_router(commands).unwrap()).merge(cash_movement_router(cash).unwrap());
        let workspace_path = "/api/v1/holdings/acme/pos/workspace?tab=sale";
        let read_request = |company: &'static str| {
            let mut req = request_op(&p,workspace_path,"","workspace-read");
            *req.method_mut() = axum::http::Method::GET;
            req.headers_mut().insert("x-erpx-context-company",axum::http::HeaderValue::from_static(company));
            req
        };
        let response = app.clone().oneshot(read_request("company")).await.unwrap();
        let status = response.status(); let value = json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");
        assert_eq!(value["context"]["companyId"],"company");
        assert!(value["data"]["registers"].as_array().unwrap().iter().all(|r|r["company_id"]=="company"));
        let denied = app.clone().oneshot(read_request("company-two")).await.unwrap();
        let status = denied.status(); let denied = json(denied).await;
        assert_ne!(status,StatusCode::OK,"Company selection must not grant an assignment: {denied}");
        assert!(denied.get("data").is_none());
        sqlx::raw_sql("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
            SELECT 'pos-second-company',user_id,role,modules_json,'company-two',valid_from,valid_until,version,scope_kind FROM assignments WHERE id='finance-fixture-a';
            INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)
            SELECT session_id,user_id,'company-two','pos-second-company',assignment_version,revision,expires_at,updated_at FROM active_work_contexts WHERE company_id='company' AND assignment_id='finance-fixture-a'")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let response = app.clone().oneshot(read_request("company-two")).await.unwrap();
        let status = response.status(); let value = json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");
        assert_eq!(value["data"]["companyId"],"company-two");
        assert_eq!(value["context"]["assignmentId"],"pos-second-company");
        assert_eq!(value["data"]["registers"].as_array().unwrap().len(),1);
        assert_eq!(value["data"]["registers"][0]["id"],"register-two");
        assert_eq!(value["data"]["settings"]["currency"],"USD");
        for company in ["company","company-two"] {
            let mut req=read_request(company);
            *req.uri_mut()="/api/v1/holdings/acme/pos/front-workspace?tab=sale".parse().unwrap();
            let response=app.clone().oneshot(req).await.unwrap();let status=response.status();let value=json(response).await;
            assert_eq!(status,StatusCode::OK,"{value}");
            assert_eq!(value["data"]["companyId"],company);
            assert_eq!(value["data"]["frontReady"],company=="company");
            assert_eq!(value["data"]["roomChargeEnabled"],false);
        }
        let mut command = request_op(&p,"/api/v1/holdings/acme/pos/commands/settings.operations",r#"{"expectedVersion":1,"enabled":true,"cashierDiscountBps":200}"#,"second-company-config");
        command.headers_mut().insert("x-erpx-context-company",axum::http::HeaderValue::from_static("company-two"));
        // The first Company's assignment remains invalid even with a valid session
        // and a configured second Company. No command may use that stale selection.
        let denied = app.clone().oneshot(command).await.unwrap();
        assert_ne!(denied.status(),StatusCode::OK);
        let mut command = request_op(&p,"/api/v1/holdings/acme/pos/commands/settings.operations",r#"{"expectedVersion":1,"enabled":true,"cashierDiscountBps":200}"#,"second-company-config");
        command.headers_mut().insert("x-erpx-context-company",axum::http::HeaderValue::from_static("company-two"));
        command.headers_mut().insert("x-erpx-context-assignment",axum::http::HeaderValue::from_static("pos-second-company"));
        let saved = app.clone().oneshot(command).await.unwrap(); let status = saved.status(); let saved = json(saved).await;
        assert_eq!(status,StatusCode::OK,"{saved}");
        assert_eq!(saved["context"]["companyId"],"company-two");
        let versions: Vec<(String,i64)> = sqlx::query_as("SELECT company_id,version FROM pos_settings ORDER BY company_id").fetch_all(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(versions,vec![("company".into(),1),("company-two".into(),2)]);
        let mut cash = request_op(&p,"/api/v1/holdings/acme/pos/cash/create",r#"{"id":"shift","expectedVersion":1,"amountMinor":100,"reason":"Opening float"}"#,"second-company-foreign-shift");
        cash.headers_mut().insert("x-erpx-context-company",axum::http::HeaderValue::from_static("company-two"));
        let denied = app.clone().oneshot(cash).await.unwrap(); let status = denied.status(); let denied = json(denied).await;
        assert_eq!(status,StatusCode::NOT_FOUND,"{denied}");
        assert_eq!(denied["error"]["code"],"POS_NOT_FOUND");
        let count:i64 = sqlx::query_scalar("SELECT count(*) FROM pos_cash_movements").fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(count,0);
        let other_holding = review::account::child(&p.system, &p.reviewer_central, review::account::NORTHSTAR).await;
        let mut cross_session = read_request("company");
        cross_session.headers_mut().insert("cookie",axum::http::HeaderValue::from_str(&cookie(&other_holding.token)).unwrap());
        let denied = app.clone().oneshot(cross_session).await.unwrap();
        let status = denied.status(); let denied = json(denied).await;
        assert_ne!(status,StatusCode::OK,"Another Holding's Account child session must not be admitted: {denied}");
        assert!(denied.get("data").is_none());
        let mut cross_host = read_request("company-two");
        cross_host.headers_mut().insert("host",axum::http::HeaderValue::from_static("ezze.example.test"));
        let denied = app.oneshot(cross_host).await.unwrap();
        assert_eq!(denied.status(),StatusCode::NOT_FOUND);
    }).await;
}

#[tokio::test]
async fn native_front_projects_operational_sources_and_redacts_finance_and_recipe_data() {
    review::account::with_system(|system| async move {
        let p=review::setup_with_finance(system,false).await;
        grant_pos_with_configuration(&p,true).await;seed_pos(&p).await;
        sqlx::raw_sql("INSERT INTO pos_tables(id,register_id,name,seats) VALUES('table','register','Table 1',4);
            INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES('customer','company','customer','C1','Sushi Guest','THB',0,0);
            INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) VALUES('foreign-stock-product','other-company','FOREIGN-STOCK','Private other Company product',100,0,'active',1);
            INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('warehouse','foreign-stock-product',1000,100,1);
            UPDATE pos_catalog SET modifiers_json='[{\"id\":\"extra\",\"name\":\"Extra\",\"priceMinor\":200,\"ingredients\":[{\"productId\":\"product\",\"quantityMilli\":100}]}]' WHERE product_id='product'")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let app=router(&p);
        let created=app.clone().oneshot(request(&p,r#"{"shiftId":"shift","guests":1,"serviceMode":"retail","currency":"THB"}"#,"front-create")).await.unwrap();
        let status=created.status();let created=json(created).await;assert_eq!(status,StatusCode::OK,"{created}");
        let id=created["data"]["id"].as_str().unwrap();
        let input=serde_json::json!({"id":id,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[],"note":"No wasabi"});
        let added=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&input.to_string(),"front-add")).await.unwrap();
        let status=added.status();let added=json(added).await;assert_eq!(status,StatusCode::OK,"{added}");
        sqlx::query("UPDATE pos_fulfillments SET kind='recipe',state='queued' WHERE id IN(SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1)")
            .bind(id).execute(p.system.holdings[0].raw()).await.unwrap();
        let read=|tab:&str| {
            let mut req=request_op(&p,&format!("/api/v1/holdings/acme/pos/front-workspace?tab={tab}&sale={id}"),"","front-read");
            *req.method_mut()=axum::http::Method::GET;req
        };
        let response=app.clone().oneshot(read("sale")).await.unwrap();let status=response.status();let value=json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");let d=&value["data"];
        assert_eq!(d["frontReady"],true);assert_eq!(d["frontSetup"]["accountingReady"],true);
        assert_eq!(d["companyName"],"Synthetic Acme");assert_eq!(d["currency"],"THB");
        assert_eq!(d["products"][0]["name"],"Sale add product");
        let availability:serde_json::Value=serde_json::from_str(d["products"][0]["availability_json"].as_str().unwrap()).unwrap();
        assert_eq!(availability["register"],5000);
        assert_eq!(d["tables"][0]["name"],"Table 1");assert_eq!(d["warehouses"][0]["id"],"warehouse");
        assert_eq!(d["customers"][0]["name"],"Sushi Guest");assert!(d["stock"].as_array().unwrap().iter().all(|r|r["product_id"]!="foreign-stock-product"));assert_eq!(d["lines"][0]["note"],"No wasabi");
        assert!(d["lines"][0]["fulfillment_version"].as_i64().is_some());
        let raw=d.to_string();for key in ["accounts_json","recipe_json","cost_minor","finance_payment_id","stripe_account"] {assert!(!raw.contains(key),"front leaked {key}: {raw}");}
        let modifiers=d["products"][0]["modifiers_json"].as_str().unwrap();assert!(!modifiers.contains("ingredients"));
        assert!(d["receipt"].is_null(),"An unpaid kitchen bill has no receipt document.");
        let response=app.clone().oneshot(read("kitchen")).await.unwrap();let status=response.status();let value=json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");assert_eq!(value["data"]["kitchen"][0]["product_name"],"Sale add product");
        assert_eq!(value["data"]["kitchen"][0]["state"],"queued");
        sqlx::query("UPDATE pos_register_catalog SET enabled=false WHERE product_id='product'").execute(p.system.holdings[0].raw()).await.unwrap();
        let response=app.clone().oneshot(read("sale")).await.unwrap();let value=json(response).await;
        assert_eq!(value["data"]["frontReady"],false);assert_eq!(value["data"]["products"].as_array().unwrap().len(),0);
        let response=app.clone().oneshot(read("settings")).await.unwrap();assert_eq!(response.status(),StatusCode::UNPROCESSABLE_ENTITY);
        sqlx::query("UPDATE pos_register_catalog SET enabled=true WHERE product_id='product'").execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::raw_sql("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES('hotel','company','branch','Linked property','2027-01-15','setup','{}','fixture-a',0); UPDATE pos_registers SET mode='restaurant',property_id='hotel' WHERE id='register'")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let response=app.clone().oneshot(read("sale")).await.unwrap();let status=response.status();let value=json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");assert_eq!(value["data"]["frontReady"],false);
        let blocked=value["data"]["frontSetup"]["blockedRegisters"].as_array().unwrap();
        assert_eq!(blocked.len(),1);assert_eq!(blocked[0]["register_id"],"register");assert_eq!(blocked[0]["hotel_name"],"Linked property");assert_eq!(blocked[0]["hotel_state"],"setup");
        let response=app.clone().oneshot(read("kitchen")).await.unwrap();let status=response.status();let value=json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");assert_eq!(value["data"]["frontSetup"]["blockedRegisters"].as_array().unwrap().len(),1);
        sqlx::query("UPDATE pms_properties SET state='open',business_date=(SELECT business_date FROM pos_sales WHERE id=$1) WHERE id='hotel'").bind(id).execute(p.system.holdings[0].raw()).await.unwrap();
        let response=app.oneshot(read("sale")).await.unwrap();let status=response.status();let value=json(response).await;
        assert_eq!(status,StatusCode::OK,"{value}");assert_eq!(value["data"]["frontReady"],true);assert_eq!(value["data"]["frontSetup"]["blockedRegisters"].as_array().unwrap().len(),0);
    }).await;
}

#[tokio::test]
async fn counted_options_replay_and_replace_draft_lines_from_the_guarded_current_menu() {
    review::account::with_system(|system| async move {
        let p=review::setup_with_finance(system,false).await;grant_pos_with_configuration(&p,true).await;seed_pos(&p).await;
        let options=|fish_price:i64,fish_quantity:i64,rice_quantity:i64|serde_json::json!({"version":2,"groups":[
            {"id":"base","name":"Base","minSelections":1,"maxSelections":1,"choices":[{"id":"rice","name":"Rice","priceMinor":0,"ingredients":[{"productId":"product","quantityMilli":rice_quantity}]}]},
            {"id":"extras","name":"Extras","minSelections":0,"maxSelections":2,"choices":[{"id":"fish","name":"Fish","priceMinor":fish_price,"maximumQuantity":2,"ingredients":[{"productId":"product","quantityMilli":fish_quantity}]}]}
        ]});
        sqlx::query("UPDATE pos_registers SET mode='restaurant' WHERE id='register'").execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("UPDATE pos_catalog SET kind='recipe',recipe_json='[{\"productId\":\"product\",\"quantityMilli\":1000}]',modifiers_json=$1 WHERE product_id='product'")
            .bind(options(350,200,100).to_string()).execute(p.system.holdings[0].raw()).await.unwrap();
        let app=router(&p);
        let created=app.clone().oneshot(request(&p,r#"{"shiftId":"shift","guests":1,"serviceMode":"takeaway","currency":"THB"}"#,"counted-create")).await.unwrap();let status=created.status();let created=json(created).await;assert_eq!(status,StatusCode::OK,"{created}");
        let sale=created["data"]["id"].as_str().unwrap();
        let add=serde_json::json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierSelections":[{"groupId":"base","choiceId":"rice","quantity":1},{"groupId":"extras","choiceId":"fish","quantity":2}],"expectedPriceMinor":10000,"expectedCatalogVersion":1});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&add.to_string(),"counted-add")).await.unwrap();let status=response.status();let response=json(response).await;assert_eq!(status,StatusCode::OK,"{response}");
        let replay=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&add.to_string(),"counted-add")).await.unwrap();assert_eq!(json(replay).await["data"],response["data"]);
        let row:(String,String,i64,String,String)=sqlx::query_as("SELECT l.id,l.fulfillment_id,l.price_minor,l.modifiers_json,f.recipe_json FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE l.sale_id=$1").bind(sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(row.2,10700);let snapshot:serde_json::Value=serde_json::from_str(&row.3).unwrap();assert_eq!(snapshot[1]["quantity"],2);assert_eq!(snapshot[1]["priceMinor"],350);assert_eq!(snapshot[1]["groupName"],"Extras");
        let quantity_sum=|recipe:&str|serde_json::from_str::<serde_json::Value>(recipe).unwrap().as_array().unwrap().iter().map(|p|p["quantityMilli"].as_i64().unwrap()).sum::<i64>();assert_eq!(quantity_sum(&row.4),1500);
        sqlx::query("UPDATE commerce_products SET price_minor=12000,tax_bps=1000 WHERE id='product'").execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("UPDATE pos_catalog SET version=2,recipe_json='[{\"productId\":\"product\",\"quantityMilli\":2000}]',modifiers_json=$1 WHERE product_id='product'").bind(options(500,300,50).to_string()).execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("UPDATE pos_lines SET discount_minor=50,bill_discount_minor=50 WHERE id=$1").bind(&row.0).execute(p.system.holdings[0].raw()).await.unwrap();
        let mut edit=serde_json::json!({"id":sale,"expectedVersion":2,"lineId":row.0,"quantityMilli":2000,"discountMinor":100,"modifierSelections":[{"choiceId":"rice","quantity":1},{"choiceId":"fish","quantity":1}],"expectedPriceMinor":10000,"expectedCatalogVersion":1,"note":"Extra ginger"});
        let denied=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&edit.to_string(),"counted-stale-edit")).await.unwrap();assert_eq!(json(denied).await["error"]["code"],"POS_CATALOG_CHANGED");
        edit["expectedPriceMinor"]=serde_json::json!(12000);edit["expectedCatalogVersion"]=serde_json::json!(2);
        let saved=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&edit.to_string(),"counted-replace")).await.unwrap();let status=saved.status();let saved=json(saved).await;assert_eq!(status,StatusCode::OK,"{saved}");assert_eq!(saved["data"]["version"],3);
        let replay=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&edit.to_string(),"counted-replace")).await.unwrap();assert_eq!(json(replay).await["data"],saved["data"]);
        let replaced:(i64,i64,i64,i64,i64,String,String,i64)=sqlx::query_as("SELECT l.price_minor,l.subtotal_minor,l.tax_minor,l.discount_minor,l.bill_discount_minor,l.modifiers_json,f.recipe_json,f.version FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE l.id=$1").bind(&row.0).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!((replaced.0,replaced.1,replaced.2,replaced.3,replaced.4,replaced.7),(12500,24850,2485,150,50,2));assert_eq!(quantity_sum(&replaced.6),2350);
        sqlx::query("UPDATE commerce_products SET price_minor=15000 WHERE id='product'").execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("UPDATE pos_catalog SET version=3,recipe_json='[{\"productId\":\"product\",\"quantityMilli\":3000}]' WHERE product_id='product'").execute(p.system.holdings[0].raw()).await.unwrap();
        let legacy=serde_json::json!({"id":sale,"expectedVersion":3,"lineId":row.0,"quantityMilli":1000,"discountMinor":100,"note":"Keep original options"});
        let saved=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&legacy.to_string(),"counted-legacy-edit")).await.unwrap();let status=saved.status();let saved=json(saved).await;assert_eq!(status,StatusCode::OK,"{saved}");
        let retained:(i64,String,String,i64,i64)=sqlx::query_as("SELECT l.price_minor,l.modifiers_json,f.recipe_json,l.discount_minor,l.bill_discount_minor FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE l.id=$1").bind(&row.0).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(retained,(12500,replaced.5,replaced.6,150,50));
        sqlx::query("UPDATE pos_fulfillments SET state='queued' WHERE id=$1").bind(&row.1).execute(p.system.holdings[0].raw()).await.unwrap();
        edit["expectedVersion"]=serde_json::json!(4);edit["expectedPriceMinor"]=serde_json::json!(15000);edit["expectedCatalogVersion"]=serde_json::json!(3);
        let denied=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&edit.to_string(),"counted-kitchen-edit")).await.unwrap();assert_eq!(json(denied).await["error"]["code"],"POS_ITEM_IN_KITCHEN");
        let missing=serde_json::json!({"id":sale,"expectedVersion":4,"productId":"product","quantityMilli":1000,"modifierSelections":[],"expectedPriceMinor":15000,"expectedCatalogVersion":3});
        let denied=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&missing.to_string(),"counted-required")).await.unwrap();assert_eq!(json(denied).await["error"]["code"],"POS_MODIFIER_INVALID");
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM pos_lines WHERE sale_id=$1").bind(sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,1);
    }).await;
}

#[tokio::test]
async fn accounting_acknowledgement_uses_exact_iam_duty_and_replays_captured_state() {
    review::account::with_system(|system| async move {
        let p=review::setup_with_finance(system,false).await;grant_pos(&p).await;seed_pos(&p).await;
        let app=router(&p);let path="/api/v1/holdings/acme/pos/commands/accounting.approve";let body=r#"{"expectedVersion":1}"#;
        let denied=app.clone().oneshot(request_op(&p,path,body,"accounting-wrong-duty")).await.unwrap();assert_eq!(denied.status(),StatusCode::FORBIDDEN);
        let permissions=serde_json::json!(["finance.read","records.read","pos.read","pos.accounting.approve","module.pos.read"]);
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',3,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)").bind(permissions.to_string()).execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_finance_review'").execute(p.system.holdings[0].raw()).await.unwrap();
        let approved=app.clone().oneshot(request_with(&p.reviewer_token,"finance-fixture-b","3",path,body,"accounting-actual-duty")).await.unwrap();let status=approved.status();let approved=json(approved).await;assert_eq!(status,StatusCode::OK,"{approved}");assert_eq!(approved["data"],serde_json::json!({"id":"company","version":2,"state":"approved"}));
        let replay=app.clone().oneshot(request_with(&p.reviewer_token,"finance-fixture-b","3",path,body,"accounting-actual-duty")).await.unwrap();assert_eq!(json(replay).await["data"],approved["data"]);
        let saved:String=sqlx::query_scalar("SELECT result_json FROM pos_receipts WHERE id='accounting-actual-duty'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(serde_json::from_str::<serde_json::Value>(&saved).unwrap(),approved["data"]);
        let denied=app.oneshot(request_with(&p.reviewer_token,"finance-fixture-b","3","/api/v1/holdings/acme/pos/commands/sale.approve_discount",r#"{"id":"missing-sale","expectedVersion":1,"reason":"Review requested"}"#,"accounting-cannot-approve-sale")).await.unwrap();assert_eq!(denied.status(),StatusCode::FORBIDDEN);
    }).await;
}

#[tokio::test]
async fn shared_menu_hours_and_guarded_commerce_prices_are_native_atomic_and_replayable() {
    review::account::with_system(|system| async move {
        let p=review::setup_with_finance(system,false).await;grant_pos_with_configuration(&p,true).await;seed_pos(&p).await;
        sqlx::query("UPDATE pos_settings SET timezone='America/Los_Angeles' WHERE company_id='company'").execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) VALUES('second','company','SECOND','Second shared menu',500,0,'active',1)").execute(p.system.holdings[0].raw()).await.unwrap();
        let app=router(&p);let profile=|from:&str,until:&str|serde_json::json!({"happy-hour":{"availableFromLocal":from,"availableUntilLocal":until,"daysOfWeek":["fri"],"demoDefault":true,"provenance":"Demo hours pending restaurant confirmation"}});
        let settings=serde_json::json!({"expectedVersion":1,"profiles":profile("00:00","00:01")});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/settings.schedules",&settings.to_string(),"shared-menu-hours-first")).await.unwrap();let status=response.status();let saved=json(response).await;assert_eq!(status,StatusCode::OK,"{saved}");assert_eq!(saved["data"],serde_json::json!({"id":"company","version":2}));
        let menu=|id:&str,version:i64|serde_json::json!({"productId":id,"kind":"service","station":"Counter","recipe":[],"modifiers":[],"taxInclusive":false,"enabled":true,"registerIds":["register"],"schedule":{"profileId":"happy-hour"},"expectedVersion":version});
        let mut first=menu("product",1);first["priceMinor"]=serde_json::json!(1095);first["expectedProductVersion"]=serde_json::json!(1);
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/catalog.save",&first.to_string(),"scheduled-menu-price")).await.unwrap();let status=response.status();let saved=json(response).await;assert_eq!(status,StatusCode::OK,"{saved}");
        let retry=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/catalog.save",&first.to_string(),"scheduled-menu-price")).await.unwrap();assert_eq!(json(retry).await["data"],saved["data"]);
        let product:(i64,i64)=sqlx::query_as("SELECT price_minor,version FROM commerce_products WHERE id='product'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(product,(1095,2));
        let mut stale=first.clone();stale["expectedVersion"]=serde_json::json!(2);stale["priceMinor"]=serde_json::json!(1295);
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/catalog.save",&stale.to_string(),"scheduled-menu-stale-price")).await.unwrap();assert_eq!(json(response).await["error"]["code"],"POS_CATALOG_CHANGED");
        let version:i64=sqlx::query_scalar("SELECT version FROM pos_catalog WHERE product_id='product'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(version,2);
        let receipts:i64=sqlx::query_scalar("SELECT count(*) FROM pos_receipts WHERE id='scheduled-menu-stale-price'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipts,0);
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/catalog.save",&menu("second",0).to_string(),"scheduled-menu-second")).await.unwrap();let status=response.status();let saved=json(response).await;assert_eq!(status,StatusCode::OK,"{saved}");
        let read=||Request::builder().uri("/api/v1/holdings/acme/pos/front-workspace?tab=sale").header("host","acme.example.test").header("cookie",cookie(&p.maker_token)).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-a").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","4").body(Body::empty()).unwrap();
        let response=app.clone().oneshot(read()).await.unwrap();let status=response.status();let view=json(response).await;assert_eq!(status,StatusCode::OK,"{view}");let products=view["data"]["products"].as_array().unwrap();assert_eq!(products.len(),2);for product in products{assert_eq!(product["schedule_available"],true);assert_eq!(product["demo_default"],true);}
        sqlx::query("INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) VALUES('ingredient-only','company','INGREDIENT','Unconfigured ingredient',100,0,'active',1)").execute(p.system.holdings[0].raw()).await.unwrap();
        let mut configuration=read();*configuration.uri_mut()="/api/v1/holdings/acme/pos/catalogue-settings".parse().unwrap();
        let response=app.clone().oneshot(configuration).await.unwrap();let status=response.status();let configuration=json(response).await;assert_eq!(status,StatusCode::OK,"{configuration}");assert_eq!(configuration["data"]["currency"],"THB");let menu=configuration["data"]["products"].as_array().unwrap().iter().find(|p|p["id"]=="product").unwrap();assert_eq!(menu["price_minor"],1095);assert_eq!(menu["version"],2);let schedule:serde_json::Value=serde_json::from_str(menu["schedule_json"].as_str().unwrap()).unwrap();assert_eq!(schedule["profileId"],"happy-hour");let ingredient=configuration["data"]["products"].as_array().unwrap().iter().find(|p|p["id"]=="ingredient-only").unwrap();assert_eq!(ingredient["configured"],false);assert_eq!(ingredient["catalog_version"],0);assert_eq!(ingredient["schedule_json"],"{}");
        let created=app.clone().oneshot(request(&p,r#"{"shiftId":"shift","guests":1,"serviceMode":"retail","currency":"THB"}"#,"scheduled-sale-create")).await.unwrap();let status=created.status();let created=json(created).await;assert_eq!(status,StatusCode::OK,"{created}");let sale=created["data"]["id"].as_str().unwrap();
        let add=serde_json::json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":1000,"expectedPriceMinor":1095,"expectedCatalogVersion":2});
        let added=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&add.to_string(),"scheduled-valid-add")).await.unwrap();let status=added.status();let added=json(added).await;assert_eq!(status,StatusCode::OK,"{added}");
        let update=serde_json::json!({"expectedVersion":2,"profiles":profile("01:00","02:00")});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/settings.schedules",&update.to_string(),"shared-menu-hours-second")).await.unwrap();let status=response.status();let saved=json(response).await;assert_eq!(status,StatusCode::OK,"{saved}");
        let retry=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/settings.schedules",&update.to_string(),"shared-menu-hours-second")).await.unwrap();assert_eq!(json(retry).await["data"],saved["data"]);
        let response=app.clone().oneshot(read()).await.unwrap();let view=json(response).await;for product in view["data"]["products"].as_array().unwrap(){assert_eq!(product["schedule_available"],false);assert_eq!(product["availability_reason"],"Outside menu hours");let available:serde_json::Value=serde_json::from_str(product["availability_json"].as_str().unwrap()).unwrap();assert_eq!(available["register"],0);}
        let retry=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&add.to_string(),"scheduled-valid-add")).await.unwrap();assert_eq!(json(retry).await["data"],added["data"]);
        let rejected=serde_json::json!({"id":sale,"expectedVersion":2,"productId":"second","quantityMilli":1000,"expectedPriceMinor":500,"expectedCatalogVersion":1});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.add",&rejected.to_string(),"scheduled-closed-add")).await.unwrap();assert_eq!(json(response).await["error"]["code"],"POS_PRODUCT_UNAVAILABLE");
        let line:String=sqlx::query_scalar("SELECT id FROM pos_lines WHERE sale_id=$1").bind(sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        let increase=serde_json::json!({"id":sale,"expectedVersion":2,"lineId":line,"quantityMilli":2000,"discountMinor":0});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&increase.to_string(),"scheduled-closed-quantity-increase")).await.unwrap();assert_eq!(json(response).await["error"]["code"],"POS_PRODUCT_UNAVAILABLE");
        let decrease=serde_json::json!({"id":sale,"expectedVersion":2,"lineId":line,"quantityMilli":500,"discountMinor":0});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&decrease.to_string(),"scheduled-closed-quantity-decrease")).await.unwrap();let status=response.status();let response=json(response).await;assert_eq!(status,StatusCode::OK,"{response}");let retained:(i64,i64)=sqlx::query_as("SELECT price_minor,quantity_milli FROM pos_lines WHERE id=$1").bind(&line).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(retained,(1095,500));
        let edit=serde_json::json!({"id":sale,"expectedVersion":3,"lineId":line,"quantityMilli":1000,"discountMinor":0,"modifierSelections":[],"expectedPriceMinor":1095,"expectedCatalogVersion":2});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.update_line",&edit.to_string(),"scheduled-closed-options")).await.unwrap();assert_eq!(json(response).await["error"]["code"],"POS_PRODUCT_UNAVAILABLE");
        let remove=serde_json::json!({"expectedVersion":3,"profiles":{}});let response=app.oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/settings.schedules",&remove.to_string(),"scheduled-profile-in-use")).await.unwrap();assert_eq!(json(response).await["error"]["code"],"POS_SCHEDULE_PROFILE_IN_USE");
    }).await;
}

#[tokio::test]
async fn native_catalogue_configuration_denies_read_only_and_branch_scopes() {
    review::account::with_system(|system|async move{
        let p=review::setup_with_finance(system,false).await;grant_pos(&p).await;seed_pos(&p).await;
        let app=router(&p);let read=||{let mut request=request_op(&p,"/api/v1/holdings/acme/pos/catalogue-settings","","catalogue-config-read");*request.method_mut()=axum::http::Method::GET;request};
        let response=app.clone().oneshot(read()).await.unwrap();assert_eq!(response.status(),StatusCode::FORBIDDEN);
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',3,'[\"pos.configure\",\"module.pos.read\"]','[]','[\"holding\",\"branch\"]','fixture',0)").execute(p.system.holdings[0].raw()).await.unwrap();
        sqlx::query("UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_finance_review'").execute(p.system.holdings[0].raw()).await.unwrap();
        let response=app.clone().oneshot(read()).await.unwrap();let status=response.status();let data=json(response).await;assert_eq!(status,StatusCode::OK,"Configurator needs no cash selling or accounting grant: {data}");
        let mut branch=read();branch.headers_mut().insert("x-erpx-workspace-branch",axum::http::HeaderValue::from_static("branch"));let response=app.oneshot(branch).await.unwrap();let status=response.status();let data=json(response).await;assert_eq!(status,StatusCode::FORBIDDEN,"{data}");assert!(data.get("data").is_none());
    }).await;
}

fn native_read_request(p: &review::Prepared, path: &str) -> Request<Body> {
    let mut request = request_op(p, path, "", "native-read");
    *request.method_mut() = axum::http::Method::GET;
    request
}
async fn publish_pos_read_permissions(
    p: &review::Prepared,
    revision: i64,
    permissions: serde_json::Value,
) {
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$1,$2::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)").bind(revision).bind(permissions.to_string()).execute(p.system.holdings[0].raw()).await.unwrap();
    sqlx::query("UPDATE iam_roles SET published_revision=$1 WHERE company_id='*' AND id='custom_finance_review'").bind(revision).execute(p.system.holdings[0].raw()).await.unwrap();
}
#[tokio::test]
async fn backoffice_settings_composes_real_owner_labels_and_current_role_redaction_without_pos_read()
 {
    review::account::with_system(|system|async move{
        let p=review::setup_with_finance(system,false).await;grant_pos_with_configuration(&p,true).await;seed_pos(&p).await;
        sqlx::raw_sql("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES ('company','chart','THB','receivable','advance','revenue','inventory','advance','cogs','outputTax','outputTax','cash'); UPDATE finance_accounts SET control_kind='bank',currency='THB' WHERE id='bank'; INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES('hotel','company','branch','Linked Hotel','2027-01-15','open','{}','fixture',0); INSERT INTO pos_tables(id,register_id,name,seats) VALUES('table','register','Table 1',4)").execute(p.system.holdings[0].raw()).await.unwrap();
        publish_pos_read_permissions(&p,3,serde_json::json!(["pos.configure","module.pos.read"])).await;
        let app=router(&p);let path="/api/v1/holdings/acme/pos/backoffice-workspace?tab=settings";
        let response=app.clone().oneshot(native_read_request(&p,path)).await.unwrap();let status=response.status();let body=json(response).await;assert_eq!(status,StatusCode::OK,"{body}");let data=&body["data"];
        assert_eq!(data["permissions"]["pos.configure"],true);assert_eq!(data["permissions"]["pos.read"],false);assert!(data["settings"].get("accounts_json").is_none());assert_eq!(data["accounts"],serde_json::json!([]));assert_eq!(data["charts"],serde_json::json!([]));assert!(data["commerce"].is_null());assert_eq!(data["products"][0]["name"],"Sale add product");assert!(data["products"][0].get("recipe_json").is_some());assert_eq!(data["warehouses"][0]["name"],"Retail warehouse");assert_eq!(data["registers"][0]["warehouse_name"],"Retail warehouse");assert_eq!(data["hotelLinks"][0]["name"],"Linked Hotel");assert_eq!(data["tables"][0]["name"],"Table 1");assert!(data["stock"].as_array().unwrap().iter().any(|r|r["product_id"]=="product"&&r["quantity_milli"]==5000));
        let denied=app.clone().oneshot(native_read_request(&p,&format!("{path}&sale=unknown-sale"))).await.unwrap();assert_eq!(denied.status(),StatusCode::FORBIDDEN);
        publish_pos_read_permissions(&p,4,serde_json::json!(["pos.accounting.prepare","module.pos.read"])).await;
        let response=app.clone().oneshot(native_read_request(&p,path)).await.unwrap();let status=response.status();let body=json(response).await;assert_eq!(status,StatusCode::OK,"{body}");let data=&body["data"];
        assert_eq!(data["commerce"]["chart_id"],"chart");assert!(data["accounts"].as_array().unwrap().iter().any(|r|r["id"]=="cash"&&r["name"]=="Cash"));assert!(data["charts"].as_array().unwrap().iter().any(|r|r["id"]=="chart"));assert_eq!(data["bankAccounts"][0]["id"],"bank");assert!(data["settings"]["accounts_json"].as_str().unwrap().contains("cashDifference"));assert!(data["products"][0].get("recipe_json").is_none());assert_eq!(data["hotelLinks"],serde_json::json!([]));
        publish_pos_read_permissions(&p,5,serde_json::json!(["pos.read","module.pos.read"])).await;
        let response=app.oneshot(native_read_request(&p,path)).await.unwrap();assert_eq!(response.status(),StatusCode::FORBIDDEN);assert!(json(response).await.get("data").is_none());
    }).await;
}
#[tokio::test]
async fn native_backoffice_reports_and_daily_report_require_current_duty_and_exact_branch() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        publish_pos_read_permissions(&p, 3, serde_json::json!(["pos.reports", "module.pos.read"]))
            .await;
        // An unrelated historic PMS source must not poison this date's digest.
        sqlx::raw_sql("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) VALUES('historic-hotel','company','branch','Hotel','2027-01-15','open','{}','fixture',0); INSERT INTO pms_records(id,property_id,kind,data_json,updated_at) VALUES('historic-entry','historic-hotel','entry','{}',0); INSERT INTO pms_sources(property_id,source_key,record_id) VALUES('historic-hotel','pos:old-sale:old-sale','historic-entry')").execute(p.system.holdings[0].raw()).await.unwrap();
        let app = router(&p);
        let path = "/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports";
        let response = app
            .clone()
            .oneshot(native_read_request(&p, path))
            .await
            .unwrap();
        let status = response.status();
        let body = json(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["branches"][0]["id"], "branch");
        assert_eq!(body["data"]["products"], serde_json::json!([]));
        let report_path = "/api/v1/holdings/acme/pos/day-report?branch=branch&date=2027-01-15";
        let response = app
            .clone()
            .oneshot(native_read_request(&p, report_path))
            .await
            .unwrap();
        let status = response.status();
        let body = json(response).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let data = &body["data"];
        assert_eq!(data["branchId"], "branch");
        assert_eq!(data["businessDate"], "2027-01-15");
        assert_eq!(data["currency"], "THB");
        assert_eq!(data["digest"].as_str().unwrap().len(), 64);
        assert_eq!(data["sources"]["shifts"].as_array().unwrap().len(), 2);
        assert!(
            data["blockers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["code"] == "SHIFT_REVIEW")
        );
        let mut wrong = native_read_request(
            &p,
            "/api/v1/holdings/acme/pos/day-report?branch=other&date=2027-01-15",
        );
        wrong.headers_mut().insert(
            "x-erpx-workspace-branch",
            axum::http::HeaderValue::from_static("branch"),
        );
        let response = app.clone().oneshot(wrong).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(json(response).await.get("data").is_none());
        publish_pos_read_permissions(&p, 4, serde_json::json!(["pos.read", "module.pos.read"]))
            .await;
        assert_eq!(
            app.clone()
                .oneshot(native_read_request(&p, path))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            app.clone().oneshot(native_read_request(&p, report_path))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        publish_pos_read_permissions(&p,5,serde_json::json!(["finance.read","module.pos.read"])).await;
        assert_eq!(app.clone().oneshot(native_read_request(&p,path)).await.unwrap().status(),StatusCode::FORBIDDEN);
        let finance=app.oneshot(native_read_request(&p,&format!("{path}&finance=1"))).await.unwrap();let status=finance.status();let body=json(finance).await;assert_eq!(status,StatusCode::OK,"{body}");assert_eq!(body["data"]["permissions"]["pos.reports"],false);assert_eq!(body["data"]["permissions"]["finance.read"],true);

    })
    .await;
}
#[tokio::test]
async fn native_day_close_uses_company_los_angeles_date_before_midnight() {
    use erpx_platform_composition::pos_day_close_http::{
        DayCloseBackend, DayCloseConfiguration, DayCloseService, pos_day_close_router,
    };
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        publish_pos_read_permissions(
            &p,
            3,
            serde_json::json!(["pos.reports", "pos.approve", "module.pos.read"]),
        )
        .await;
        sqlx::query(
            "UPDATE pos_settings SET timezone='America/Los_Angeles' WHERE company_id='company'",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        // 2027-01-15 07:59:59.999 UTC is still Jan 14 in Los Angeles.
        struct BeforeMidnightClock;
        impl erpx_platform_shared_server::public::Clock for BeforeMidnightClock {
            fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
                erpx_platform_shared_server::public::TimestampMillis::new(1799999999999)
            }
        }
        let service = DayCloseService::new(
            p.authorizer.clone(),
            DayCloseConfiguration::new_scoped(
                erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
                erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
                p.pool.clone(),
            ),
            Arc::new(BeforeMidnightClock),
        );
        let backend = DayCloseBackend::new(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            Arc::new(service),
        );
        let app = pos_day_close_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            Arc::new(backend),
        )
        .unwrap();
        let response = app
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/day/prepare",
                r#"{"branchId":"branch","businessDate":"2027-01-15"}"#,
                "la-before-midnight-close",
            ))
            .await
            .unwrap();
        let status = response.status();
        let body = json(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["error"]["code"], "POS_FUTURE_DATE");
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pos_day_closes WHERE company_id='company'")
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(count, 0);
    })
    .await;
}

async fn paid_receipt_bill(
    p: &review::Prepared,
    app: &axum::Router,
    currency: &str,
    party: Option<&str>,
) -> String {
    let body = serde_json::json!({"shiftId":"shift","guests":1,"serviceMode":"retail","currency":currency,"partyId":party});
    let response = app
        .clone()
        .oneshot(request(p, &body.to_string(), "receipt-create"))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sale = body["data"]["id"].as_str().unwrap().to_owned();
    let add = serde_json::json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierSelections":[{"groupId":"extras","choiceId":"salmon","quantity":2}],"note":"No wasabi"});
    let response = app
        .clone()
        .oneshot(request_op(
            p,
            "/api/v1/holdings/acme/pos/commands/sale.add",
            &add.to_string(),
            "receipt-add",
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let pay = serde_json::json!({"id":sale,"expectedVersion":2,"method":"cash","amountMinor":11128,"tenderedMinor":12000,"reference":""});
    let response = app
        .clone()
        .oneshot(request_op(
            p,
            "/api/v1/holdings/acme/pos/commands/payment.create",
            &pay.to_string(),
            "receipt-pay",
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sale
}
async fn receipt_options(p: &review::Prepared) {
    let options = serde_json::json!({"version":2,"groups":[{"id":"extras","name":"Extras","minSelections":0,"maxSelections":2,"choices":[{"id":"salmon","name":"Extra salmon","priceMinor":200,"maximumQuantity":2,"ingredients":[]}]}]});
    sqlx::query("UPDATE pos_catalog SET modifiers_json=$1 WHERE product_id='product'")
        .bind(options.to_string())
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
}
#[tokio::test]
async fn native_receipt_freezes_usd_customer_options_and_reprints_after_master_edits() {
    review::account::with_system(|system|async move{
        let p=review::setup_with_finance(system,false).await;grant_pos(&p).await;seed_pos(&p).await;receipt_options(&p).await;
        sqlx::raw_sql("UPDATE pos_settings SET currency='USD',timezone='America/Los_Angeles' WHERE company_id='company'; UPDATE finance_charts SET base_currency='USD' WHERE id='chart'; INSERT INTO finance_parties(id,company_id,kind,code,name,currency,phone,notification_email,address_json,created_at,updated_at) VALUES('receipt-customer','company','customer','RC','Original guest','USD','555-0101','guest@example.test','{\"line1\":\"Original address\"}',0,0)").execute(p.system.holdings[0].raw()).await.unwrap();
        let app=router(&p);let sale=paid_receipt_bill(&p,&app,"USD",Some("receipt-customer")).await;
        // Customer assignment occurred while active; completion must still read
        // this exact party after deactivation, outside any first-100 list.
        sqlx::raw_sql("UPDATE finance_parties SET status='blocked' WHERE id='receipt-customer'; INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) SELECT 'active-'||n,'company','customer','AC'||n,'AAA active '||n,'USD',0,0 FROM generate_series(1,120) n").execute(p.system.holdings[0].raw()).await.unwrap();
        let complete=serde_json::json!({"id":sale,"expectedVersion":3});
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.complete",&complete.to_string(),"receipt-complete")).await.unwrap();let status=response.status();let ack=json(response).await;assert_eq!(status,StatusCode::OK,"{ack}");assert_eq!(ack["data"]["state"],"completed");
        let snapshot:serde_json::Value=sqlx::query_scalar("SELECT snapshot_json FROM pos_sale_documents WHERE sale_id=$1 AND company_id='company' AND branch_id='branch'").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(snapshot["saleId"],sale);assert_eq!(snapshot["currency"],"USD");assert_eq!(snapshot["totalMinor"],11128);assert_eq!(snapshot["issuer"]["companyName"],"Synthetic Acme");assert_eq!(snapshot["customer"]["name"],"Original guest");assert_eq!(snapshot["customer"]["phone"],"555-0101");assert_eq!(snapshot["customer"]["address_json"].as_str().map(|s|s.contains("Original address")),Some(true));
        let choices:serde_json::Value=serde_json::from_str(snapshot["lines"][0]["modifiers_json"].as_str().unwrap()).unwrap();assert_eq!(choices[0]["quantity"],2);assert_eq!(choices[0]["groupName"],"Extras");assert!(choices[0].get("ingredients").is_none());assert!(snapshot["payments"][0].get("provider_id").is_none());assert_eq!(snapshot["payments"][0]["tendered_minor"],12000);
        sqlx::raw_sql("UPDATE finance_parties SET name='Changed guest',phone='changed',address_json='{}' WHERE id='receipt-customer'; UPDATE commerce_products SET name='Changed menu',price_minor=99999 WHERE id='product'; UPDATE organization_nodes SET display_name='Changed Company' WHERE id='company'; UPDATE pos_catalog SET modifiers_json='[]' WHERE product_id='product'").execute(p.system.holdings[0].raw()).await.unwrap();
        let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.complete",&complete.to_string(),"receipt-complete")).await.unwrap();let status=response.status();let replay=json(response).await;assert_eq!(status,StatusCode::OK,"{replay}");assert_eq!(replay["data"],ack["data"]);
        let response=app.oneshot(native_read_request(&p,&format!("/api/v1/holdings/acme/pos/front-workspace?tab=sale&sale={sale}"))).await.unwrap();let status=response.status();let view=json(response).await;assert_eq!(status,StatusCode::OK,"{view}");assert_eq!(view["data"]["receipt"],snapshot);assert_eq!(view["data"]["taxDocumentInvoiceId"],ack["data"]["invoiceId"]);
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,1);
        assert!(sqlx::query("UPDATE pos_sale_documents SET snapshot_json='{}' WHERE sale_id=$1").bind(&sale).execute(p.system.holdings[0].raw()).await.is_err());assert!(sqlx::query("DELETE FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).execute(p.system.holdings[0].raw()).await.is_err());
    }).await;
}
#[tokio::test]
async fn native_receipt_failure_rolls_back_sale_invoice_and_command_receipt_then_retries() {
    review::account::with_system(|system|async move{
        let p=review::setup_with_finance(system,false).await;grant_pos(&p).await;seed_pos(&p).await;receipt_options(&p).await;let app=router(&p);let sale=paid_receipt_bill(&p,&app,"THB",None).await;
        let before:i64=sqlx::query_scalar("SELECT count(*) FROM pos_receipts WHERE company_id='company'").fetch_one(p.system.holdings[0].raw()).await.unwrap();
        sqlx::raw_sql("CREATE FUNCTION reject_receipt_fixture() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'synthetic receipt write failure'; END $$; CREATE TRIGGER reject_receipt_fixture BEFORE INSERT ON pos_sale_documents FOR EACH ROW EXECUTE FUNCTION reject_receipt_fixture()").execute(p.system.holdings[0].raw()).await.unwrap();
        let body=serde_json::json!({"id":sale,"expectedVersion":3});let response=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.complete",&body.to_string(),"receipt-atomic-complete")).await.unwrap();assert_eq!(response.status(),StatusCode::SERVICE_UNAVAILABLE);
        let row:(String,i64,Option<String>)=sqlx::query_as("SELECT state,version,invoice_id FROM pos_sales WHERE id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(row,("payment_pending".into(),3,None));
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM finance_invoices WHERE company_id='company' AND source_type='pos' AND source_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,0);
        let after:i64=sqlx::query_scalar("SELECT count(*) FROM pos_receipts WHERE company_id='company'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(before,after);
        sqlx::raw_sql("DROP TRIGGER reject_receipt_fixture ON pos_sale_documents; DROP FUNCTION reject_receipt_fixture()").execute(p.system.holdings[0].raw()).await.unwrap();
        let response=app.oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/sale.complete",&body.to_string(),"receipt-atomic-complete")).await.unwrap();let status=response.status();let body=json(response).await;assert_eq!(status,StatusCode::OK,"{body}");let count:i64=sqlx::query_scalar("SELECT count(*) FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,1);
    }).await;
}

#[tokio::test]
async fn native_receipt_refuses_a_paid_invoice_without_actual_finance_payment_allocation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        receipt_options(&p).await;
        let app = router(&p);
        let sale = paid_receipt_bill(&p, &app, "THB", None).await;
        // Model a legacy broken POS settlement link, without inventing an
        // invoice-paid witness. Native completion must refuse a receipt.
        sqlx::query("UPDATE pos_payments SET finance_payment_id=NULL WHERE sale_id=$1")
            .bind(&sale)
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        let body = serde_json::json!({"id":sale,"expectedVersion":3});
        let response = app
            .oneshot(request_op(
                &p,
                "/api/v1/holdings/acme/pos/commands/sale.complete",
                &body.to_string(),
                "receipt-missing-finance-link",
            ))
            .await
            .unwrap();
        let status = response.status();
        let body = json(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert_eq!(body["error"]["code"], "POS_RECEIPT_FINANCE_REQUIRED");
        let row: (String, i64, Option<String>) =
            sqlx::query_as("SELECT state,version,invoice_id FROM pos_sales WHERE id=$1")
                .bind(&sale)
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(row, ("payment_pending".into(), 3, None));
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pos_sale_documents WHERE sale_id=$1")
                .bind(&sale)
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(count, 0);
    })
    .await;
}

async fn policy_command(
    p: &review::Prepared,
    app: &axum::Router,
    op: &str,
    input: serde_json::Value,
    key: &str,
    reviewer: bool,
) -> serde_json::Value {
    let path = format!("/api/v1/holdings/acme/pos/commands/{op}");
    let req = if reviewer {
        request_with(
            &p.reviewer_token,
            "finance-fixture-b",
            "3",
            &path,
            &input.to_string(),
            key,
        )
    } else {
        request_op(p, &path, &input.to_string(), key)
    };
    let response = app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let value = json(response).await;
    assert_eq!(status, StatusCode::OK, "{op}: {value}");
    value["data"].clone()
}

#[tokio::test]
async fn native_gratuity_policy_posts_real_invoice_receipt_partial_refund_and_preserves_old_bills()
{
    review::account::with_system(|system|async move{
    use erpx_pos_server::public::commands::PosServicePolicy;
    use serde_json::json;
    let p=review::setup_with_finance(system,false).await;grant_pos(&p).await;seed_pos(&p).await;
    sqlx::raw_sql("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('gratuity','company','chart','402','Mandatory gratuity','revenue',0,0); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) SELECT company_id,role_id,3,permissions_json::jsonb||'[\"pos.accounting.approve\"]'::jsonb,grantable_json,scopes_json,created_by,created_at FROM iam_role_revisions WHERE role_id='custom_finance_review' AND revision=2; UPDATE iam_roles SET published_revision=3 WHERE id='custom_finance_review' AND company_id='*'").execute(p.system.holdings[0].raw()).await.unwrap();
    let app=router(&p);
    let old=policy_command(&p,&app,"sale.create",json!({"shiftId":"shift","guests":6,"serviceMode":"retail"}),"policy-old-bill",false).await;
    let old=old["id"].as_str().unwrap().to_owned();
    let policy=PosServicePolicy{enabled:true,dine_in_only:false,revenue_account_id:Some("gratuity".into()),..PosServicePolicy::default()};
    let input=json!({"expectedVersion":1,"policy":policy});
    let saved=policy_command(&p,&app,"settings.service_policy",input.clone(),"policy-prepare",false).await;assert_eq!(saved,json!({"id":"company","version":2,"state":"prepared"}));
    let again=policy_command(&p,&app,"settings.service_policy",input,"policy-prepare",false).await;assert_eq!(again,saved);
    let approved:Option<String>=sqlx::query_scalar("SELECT accounting_approved_by FROM pos_settings WHERE company_id='company'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(approved,None);
    let denied=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/accounting.approve",r#"{"expectedVersion":2}"#,"policy-self-review")).await.unwrap();assert_ne!(denied.status(),StatusCode::OK);
    policy_command(&p,&app,"accounting.approve",json!({"expectedVersion":2}),"policy-independent-review",true).await;
    policy_command(&p,&app,"sale.add",json!({"id":old,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[]}),"policy-old-add",false).await;
    let old_total:i64=sqlx::query_scalar("SELECT total_minor FROM pos_sales WHERE id=$1").bind(&old).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(old_total,10700);
    let created=policy_command(&p,&app,"sale.create",json!({"shiftId":"shift","guests":5,"serviceMode":"retail"}),"policy-create",false).await;
    let sale=created["id"].as_str().unwrap().to_owned();
    policy_command(&p,&app,"sale.add",json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[]}),"policy-add",false).await;
    let total:i64=sqlx::query_scalar("SELECT total_minor FROM pos_sales WHERE id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(total,10700);
    let guests=json!({"id":sale,"expectedVersion":2,"guests":6});
    let ack=policy_command(&p,&app,"sale.guests",guests.clone(),"policy-guests",false).await;assert_eq!(ack["version"],3);
    assert_eq!(policy_command(&p,&app,"sale.guests",guests,"policy-guests",false).await,ack);
    let totals:(i64,i64,i64)=sqlx::query_as("SELECT subtotal_minor,tax_minor,total_minor FROM pos_sales WHERE id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(totals,(11800,700,12500));
    let response=app.clone().oneshot(native_read_request(&p,&format!("/api/v1/holdings/acme/pos/front-workspace?tab=sale&sale={sale}"))).await.unwrap();let status=response.status();let view=json(response).await;assert_eq!(status,StatusCode::OK,"{view}");let charge:serde_json::Value=serde_json::from_str(view["data"]["sale"]["service_charge_json"].as_str().unwrap()).unwrap();assert_eq!(charge["totalMinor"],1800);assert!(charge["policy"].get("revenueAccountId").is_none());
    policy_command(&p,&app,"payment.create",json!({"id":sale,"expectedVersion":3,"method":"cash","amountMinor":12500,"tenderedMinor":13000,"reference":""}),"policy-pay",false).await;
    let complete=json!({"id":sale,"expectedVersion":4});let completed=policy_command(&p,&app,"sale.complete",complete.clone(),"policy-complete",false).await;assert_eq!(completed["version"],5);
    assert_eq!(policy_command(&p,&app,"sale.complete",complete,"policy-complete",false).await,completed);
    let invoice=completed["invoiceId"].as_str().unwrap();
    let lines:Vec<(String,i64,i64)>=sqlx::query_as("SELECT account_id,subtotal_minor,tax_minor FROM finance_invoice_line_versions WHERE invoice_id=$1 ORDER BY ordinal").bind(invoice).fetch_all(p.system.holdings[0].raw()).await.unwrap();assert_eq!(lines,vec![("revenue".into(),10000,700),("gratuity".into(),1800,0)]);
    let journal:Vec<(String,i64,i64)>=sqlx::query_as("SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY ordinal").bind(format!("journal-sale:{sale}")).fetch_all(p.system.holdings[0].raw()).await.unwrap();assert!(journal.contains(&("gratuity".into(),0,1800)));assert_eq!(journal.iter().map(|l|l.1).sum::<i64>(),12500);assert_eq!(journal.iter().map(|l|l.2).sum::<i64>(),12500);
    let receipt:serde_json::Value=sqlx::query_scalar("SELECT snapshot_json FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipt["totalMinor"],12500);assert_eq!(receipt["lines"].as_array().unwrap().len(),2);assert_eq!(receipt["lines"][1]["subtotal_minor"],1800);assert!(receipt["lines"][1]["name"].as_str().unwrap().contains("18%"));
    assert!(sqlx::query("UPDATE pos_sale_charges SET subtotal_minor=0,total_minor=0 WHERE sale_id=$1").bind(&sale).execute(p.system.holdings[0].raw()).await.is_err());
    // Later valid Company mapping edits cannot redirect this bill's reversal.
    sqlx::raw_sql("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('changed-revenue','company','chart','403','Later sales revenue','revenue',0,0); UPDATE pos_settings SET accounts_json=jsonb_set(jsonb_set(accounts_json::jsonb,'{revenue}',to_jsonb('changed-revenue'::text)),'{cash}',to_jsonb('bank'::text))::text,version=version+1 WHERE company_id='company'").execute(p.system.holdings[0].raw()).await.unwrap();
    let line:String=sqlx::query_scalar("SELECT id FROM pos_lines WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
    for part in 0..2 {
        let refund=policy_command(&p,&app,"refund.request",json!({"id":sale,"expectedVersion":5,"reason":"Partial customer return","payoutShiftId":"shift","lines":[{"lineId":line,"quantityMilli":500,"restock":true}]}),&format!("policy-refund-{part}"),false).await;
        let refund=refund["id"].as_str().unwrap();
        let amounts:(i64,i64,i64)=sqlx::query_as("SELECT r.amount_minor,c.subtotal_minor,c.tax_minor FROM pos_refunds r JOIN pos_refund_charges c ON c.refund_id=r.id WHERE r.id=$1").bind(refund).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(amounts,(6250,900,0));
        policy_command(&p,&app,"refund.approve",json!({"id":refund,"expectedVersion":1,"reason":"Independent return review"}),&format!("policy-refund-approve-{part}"),true).await;
        let fee:i64=sqlx::query_scalar("SELECT debit_minor FROM finance_journal_lines WHERE journal_id=$1 AND account_id='gratuity'").bind(format!("journal-refund:{refund}")).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(fee,900);
        let item_net:i64=sqlx::query_scalar("SELECT debit_minor FROM finance_journal_lines WHERE journal_id=$1 AND account_id='revenue'").bind(format!("journal-refund:{refund}")).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(item_net,5000);
        let redirected:i64=sqlx::query_scalar("SELECT count(*) FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.source_id=$1 AND l.account_id IN ('changed-revenue','bank')").bind(refund).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(redirected,0);

    }
    let refunded:i64=sqlx::query_scalar("SELECT refunded_minor FROM pos_payments WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(refunded,12500);
    let receipt_after:serde_json::Value=sqlx::query_scalar("SELECT snapshot_json FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipt_after,receipt);
    let response=app.clone().oneshot(native_read_request(&p,"/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports")).await.unwrap();let status=response.status();let report=json(response).await;assert_eq!(status,StatusCode::OK,"{report}");assert_eq!(report["data"]["reports"][0]["refunds_minor"],12500);assert_eq!(report["data"]["reports"][0]["gross_profit_minor"],0);

 }).await;
}

#[tokio::test]
async fn finance_pos_invoice_port_refuses_overflow_before_creating_any_document() {
    review::account::with_system(|system| async move {
        use erpx_finance_server::public::pos_journal::{PosInvoiceRecord, insert_pos_invoice};
        let p = review::setup_with_finance(system, false).await;
        let mut tx = p.system.holdings[0].raw().begin().await.unwrap();
        let invoice = PosInvoiceRecord {
            lines: vec![],
            invoice_id: "unsafe-pos-invoice".into(),
            company_id: "company".into(),
            party_id: None,
            number: "UNSAFE".into(),
            invoice_date: "2027-01-15".into(),
            currency: "THB".into(),
            subtotal_minor: i64::MAX,
            tax_minor: i64::MAX,
            total_minor: 1,
            receivable_account_id: "receivable".into(),
            revenue_account_id: "revenue".into(),
            tax_account_id: "tax".into(),
            journal_id: "journal".into(),
            source_id: "sale".into(),
            actor_id: "fixture-a".into(),
            now: 1800000000000,
        };
        let error = insert_pos_invoice(&mut tx, &invoice).await.unwrap_err();
        match error {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
                assert_eq!(error.code, "POS_FINANCE_INVOICE_INVALID")
            }
            other => panic!("Expected bounded invoice error: {other:?}"),
        };
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_invoices WHERE id='unsafe-pos-invoice'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(count, 0);
        tx.rollback().await.unwrap();
    })
    .await;
}

async fn seed_kitchen(p: &review::Prepared) {
    grant_pos(p).await;
    seed_pos(p).await;
    sqlx::raw_sql(r#"
        INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at)
          VALUES('wip','company','chart','135','Kitchen work in progress','asset',0,0),('waste','company','chart','510','Kitchen waste','expense',0,0);
        UPDATE pos_settings SET accounts_json=(accounts_json::jsonb||'{"wip":"wip","waste":"waste"}'::jsonb)::text;
        UPDATE pos_registers SET mode='restaurant' WHERE id='register';
        UPDATE pos_catalog SET kind='recipe',station='Kitchen',recipe_json='[{"productId":"product","quantityMilli":250},{"productId":"product","quantityMilli":250}]' WHERE product_id='product';
        UPDATE commerce_stock SET quantity_milli=1000,value_minor=333 WHERE product_id='product';
        INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
          SELECT company_id,role_id,3,permissions_json::jsonb||'["pos.kitchen"]'::jsonb,grantable_json,scopes_json,created_by,created_at FROM iam_role_revisions WHERE role_id='custom_finance_review' AND revision=2;
        UPDATE iam_roles SET published_revision=3 WHERE id='custom_finance_review' AND company_id='*';
    "#).execute(p.system.holdings[0].raw()).await.unwrap();
}
async fn kitchen_bill(p: &review::Prepared, app: &axum::Router, key: &str) -> (String, String) {
    use serde_json::json;
    let sale = policy_command(
        p,
        app,
        "sale.create",
        json!({"shiftId":"shift","guests":1,"serviceMode":"dine_in"}),
        &format!("{key}-create"),
        false,
    )
    .await;
    let sale = sale["id"].as_str().unwrap().to_owned();
    policy_command(p,app,"sale.add",json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":2000,"modifierIds":[]}),&format!("{key}-add"),false).await;
    let fulfillment: String =
        sqlx::query_scalar("SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1")
            .bind(&sale)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
    (sale, fulfillment)
}
async fn kitchen_denied(
    p: &review::Prepared,
    app: &axum::Router,
    op: &str,
    id: &str,
    version: i64,
    key: &str,
    reviewer: bool,
) -> String {
    let path = format!("/api/v1/holdings/acme/pos/commands/{op}");
    let bytes =
        serde_json::json!({"id":id,"expectedVersion":version,"reason":"Customer cancelled"})
            .to_string();
    let req = if reviewer {
        request_with(
            &p.reviewer_token,
            "finance-fixture-b",
            "3",
            &path,
            &bytes,
            key,
        )
    } else {
        request_op(p, &path, &bytes, key)
    };
    let response = app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let body = json(response).await;
    assert_ne!(status, StatusCode::OK, "{body}");
    body["error"]["code"].as_str().unwrap().into()
}
async fn kitchen_journal(p: &review::Prepared, kind: &str, id: &str) -> Vec<(String, i64, i64)> {
    sqlx::query_as("SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY ordinal")
        .bind(format!("journal-{kind}:{id}")).fetch_all(p.system.holdings[0].raw()).await.unwrap()
}
#[tokio::test]
async fn native_kitchen_last_reserved_stock_actual_wip_cogs_cash_receipt_and_replay() {
    review::account::with_system(|system|async move{
        use serde_json::json;
        let p=review::setup_with_finance(system,false).await;seed_kitchen(&p).await;let app=router(&p);
        let (sale,f)=kitchen_bill(&p,&app,"kitchen-flow").await;
        policy_command(&p,&app,"sale.guests",json!({"id":sale,"expectedVersion":2,"guests":6}),"kitchen-six-guests",false).await;
        for (op,version,state) in [("kitchen.send",1,"queued"),("kitchen.start",2,"preparing"),("kitchen.ready",3,"ready"),("kitchen.deliver",4,"delivered")] {
            let input=json!({"id":f,"expectedVersion":version});let key=format!("kitchen-flow-{version}");
            let ack=policy_command(&p,&app,op,input.clone(),&key,false).await;assert_eq!(ack,json!({"id":f,"version":version+1,"state":state}));
            assert_eq!(policy_command(&p,&app,op,input,&key,false).await,ack);
            if state=="queued" {
                let reservation:(i64,i64)=sqlx::query_as("SELECT COUNT(*)::bigint,SUM(quantity_milli)::bigint FROM pos_reservations WHERE fulfillment_id=$1").bind(&f).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(reservation,(1,1000));
            }
        }
        assert_eq!(kitchen_denied(&p,&app,"kitchen.deliver",&f,5,"kitchen-deliver-new-key",false).await,"POS_KITCHEN_TRANSITION");
        let stock:(i64,i64)=sqlx::query_as("SELECT quantity_milli,value_minor FROM commerce_stock WHERE product_id='product'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(stock,(0,0));
        let movement:(i64,i64,i64)=sqlx::query_as("SELECT COUNT(*)::bigint,SUM(quantity_milli)::bigint,SUM(value_minor)::bigint FROM pos_stock_moves WHERE fulfillment_id=$1 AND kind='kitchen'").bind(&f).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(movement,(1,-1000,-333));
        assert_eq!(kitchen_journal(&p,"consume",&f).await,vec![("wip".into(),333,0),("inventory".into(),0,333)]);
        assert_eq!(kitchen_journal(&p,"deliver",&f).await,vec![("cogs".into(),333,0),("wip".into(),0,333)]);
        // Payment after actual preparation must not reserve or consume the ingredients again.
        policy_command(&p,&app,"payment.create",json!({"id":sale,"expectedVersion":3,"method":"cash","amountMinor":21400,"tenderedMinor":22000,"reference":""}),"kitchen-cash-pay",false).await;
        assert_eq!(kitchen_denied(&p,&app,"kitchen.cancel",&f,5,"kitchen-cash-pending-cancel",true).await,"POS_REFUND_REQUIRED");
        let complete=policy_command(&p,&app,"sale.complete",json!({"id":sale,"expectedVersion":4}),"kitchen-cash-complete",false).await;
        assert!(complete["invoiceId"].is_string());
        let receipt:serde_json::Value=sqlx::query_scalar("SELECT snapshot_json FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipt["totalMinor"],21400);
        assert_eq!(kitchen_denied(&p,&app,"kitchen.cancel",&f,5,"kitchen-paid-cancel",true).await,"POS_REFUND_REQUIRED");
        let reservations:i64=sqlx::query_scalar("SELECT COUNT(*) FROM pos_reservations WHERE fulfillment_id=$1").bind(&f).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(reservations,0);
        let line:String=sqlx::query_scalar("SELECT id FROM pos_lines WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        let refund=policy_command(&p,&app,"refund.request",json!({"id":sale,"expectedVersion":5,"reason":"Customer returned prepared food","payoutShiftId":"shift","lines":[{"lineId":line,"quantityMilli":2000,"restock":false}]}),"kitchen-full-refund",false).await;
        policy_command(&p,&app,"refund.approve",json!({"id":refund["id"],"expectedVersion":1,"reason":"Independent full cash refund"}),"kitchen-full-refund-approve",true).await;
        policy_command(&p,&app,"kitchen.cancel",json!({"id":f,"expectedVersion":5,"reason":"Waste after full customer refund"}),"kitchen-refunded-waste",true).await;
        assert_eq!(kitchen_journal(&p,"waste",&f).await,vec![("waste".into(),333,0),("cogs".into(),0,333)]);

    }).await;
}
#[tokio::test]
async fn native_kitchen_cancel_releases_queued_stock_and_reviews_started_waste_using_frozen_accounts()
 {
    review::account::with_system(|system|async move{
        use serde_json::json;
        let p=review::setup_with_finance(system,false).await;seed_kitchen(&p).await;let app=router(&p);
        let (_,f)=kitchen_bill(&p,&app,"kitchen-cancel-queued").await;
        policy_command(&p,&app,"kitchen.send",json!({"id":f,"expectedVersion":1}),"kitchen-queue-send",false).await;
        policy_command(&p,&app,"kitchen.cancel",json!({"id":f,"expectedVersion":2,"reason":"Customer changed order"}),"kitchen-queue-cancel",false).await;
        let reserved:i64=sqlx::query_scalar("SELECT COUNT(*) FROM pos_reservations").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(reserved,0);
        assert!(kitchen_journal(&p,"waste",&f).await.is_empty());
        let (_,f)=kitchen_bill(&p,&app,"kitchen-cancel-started").await;
        policy_command(&p,&app,"kitchen.send",json!({"id":f,"expectedVersion":1}),"kitchen-waste-send",false).await;
        policy_command(&p,&app,"kitchen.start",json!({"id":f,"expectedVersion":2}),"kitchen-waste-start",false).await;
        assert_eq!(kitchen_denied(&p,&app,"kitchen.cancel",&f,3,"kitchen-self-waste",false).await,"POS_INDEPENDENT_REVIEW");
        // Subsequent Company master mapping changes cannot redirect frozen food costs.
        sqlx::query("UPDATE pos_settings SET accounts_json=jsonb_set(accounts_json::jsonb,'{waste}','\"difference\"')::text").execute(p.system.holdings[0].raw()).await.unwrap();
        let input=json!({"id":f,"expectedVersion":3,"reason":"Customer cancelled after preparation"});
        let ack=policy_command(&p,&app,"kitchen.cancel",input.clone(),"kitchen-independent-waste",true).await;assert_eq!(ack["state"],"cancelled");
        assert_eq!(policy_command(&p,&app,"kitchen.cancel",input,"kitchen-independent-waste",true).await,ack);
        assert_eq!(kitchen_journal(&p,"waste",&f).await,vec![("waste".into(),333,0),("wip".into(),0,333)]);
        let stock:i64=sqlx::query_scalar("SELECT quantity_milli FROM commerce_stock WHERE product_id='product'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(stock,0);
    }).await;
}
#[tokio::test]
async fn native_kitchen_finance_failure_rolls_back_consumption_reservation_state_and_receipt() {
    review::account::with_system(|system| async move {
        use serde_json::json;
        let p = review::setup_with_finance(system, false).await;
        seed_kitchen(&p).await;
        let app = router(&p);
        let (_, f) = kitchen_bill(&p, &app, "kitchen-atomic").await;
        policy_command(
            &p,
            &app,
            "kitchen.send",
            json!({"id":f,"expectedVersion":1}),
            "kitchen-atomic-send",
            false,
        )
        .await;
        sqlx::query("UPDATE finance_accounts SET status='inactive' WHERE id='wip'")
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        let error = kitchen_denied(
            &p,
            &app,
            "kitchen.start",
            &f,
            2,
            "kitchen-atomic-start",
            false,
        )
        .await;
        assert!(!error.is_empty());
        let facts: (String, i64, i64, bool) = sqlx::query_as(
            "SELECT state,version,cost_minor,reserved FROM pos_fulfillments WHERE id=$1",
        )
        .bind(&f)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(facts, ("queued".into(), 2, 0, true));
        let stock: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE product_id='product'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(stock, (1000, 333));
        let reservations: i64 = sqlx::query_scalar(
            "SELECT SUM(quantity_milli)::bigint FROM pos_reservations WHERE fulfillment_id=$1",
        )
        .bind(&f)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(reservations, 1000);
        let receipts: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM pos_receipts WHERE id='kitchen-atomic-start'")
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(receipts, 0);
        assert!(kitchen_journal(&p, "consume", &f).await.is_empty());
        sqlx::query("UPDATE finance_accounts SET status='active' WHERE id='wip'")
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        policy_command(
            &p,
            &app,
            "kitchen.start",
            json!({"id":f,"expectedVersion":2,"reason":"Customer cancelled"}),
            "kitchen-atomic-start",
            false,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn native_kitchen_rejects_backdated_stock_from_actual_inventory_ledger_and_retries_same_key()
{
    review::account::with_system(|system|async move{
        use serde_json::json;
        let p=review::setup_with_finance(system,false).await;seed_kitchen(&p).await;let app=router(&p);
        let (_,f)=kitchen_bill(&p,&app,"kitchen-backdate").await;
        policy_command(&p,&app,"kitchen.send",json!({"id":f,"expectedVersion":1}),"kitchen-backdate-send",false).await;
        sqlx::query("INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at) VALUES('later-return','company','warehouse','product','fixture-return','Fixture return','return',1,1,'2027-01-16',1800000000000)").execute(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(kitchen_denied(&p,&app,"kitchen.start",&f,2,"kitchen-backdate-start",false).await,"POS_BACKDATED_STOCK");
        let facts:(String,i64,bool)=sqlx::query_as("SELECT state,version,reserved FROM pos_fulfillments WHERE id=$1").bind(&f).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(facts,("queued".into(),2,true));
        let stock:(i64,i64)=sqlx::query_as("SELECT quantity_milli,value_minor FROM commerce_stock WHERE product_id='product'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(stock,(1000,333));
        assert!(kitchen_journal(&p,"consume",&f).await.is_empty());
        let receipts:i64=sqlx::query_scalar("SELECT COUNT(*) FROM pos_receipts WHERE id='kitchen-backdate-start'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipts,0);
        sqlx::query("UPDATE pos_stock_moves SET movement_date='2027-01-15' WHERE id='later-return'").execute(p.system.holdings[0].raw()).await.unwrap();
        policy_command(&p,&app,"kitchen.start",json!({"id":f,"expectedVersion":2,"reason":"Customer cancelled"}),"kitchen-backdate-start",false).await;
    }).await;
}

fn split_router(p: &review::Prepared) -> axum::Router {
    let service = PosService::new_split(
        p.authorizer.clone(),
        PosConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(PosBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    ));
    pos_command_router(vec![PosCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
}

#[tokio::test]
async fn split_composition_http_denies_wrong_or_missing_product_binding_before_foreign_sql() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_pos(&p).await;
        seed_pos(&p).await;
        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) VALUES('company-two','company','company-two','Second Company',NULL,'company-two','active'),('branch-two','branch','branch-two','Second Branch','company-two','company-two','active');\
            INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse-two','company-two','branch-two','TWO','Second warehouse');\
            INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) VALUES('register-two','company-two','branch-two','warehouse-two','Second register','restaurant',true,1);\
            INSERT INTO pos_settings(company_id,enabled,currency,timezone,accounts_json,version) VALUES('company-two',true,'USD','America/Los_Angeles','{}',1)")
            .execute(p.system.holdings[0].raw()).await.unwrap();
        let app = split_router(&p);
        let body = r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#;
        let sales: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_sales")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_receipts")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        let journals: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_journals WHERE company_id='company' AND source_type='pos'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();

        let denied = app.clone().oneshot(request(&p, body, "arch03-split-bound")).await.unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{denied}");
        assert_eq!(denied["error"]["code"], "POS_SPLIT_PORT_REQUIRED");
        assert!(denied.get("data").is_none());

        let mut wrong = request(&p, body, "arch03-split-wrong-product");
        wrong.headers_mut().insert("x-erpx-context-company", axum::http::HeaderValue::from_static("company-two"));
        let denied = app.clone().oneshot(wrong).await.unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{denied}");
        assert_eq!(denied["error"]["code"], "NOT_FOUND");
        assert!(denied.get("data").is_none());

        let mut missing = request(&p, body, "arch03-split-missing-product");
        assert!(missing.headers_mut().remove("x-erpx-context-company").is_some());
        let denied = app.oneshot(missing).await.unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{denied}");
        assert_eq!(denied["error"]["code"], "POS_COMMAND_INVALID");
        assert!(denied.get("data").is_none());

        let after_sales: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_sales")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after_sales, sales);
        let after_receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_receipts")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after_receipts, receipts);
        let after_journals: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_journals WHERE company_id='company' AND source_type='pos'")
            .fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after_journals, journals);
        let versions: Vec<(String, i64)> = sqlx::query_as("SELECT company_id,version FROM pos_settings ORDER BY company_id")
            .fetch_all(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(versions, vec![("company".into(), 1), ("company-two".into(), 1)]);
    }).await;
}
