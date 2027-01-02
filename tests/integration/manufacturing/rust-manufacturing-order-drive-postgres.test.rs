#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_manufacturing_server::public::bom_http::{BomHttpTarget, bom_router};
use erpx_manufacturing_server::public::production_order_command::{
    CommercialProductionOrderPurchaseGate, DenyProductionOrderReportPostingPort,
    HoldingProductionOrderIdentityPort, PgProductionOrderBackend,
    ProductionOrderReportPostingPort, SessionProductionOrderActorSource,
};
use erpx_manufacturing_server::public::production_root::{
    ProductionRootHttpTarget, production_root_router,
};
use erpx_manufacturing_server::public::specification::{SpecificationHttpTarget, specification_router};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::manufacturing::{
    ManufacturingBackend, ManufacturingConfiguration, ManufacturingService, ProductionRootBackendImpl,
};
use erpx_platform_composition::manufacturing_order_commands::{
    ManufacturingOrderCommand, ManufacturingReportPostingPort,
};
use erpx_platform_composition::manufacturing_order_http::{
    ManufacturingOrderHttpTarget, manufacturing_order_http_router,
};
use erpx_platform_composition::manufacturing_owner_writes::ManufacturingProfileBackend;
use erpx_planning_server::public::planning_command_http::{PlanningCommandHttpTarget, planning_command_router};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", token.expose()),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            assignment.to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            assignment_version.to_owned(),
        ),
    ];
    if let Some(key) = key {
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
    }
    headers
}

fn exchange(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .expect("write timeout");
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\n");
    for (name, value) in &headers {
        if !name.eq_ignore_ascii_case("host") {
            req.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = &body {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    req.push_str("connection: close\r\n\r\n");
    if let Some(body) = &body {
        req.push_str(body);
    }
    stream.write_all(req.as_bytes()).expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let text = String::from_utf8(raw).expect("response utf8");
    let (head, reply) = text.split_once("\r\n\r\n").expect("response head");
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse().ok())
        .expect("response status");
    let value: serde_json::Value =
        serde_json::from_str(reply).unwrap_or_else(|_| panic!("response json: {reply}"));
    (status, value)
}

async fn call(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let method = method.to_owned();
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || exchange(addr, &method, &path, headers, body))
        .await
        .expect("http exchange task")
}

async fn serve(app: axum::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("test server addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

async fn grant(p: &review::Prepared, revision: i64, permissions: &[&str], version: i64) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)",
    )
    .bind(serde_json::to_string(&permissions).unwrap())
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE iam_roles SET published_revision=$1 WHERE company_id='*' AND id='custom_finance_review'",
    )
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET modules_json='[\"finance\",\"manufacturing\",\"planning\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"manufacturing\",\"planning\"]' WHERE id='finance-fixture-b'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_version=$1 WHERE assignment_id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
}

async fn package_grant(p: &review::Prepared, event_id: &str) {
    let pool = p.system.holdings[0].raw();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','manufacturing',1,'active',0,9000000000000,1,'Synthetic Manufacturing purchase','Public synthetic evidence',0) ON CONFLICT DO NOTHING",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id='manufacturing'",
    )
    .bind(event_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,tracking_mode) \
         VALUES('output','company','OUT','Bounded output','each',1000,0,'active',1,'none'),\
         ('material-a','company','MA','Material A','each',100,0,'active',1,'none'),\
         ('material-b','company','MB','Material B','each',250,0,'active',1,'none') ON CONFLICT DO NOTHING;\
         INSERT INTO production_resources(id,company_id,branch_id,code,name,daily_minutes,work_weekdays_json,status,version,created_by,created_at,updated_at) \
         VALUES('resource','company','branch','CELL','Assembly cell',480,'[1,2,3,4,5]','active',1,'fixture-a',10,20) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) \
         VALUES('warehouse-04','company','branch','WH04','Warehouse 04','active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) \
         VALUES('warehouse-04','material-a',100000,50000,1),('warehouse-04','material-b',100000,50000,1) \
         ON CONFLICT (warehouse_id,product_id) DO NOTHING;\
         INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) \
         VALUES('chart-04','company','Main 04','THB','accrual','fixture-a',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at) \
         VALUES('acct04-inv','company','chart-04','1001','Inventory','asset','THB',0,0),\
         ('acct04-wip','company','chart-04','1002','WIP','asset','THB',0,0),\
         ('acct04-lab','company','chart-04','6001','Labor','expense','THB',0,0),\
         ('acct04-ovh','company','chart-04','6002','Overhead','expense','THB',0,0),\
         ('acct04-scr','company','chart-04','6003','Scrap','expense','THB',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) \
         VALUES('period-04','company','January 2027','2027-01-01','2027-01-31',0);\
         INSERT INTO manufacturing_accounting_profiles(id,company_id,chart_id,currency,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id,scrap_account_id,status,version,created_by,reviewed_by,created_at,updated_at) \
         VALUES('profile-04','company','chart-04','THB','acct04-inv','acct04-wip','acct04-lab','acct04-ovh','acct04-scr','approved',2,'creator-04','reviewer-04',1,1);\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at) \
         VALUES('fx-04','company','THB','2027-01-15',36,'fixture-a',1);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) \
         VALUES('company','chart-04','THB','acct04-inv','acct04-inv','acct04-inv','acct04-inv','acct04-wip','acct04-lab','acct04-lab','acct04-lab','acct04-inv') \
         ON CONFLICT (company_id) DO UPDATE SET chart_id=EXCLUDED.chart_id,currency=EXCLUDED.currency,inventory_account_id=EXCLUDED.inventory_account_id",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    package_grant(p, "mfg04-manufacturing-grant").await;
}

const CREATE_BODY: &str = r#"{"name":"Drive assembly","mode":"bom","outputProductId":"output","batchQuantity":"10","expectedYieldBps":9800,"lines":[{"productId":"material-a","quantity":"1.5","substitutionGroup":"secondary"},{"productId":"material-b","quantity":"2.5"}],"operations":[{"resourceId":"resource","name":"Assemble","setupMinutes":5,"runMinutesPerBatch":30}]}"#;

fn router_with(
    p: &review::Prepared,
    posting: Arc<dyn ProductionOrderReportPostingPort>,
) -> axum::Router {
    let service = ManufacturingService::new(
        p.authorizer.clone(),
        ManufacturingConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(ManufacturingBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    ));
    let order_command = Arc::new(ManufacturingOrderCommand {
        authorizer: p.authorizer.clone(),
        holding: erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
        company: erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        clock: p.system.scenario.clock.clone(),
    });
    let order_router = manufacturing_order_http_router(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        vec![ManufacturingOrderHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            command: order_command,
        }],
    )
    .unwrap();
    let identity_port = Arc::new(HoldingProductionOrderIdentityPort::new(
        p.authorizer.clone(),
        review::account::fixture::account::policy(),
    ));
    let actors = Arc::new(
        SessionProductionOrderActorSource::new(
            identity_port,
            "acme.example.test",
            "acme",
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        )
        .unwrap(),
    );
    let gate = Arc::new(CommercialProductionOrderPurchaseGate::new(
        erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
        PackageEnforcementMode::Disabled,
    ));
    let orders_backend = Arc::new(PgProductionOrderBackend::new(
        p.system.holdings[0].clone(),
        erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        actors,
        gate,
        posting,
        p.system.scenario.clock.clone(),
    ));
    let wave3_backend = Arc::new(ManufacturingProfileBackend::new(
        p.system.holdings[0].clone(),
        p.system.scenario.clock.clone(),
    ));
    let root_backend = Arc::new(ProductionRootBackendImpl::new(
        backend.clone(),
        order_router.clone(),
        wave3_backend,
        orders_backend,
    ));
    specification_router(vec![SpecificationHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    }])
    .unwrap()
    .merge(
        bom_router(vec![BomHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        }])
        .unwrap(),
    )
    .merge(
        planning_command_router(vec![PlanningCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        }])
        .unwrap(),
    )
    .merge(
        production_root_router(vec![ProductionRootHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: root_backend,
        }])
        .unwrap(),
    )
    .merge(order_router)
}

fn router(p: &review::Prepared) -> axum::Router {
    router_with(
        p,
        Arc::new(ManufacturingReportPostingPort::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            p.system.scenario.clock.clone(),
        )),
    )
}

fn router_deny(p: &review::Prepared) -> axum::Router {
    router_with(p, Arc::new(DenyProductionOrderReportPostingPort))
}

async fn case_counts(pool: &sqlx::PgPool, id: &str) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn debit_sum(pool: &sqlx::PgPool, journal_id: &str, account_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(debit_minor),0)::bigint FROM finance_journal_lines WHERE journal_id=$1 AND account_id=$2",
    )
    .bind(journal_id)
    .bind(account_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn credit_sum(pool: &sqlx::PgPool, journal_id: &str, account_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(credit_minor),0)::bigint FROM finance_journal_lines WHERE journal_id=$1 AND account_id=$2",
    )
    .bind(journal_id)
    .bind(account_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

// Second-order drive for the S3 remaining cases: planning approval,
// reserve, issue and complete-operation, ending in_progress at
// base version + 3 with material costs (400, 0, 0, None, None).
async fn extra_order(
    p: &review::Prepared,
    addr: std::net::SocketAddr,
    spec_id: &str,
    operation_id: &str,
    tag: &str,
) -> (String, i64) {
    let pool = p.system.holdings[0].raw();
    let maker = |key: &str| json_headers(&p.maker_token, "finance-fixture-a", "6", key);
    let reviewer = |key: &str| json_headers(&p.reviewer_token, "finance-fixture-b", "3", key);
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO planning_scenarios(id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,status,created_by,version,created_at,updated_at,context_json) \
             VALUES('mfg04-scenario-{tag}','company','branch','warehouse-04','{spec_id}',2,2000,'2027-01-20',120,'[]','calculated','planner-04',1,100,300,'{{\"incomingSupply\":[],\"stock\":[],\"allocations\":[],\"operations\":[]}}');\
             INSERT INTO planning_recommendations(id,scenario_id,scenario_version,recommended_quantity_milli,required_minutes,feasible_date,status,created_by,reviewed_by,version,created_at,updated_at) \
             VALUES('mfg04-rec-{tag}','mfg04-scenario-{tag}',1,2000,60,'2027-01-20','proposed','planner-04',NULL,1,100,300)"
    )))
    .execute(pool)
    .await
    .unwrap();
    let (status, approved) = call(
        addr,
        "POST",
        &format!("/api/v1/holdings/acme/planning/recommendations/mfg04-rec-{tag}"),
        reviewer(&format!("mfgcase-{tag}-approve-1")),
        Some(
            r#"{"action":"approve","expectedVersion":1,"reason":"Independent planning review for case order."}"#
                .to_owned(),
        ),
    )
    .await;
    assert_eq!(status, 200, "{approved}");
    let order_id = approved["data"]["orderId"]
        .as_str()
        .expect("order id")
        .to_owned();
    let (status0, version) = order_row(pool, &order_id).await;
    assert_eq!(status0, "planned");
    let reserve_body = format!(
        r#"{{"entity":"order","id":"{order_id}","action":"reserve","expectedVersion":{version},"expiresAt":1800000060000,"reason":"Reserve materials for case order."}}"#
    );
    let (status, reserved) = call(
        addr,
        "POST",
        "/api/v1/holdings/acme/production",
        maker(&format!("mfgcase-{tag}-reserve-1")),
        Some(reserve_body),
    )
    .await;
    assert_eq!(status, 200, "{reserved}");
    assert_eq!(reserved["data"]["status"], "reserved", "{reserved}");
    assert_eq!(reserved["data"]["version"], version + 1, "{reserved}");
    let issue_body = format!(
        r#"{{"expectedVersion":{},"reason":"Issue reserved materials to production.","entryDate":"2027-01-15","materialLotAllocations":[]}}"#,
        version + 1
    );
    let (status, issued) = call(
        addr,
        "POST",
        &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/issue"),
        maker(&format!("mfgcase-{tag}-issue-1")),
        Some(issue_body),
    )
    .await;
    assert_eq!(status, 200, "{issued}");
    assert_eq!(issued["data"]["status"], "in_progress", "{issued}");
    assert_eq!(issued["data"]["version"], version + 2, "{issued}");
    assert!(issued["data"]["journalId"].as_str().is_some_and(|v| !v.is_empty()), "{issued}");
    let complete_body = format!(
        r#"{{"entity":"order","id":"{order_id}","action":"complete-operation","expectedVersion":{},"reason":"Complete routing operation on cell.","entryDate":"2027-01-15","operationId":"{operation_id}","laborMinutes":30,"machineMinutes":10}}"#,
        version + 2
    );
    let (status, completed_op) = call(
        addr,
        "POST",
        "/api/v1/holdings/acme/production",
        maker(&format!("mfgcase-{tag}-complete-1")),
        Some(complete_body),
    )
    .await;
    assert_eq!(status, 200, "{completed_op}");
    assert_eq!(completed_op["data"]["status"], "in_progress", "{completed_op}");
    assert_eq!(completed_op["data"]["version"], version + 3, "{completed_op}");
    (order_id, version)
}


fn json_headers(
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment: &str,
    version: &str,
    key: &str,
) -> Vec<(String, String)> {
    let mut h = hdrs(token, assignment, version, Some(key));
    h.push(("content-type".to_owned(), "application/json".to_owned()));
    h
}

async fn order_row(pool: &sqlx::PgPool, id: &str) -> (String, i64) {
    sqlx::query_as("SELECT status,version::bigint FROM manufacturing_orders WHERE id=$1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn stock_row(pool: &sqlx::PgPool, product_id: &str) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT quantity_milli,value_minor,version::bigint FROM commerce_stock \
         WHERE warehouse_id='warehouse-04' AND product_id=$1",
    )
    .bind(product_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn order_costs(
    pool: &sqlx::PgPool,
    id: &str,
) -> (i64, i64, i64, Option<i64>, Option<i64>) {
    sqlx::query_as(
        "SELECT material_cost_minor,labor_cost_minor,overhead_cost_minor,\
         reported_output_milli,reported_scrap_milli FROM manufacturing_orders WHERE id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn reservation_expiry(pool: &sqlx::PgPool, id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT expires_at FROM manufacturing_material_reservations \
         WHERE order_id=$1 AND product_id='material-b'",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn manufacturing_live_order_drive_reserve_issue_complete_report_pass_qc() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "records.read",
                "records.write",
                "records.review",
                "module.manufacturing.read",
                "module.planning.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let pool = p.system.holdings[0].raw();
        let addr = serve(router(&p)).await;
        let maker = |key: &str| json_headers(&p.maker_token, "finance-fixture-a", "4", key);
        let reviewer = |key: &str| json_headers(&p.reviewer_token, "finance-fixture-b", "3", key);

        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/manufacturing/specifications",
            maker("mfg04-spec-1"),
            Some(CREATE_BODY.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let spec_id = created["data"]["id"].as_str().expect("spec id").to_owned();
        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{spec_id}"),
            reviewer("mfg04-spec-approve-1"),
            Some(r#"{"action":"approve","expectedVersion":1,"reason":"Independent review of drive specification."}"#.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["status"], "approved", "{approved}");

        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT INTO planning_scenarios(id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,status,created_by,version,created_at,updated_at,context_json) \
             VALUES('mfg04-scenario','company','branch','warehouse-04','{spec_id}',2,2000,'2027-01-20',120,'[]','calculated','planner-04',1,100,300,'{{\"incomingSupply\":[],\"stock\":[],\"allocations\":[],\"operations\":[]}}');\
             INSERT INTO planning_recommendations(id,scenario_id,scenario_version,recommended_quantity_milli,required_minutes,feasible_date,status,created_by,reviewed_by,version,created_at,updated_at) \
             VALUES('mfg04-rec','mfg04-scenario',1,2000,60,'2027-01-20','proposed','planner-04',NULL,1,100,300)"
        )))
        .execute(pool)
        .await
        .unwrap();

        let (status, plan) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/planning/recommendations/mfg04-rec",
            reviewer("mfg04-approve-1"),
            Some(r#"{"action":"approve","expectedVersion":1,"reason":"Independent planning review for drive order."}"#.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{plan}");
        let order_id = plan["data"]["orderId"]
            .as_str()
            .expect("order id")
            .to_owned();
        let (status0, version0) = order_row(pool, &order_id).await;
        assert_eq!(status0, "planned");
        let operation_id: String = sqlx::query_scalar(
            "SELECT id FROM manufacturing_specification_operations WHERE specification_id=$1 ORDER BY ordinal LIMIT 1",
        )
        .bind(&spec_id)
        .fetch_one(pool)
        .await
        .unwrap();

        // Negative actor (v4.2 adjunct): the same authenticated worker
        // after a read-only role re-publish must be denied on every drive
        // contract and leave every row untouched. Attempts carry the
        // correct expectedVersion, so a passed gate would mutate the
        // planned order and break the reserve below.
        let denied_before: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM manufacturing_material_reservations WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_operation_events WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type LIKE 'manufacturing%')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        grant(
            &p,
            3,
            &[
                "finance.read",
                "records.read",
                "module.manufacturing.read",
                "module.planning.read",
            ],
            5,
        )
        .await;
        let denied = |key: &str| json_headers(&p.maker_token, "finance-fixture-a", "5", key);
        let denied_reserve_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"reserve","expectedVersion":{version0},"expiresAt":1800000060000,"reason":"Denied reserve attempt must fail."}}"#
        );
        let (status, denied_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            denied("mfgneg-reserve-1"),
            Some(denied_reserve_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_reply}");
        let denied_issue_body = format!(
            r#"{{"expectedVersion":{version0},"reason":"Denied issue attempt must fail.","entryDate":"2027-01-15","materialLotAllocations":[]}}"#
        );
        let (status, denied_reply) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/issue"),
            denied("mfgneg-issue-1"),
            Some(denied_issue_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_reply}");
        let denied_pass_body = format!(
            r#"{{"expectedVersion":{version0},"reason":"Denied pass-qc attempt must fail.","entryDate":"2027-01-15","outputLotAllocations":[]}}"#
        );
        let (status, denied_reply) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/pass-qc"),
            denied("mfgneg-passqc-1"),
            Some(denied_pass_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_reply}");
        assert_eq!(
            order_row(pool, &order_id).await,
            ("planned".to_owned(), version0)
        );
        let denied_after: (i64, i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM manufacturing_material_reservations WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_operation_events WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type LIKE 'manufacturing%'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('mfgneg-reserve-1','mfgneg-issue-1','mfgneg-passqc-1')),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id IN ('mfgneg-reserve-1','mfgneg-issue-1','mfgneg-passqc-1')),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ('mfgneg-reserve-1','mfgneg-issue-1','mfgneg-passqc-1'))",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            (
                denied_after.0,
                denied_after.1,
                denied_after.2,
                denied_after.3,
                denied_after.4
            ),
            denied_before
        );
        assert_eq!((denied_after.5, denied_after.6, denied_after.7), (0, 0, 0));
        grant(
            &p,
            4,
            &[
                "finance.read",
                "records.read",
                "records.write",
                "records.review",
                "module.manufacturing.read",
                "module.planning.read",
            ],
            6,
        )
        .await;
        let maker = |key: &str| json_headers(&p.maker_token, "finance-fixture-a", "6", key);
        // insufficient-stock reserve rolls back every line (own fixture stock only)
        let reserve_events_before: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE commerce_stock SET quantity_milli=400 WHERE warehouse_id='warehouse-04' AND product_id='material-b'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(stock_row(pool, "material-b").await, (400, 50000, 1));
        assert_eq!(stock_row(pool, "material-a").await, (100000, 50000, 1));
        let short_reserve = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"reserve","expectedVersion":{version0},"expiresAt":1800000060000,"reason":"Reserve must fail on short material-b stock."}}"#
        );
        let (status, short_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-reserve-insufficient-1"),
            Some(short_reserve),
        )
        .await;
        assert_eq!(status, 409, "{short_reply}");
        assert_eq!(short_reply["error"]["code"], "CONFLICT", "{short_reply}");
        assert_eq!(
            order_row(pool, &order_id).await,
            ("planned".to_owned(), version0)
        );
        let short_reservations: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_material_reservations WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(short_reservations, 0);
        let reserve_events_after: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(reserve_events_after, reserve_events_before);
        assert_eq!(stock_row(pool, "material-b").await, (400, 50000, 1));
        sqlx::query(
            "UPDATE commerce_stock SET quantity_milli=100000 WHERE warehouse_id='warehouse-04' AND product_id='material-b'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(stock_row(pool, "material-b").await, (100000, 50000, 1));

        // reserve -> reserved (production root, server order backend)
        let reserve_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"reserve","expectedVersion":{version0},"expiresAt":1800000060000,"reason":"Reserve materials for drive order."}}"#
        );
        let (status, reserved) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-reserve-1"),
            Some(reserve_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{reserved}");
        assert_eq!(reserved["data"]["status"], "reserved", "{reserved}");
        assert_eq!(reserved["data"]["version"], version0 + 1, "{reserved}");
        let reservations: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_material_reservations WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(reservations, 2);
        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-reserve-1"),
            Some(reserve_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], reserved["data"], "{replay}");
        assert_eq!(order_row(pool, &order_id).await, ("reserved".to_owned(), version0 + 1));

        // stale issue writes nothing
        let stale = format!(
            r#"{{"expectedVersion":{version0},"reason":"Stale issue attempt must fail.","entryDate":"2027-01-15","materialLotAllocations":[]}}"#
        );
        let (status, stale_reply) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/issue"),
            maker("mfg04-issue-stale"),
            Some(stale),
        )
        .await;
        assert_ne!(status, 200, "{stale_reply}");
        assert_eq!(order_row(pool, &order_id).await, ("reserved".to_owned(), version0 + 1));

        // expired-reservation issue rolls back: nothing consumed or posted.
        // Stock below the reserved quantity is unreachable without disabling
        // production guards (pos_reserved_stock_guard plus the reservation
        // availability trigger keep stock >= active reservations), so this
        // leg lapses only this order's material-b reservation row, scoped by
        // order_id and product, and restores it after the denied call. No
        // trigger is altered; every production guard stays enabled.
        let issue_journals_before: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type LIKE 'manufacturing%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let issue_postings_before: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let issue_events_before: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let issue_stock_a_before = stock_row(pool, "material-a").await;
        let issue_expiry_before = reservation_expiry(pool, &order_id).await;
        assert_eq!(issue_expiry_before, 1800000060000);
        let lapsed = sqlx::query(
            "UPDATE manufacturing_material_reservations SET expires_at=1 \
             WHERE order_id=$1 AND product_id='material-b'",
        )
        .bind(&order_id)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(lapsed.rows_affected(), 1);
        assert_eq!(reservation_expiry(pool, &order_id).await, 1);
        let issue_stock_b_lapsed = stock_row(pool, "material-b").await;
        assert_eq!(issue_stock_b_lapsed.0, 100000);
        assert_eq!(issue_stock_b_lapsed.1, 50000);
        let short_issue = format!(
            r#"{{"expectedVersion":{},"reason":"Issue must fail on lapsed material-b reservation.","entryDate":"2027-01-15","materialLotAllocations":[]}}"#,
            version0 + 1
        );
        let (status, short_reply) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/issue"),
            maker("mfg04-issue-insufficient-1"),
            Some(short_issue),
        )
        .await;
        assert_eq!(status, 409, "{short_reply}");
        assert_eq!(
            short_reply["error"]["code"], "MATERIAL_RESERVATION_REQUIRED",
            "{short_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("reserved".to_owned(), version0 + 1)
        );
        let unconsumed: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_material_reservations WHERE order_id=$1 AND consumed_milli=0 AND released_milli=0",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(unconsumed, 2);
        assert_eq!(stock_row(pool, "material-a").await, issue_stock_a_before);
        assert_eq!(stock_row(pool, "material-b").await, issue_stock_b_lapsed);
        let issue_journals_after: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type LIKE 'manufacturing%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(issue_journals_after, issue_journals_before);
        let issue_postings_after: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(issue_postings_after, issue_postings_before);
        let issue_events_after: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(issue_events_after, issue_events_before);
        assert_eq!(reservation_expiry(pool, &order_id).await, 1);
        let restored = sqlx::query(
            "UPDATE manufacturing_material_reservations SET expires_at=$1 \
             WHERE order_id=$2 AND product_id='material-b'",
        )
        .bind(issue_expiry_before)
        .bind(&order_id)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(restored.rows_affected(), 1);
        assert_eq!(
            reservation_expiry(pool, &order_id).await,
            issue_expiry_before
        );
        let stock_b_restored = stock_row(pool, "material-b").await;
        assert_eq!(stock_b_restored.0, 100000);
        assert_eq!(stock_b_restored.1, 50000);

        // issue -> in_progress (native order command, lot/journal posting)
        let issue_body = format!(
            r#"{{"expectedVersion":{},"reason":"Issue reserved materials to production.","entryDate":"2027-01-15","materialLotAllocations":[]}}"#,
            version0 + 1
        );
        let (status, issued) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/issue"),
            maker("mfg04-issue-1"),
            Some(issue_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{issued}");
        assert_eq!(issued["data"]["status"], "in_progress", "{issued}");
        assert_eq!(issued["data"]["version"], version0 + 2, "{issued}");
        assert!(issued["data"]["journalId"].as_str().is_some_and(|v| !v.is_empty()), "{issued}");
        let (status, replay) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/issue"),
            maker("mfg04-issue-1"),
            Some(issue_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], issued["data"], "{replay}");
        let consumed: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_material_reservations WHERE order_id=$1 AND consumed_milli>0",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(consumed, 2);
        assert_eq!(order_row(pool, &order_id).await, ("in_progress".to_owned(), version0 + 2));
        assert_eq!(
            order_costs(pool, &order_id).await,
            (400, 0, 0, None, None),
            "material-a 150 + material-b 250 minor at issue"
        );

        // complete-operation -> in_progress (version advances, one event)
        let complete_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"complete-operation","expectedVersion":{},"reason":"Complete routing operation on cell.","entryDate":"2027-01-15","operationId":"{operation_id}","laborMinutes":30,"machineMinutes":10}}"#,
            version0 + 2
        );
        let (status, completed_op) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-complete-1"),
            Some(complete_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{completed_op}");
        assert_eq!(completed_op["data"]["status"], "in_progress", "{completed_op}");
        assert_eq!(completed_op["data"]["version"], version0 + 3, "{completed_op}");
        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-complete-1"),
            Some(complete_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], completed_op["data"], "{replay}");
        let op_events: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_operation_events WHERE order_id=$1 AND operation_id=$2",
        )
        .bind(&order_id)
        .bind(&operation_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(op_events, 1);

        // S3 proof legs (mfgproofkit61): every denied attempt below runs
        // at version0 + 3 with its own idempotency key and must leave the
        // order, its costs, report journals, postings, movements, events
        // and receipts untouched; the happy positive-cost report then
        // advances the order exactly once. No guard is disabled; fixture
        // mutations touch only this drive's own rows and are restored.
        let proof_before: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let proof_costs_before = order_costs(pool, &order_id).await;
        assert_eq!(proof_costs_before, (400, 0, 0, None, None));
        assert_eq!(proof_before.3, 0);

        // Missing-period denial: no open period covers 2027-02-15.
        let period_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report in a month with no open Finance period must fail.","entryDate":"2027-02-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            version0 + 3
        );
        let (status, period_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgproof-period-1"),
            Some(period_body),
        )
        .await;
        assert_eq!(status, 422, "{period_reply}");
        assert_eq!(
            period_reply["error"]["code"], "MANUFACTURING_PERIOD_REQUIRED",
            "{period_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);
        let period_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(period_counts, proof_before);
        let period_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgproof-period-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(period_receipts, 0);

        // Closed-period-covered date: the open period resolves, but
        // Finance fail-closes a date also covered by a closed period.
        let closed_inserted = sqlx::query(
            "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('proof-closed','company','Proof closed Jan 2027','2027-01-18','2027-01-22','closed',0)",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(closed_inserted.rows_affected(), 1);
        let closed_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report on a closed-period-covered date must fail closed.","entryDate":"2027-01-20","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            version0 + 3
        );
        let (status, closed_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgproof-closed-1"),
            Some(closed_body),
        )
        .await;
        assert_eq!(status, 409, "{closed_reply}");
        assert_eq!(
            closed_reply["error"]["code"], "PERIOD_CLOSED",
            "{closed_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);
        let closed_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(closed_counts, proof_before);
        let closed_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgproof-closed-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(closed_receipts, 0);
        let closed_deleted = sqlx::query(
            "DELETE FROM finance_periods WHERE id='proof-closed'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(closed_deleted.rows_affected(), 1);

        // Missing approved accounting profile (finance60 case 6).
        let no_profile = sqlx::query(
            "UPDATE manufacturing_accounting_profiles SET status='draft' WHERE id='profile-04'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(no_profile.rows_affected(), 1);
        let no_profile_status: String = sqlx::query_scalar(
            "SELECT status FROM manufacturing_accounting_profiles WHERE id='profile-04'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(no_profile_status, "draft");
        let profile_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report without an approved accounting profile must fail.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            version0 + 3
        );
        let (status, profile_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgproof-profile-1"),
            Some(profile_body),
        )
        .await;
        assert_eq!(status, 422, "{profile_reply}");
        assert_eq!(
            profile_reply["error"]["code"], "MANUFACTURING_ACCOUNTING_REQUIRED",
            "{profile_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);
        let profile_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(profile_counts, proof_before);
        let profile_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgproof-profile-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(profile_receipts, 0);
        let profile_restored = sqlx::query(
            "UPDATE manufacturing_accounting_profiles SET status='approved' WHERE id='profile-04'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(profile_restored.rows_affected(), 1);
        let profile_status: String = sqlx::query_scalar(
            "SELECT status FROM manufacturing_accounting_profiles WHERE id='profile-04'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(profile_status, "approved");

        // Inactive labor account (finance60 case 6).
        let inactive = sqlx::query(
            "UPDATE finance_accounts SET status='inactive' WHERE id='acct04-lab'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(inactive.rows_affected(), 1);
        let inactive_status: String = sqlx::query_scalar(
            "SELECT status FROM finance_accounts WHERE id='acct04-lab'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(inactive_status, "inactive");
        let account_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report with an inactive labor account must fail.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            version0 + 3
        );
        let (status, account_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgproof-account-1"),
            Some(account_body),
        )
        .await;
        assert_eq!(status, 422, "{account_reply}");
        assert_eq!(
            account_reply["error"]["code"], "ACCOUNT_INVALID",
            "{account_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);
        let account_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(account_counts, proof_before);
        let account_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgproof-account-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(account_receipts, 0);
        let account_restored = sqlx::query(
            "UPDATE finance_accounts SET status='active' WHERE id='acct04-lab'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(account_restored.rows_affected(), 1);
        let account_status: String = sqlx::query_scalar(
            "SELECT status FROM finance_accounts WHERE id='acct04-lab'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(account_status, "active");

        // Delta overflow: labor is exactly i64::MAX minor, overhead 1.
        let overflow_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report whose conversion-cost total overflows must fail.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"92233720368547758.07","overheadCost":"0.01"}}"#,
            version0 + 3
        );
        let (status, overflow_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgproof-overflow-1"),
            Some(overflow_body),
        )
        .await;
        assert_eq!(status, 422, "{overflow_reply}");
        assert_eq!(
            overflow_reply["error"]["code"], "MONEY_OVERFLOW",
            "{overflow_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);
        let overflow_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(overflow_counts, proof_before);
        let overflow_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgproof-overflow-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(overflow_receipts, 0);

        // Cumulative overflow (finance60 B2 pin): prior labor is
        // i64::MAX-10 minor and the delta is 20 minor.
        let cum_fixture = sqlx::query(
            "UPDATE manufacturing_orders SET labor_cost_minor=9223372036854775797 WHERE id=$1",
        )
        .bind(&order_id)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(cum_fixture.rows_affected(), 1);
        assert_eq!(
            order_costs(pool, &order_id).await,
            (400, 9223372036854775797, 0, None, None)
        );
        let cumoverflow_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report overflowing the cumulative labor cost must fail.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"0.20","overheadCost":"0"}}"#,
            version0 + 3
        );
        let (status, cumoverflow_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgproof-cumoverflow-1"),
            Some(cumoverflow_body),
        )
        .await;
        assert_eq!(status, 422, "{cumoverflow_reply}");
        assert_eq!(
            cumoverflow_reply["error"]["code"], "MONEY_OVERFLOW",
            "{cumoverflow_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        let cumoverflow_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cumoverflow_counts, proof_before);
        let cumoverflow_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgproof-cumoverflow-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cumoverflow_receipts, 0);
        assert_eq!(
            order_costs(pool, &order_id).await,
            (400, 9223372036854775797, 0, None, None),
            "denied cumulative-overflow report must not move the order row"
        );
        let cum_restored = sqlx::query(
            "UPDATE manufacturing_orders SET labor_cost_minor=0 WHERE id=$1",
        )
        .bind(&order_id)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(cum_restored.rows_affected(), 1);
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);

        // Mid-persist rollback (atomic60 G2): a fixture journal already
        // owns the deterministic id journal-mfg04-report-1, so the
        // persist-phase journal insert fails after the output-report
        // write and receipt insert inside the same transaction. The
        // whole unit must roll back; removing the fixture row and
        // retrying the identical key/body is the happy report below.
        let collision = sqlx::query(
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES('journal-mfg04-report-1','company','chart-04','period-04','J-mfg04-report-1','2027-01-20','THB',NULL,'manufacturing_report',$1,'Fixture collision for mid-persist rollback proof.',0,'draft','fixture-a','fixture-a',0,0,0)",
        )
        .bind(&order_id)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(collision.rows_affected(), 1);
        let report_journals_before: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_journals_before, proof_before.0 + 1);
        let report_body = format!(
            r#"{{"entity":"order","id":"{order_id}","action":"report","expectedVersion":{},"reason":"Report finished output quantity.","entryDate":"2027-01-20","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            version0 + 3
        );
        let (status, collision_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-report-1"),
            Some(report_body.clone()),
        )
        .await;
        assert_eq!(status, 503, "{collision_reply}");
        assert_eq!(
            collision_reply["error"]["code"], "PRODUCTION_ORDER_UNAVAILABLE",
            "{collision_reply}"
        );
        assert_eq!(
            order_row(pool, &order_id).await,
            ("in_progress".to_owned(), version0 + 3)
        );
        assert_eq!(order_costs(pool, &order_id).await, proof_costs_before);
        let collision_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(collision_counts, (proof_before.0 + 1, proof_before.1, proof_before.2, proof_before.3));
        let collision_memo: String = sqlx::query_scalar(
            "SELECT memo FROM finance_journals WHERE id='journal-mfg04-report-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(collision_memo, "Fixture collision for mid-persist rollback proof.");
        let collision_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id LIKE 'mfg-movement-mfg04-report-1-%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(collision_snapshots, 0);
        let collision_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfg04-report-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(collision_receipts, 0);
        let collision_removed = sqlx::query(
            "DELETE FROM finance_journals WHERE id='journal-mfg04-report-1'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(collision_removed.rows_affected(), 1);
        let collision_left: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE id='journal-mfg04-report-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(collision_left, 0);

        // Overlapping open periods resolve to the latest start_date
        // (finance60 case 2): the happy report lands in proof-overlap.
        let overlap_inserted = sqlx::query(
            "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('proof-overlap','company','Proof overlap Jan 2027','2027-01-16','2027-01-31','open',0)",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(overlap_inserted.rows_affected(), 1);
        // report -> awaiting_qc (maker reports; reviewer must pass QC).
        // Nonzero conversion costs: laborCost "10" and overheadCost "5"
        // are 1000 and 500 minor units, so the report total is 1500.
        let (status, reported) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-report-1"),
            Some(report_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{reported}");
        assert_eq!(reported["data"]["status"], "awaiting_qc", "{reported}");
        assert_eq!(reported["data"]["version"], version0 + 4, "{reported}");
        assert_eq!(reported["data"]["journalId"], "journal-mfg04-report-1", "{reported}");
        assert_eq!(
            order_costs(pool, &order_id).await,
            (400, 1000, 500, Some(2000), Some(0)),
            "material 400 + labor 1000 + overhead 500, output 2 units"
        );
        let report_postings: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1 AND phase='report'",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_postings, 1);
        let report_posting: (i64, i64) = sqlx::query_as(
            "SELECT source_order_version::bigint,amount_minor FROM manufacturing_order_postings WHERE order_id=$1 AND phase='report'",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_posting, (version0 + 4, 1500));
        let report_journals_after: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_journals_after, proof_before.0 + 1);
        let report_period: String = sqlx::query_scalar(
            "SELECT period_id FROM finance_journals WHERE id='journal-mfg04-report-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_period, "proof-overlap");
        let labor_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='labor' AND amount_minor=1000",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_movements, 1);
        let overhead_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='overhead' AND amount_minor=500",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(overhead_movements, 1);
        let report_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id LIKE 'mfg-movement-mfg04-report-1-%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_snapshots, 2);
        let happy_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            happy_counts,
            (
                proof_before.0 + 1,
                proof_before.1 + 1,
                proof_before.2 + 2,
                proof_before.3 + 1
            )
        );
        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfg04-report-1"),
            Some(report_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], reported["data"], "{replay}");
        assert_eq!(
            order_costs(pool, &order_id).await,
            (400, 1000, 500, Some(2000), Some(0))
        );
        let replay_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_report'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(replay_counts, happy_counts);
        let report_events: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_events WHERE order_id=$1 AND action='report'",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(report_events, 1);

        // pass-qc -> completed (independent reviewer)
        let pass_body = format!(
            r#"{{"expectedVersion":{},"reason":"Independent QC acceptance of reported output.","entryDate":"2027-01-15","outputLotAllocations":[]}}"#,
            version0 + 4
        );
        let (status, passed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/pass-qc"),
            reviewer("mfg04-passqc-1"),
            Some(pass_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{passed}");
        assert_eq!(passed["data"]["status"], "completed", "{passed}");
        assert_eq!(passed["data"]["version"], version0 + 5, "{passed}");
        assert!(passed["data"]["journalId"].as_str().is_some_and(|v| !v.is_empty()), "{passed}");
        let (status, replay) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/orders/{order_id}/pass-qc"),
            reviewer("mfg04-passqc-1"),
            Some(pass_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], passed["data"], "{replay}");
        assert_eq!(order_row(pool, &order_id).await, ("completed".to_owned(), version0 + 5));
        let cost_snapshot: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT material_minor,labor_minor,overhead_minor,total_minor,output_quantity_milli,source_order_version::bigint FROM manufacturing_cost_snapshots WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            cost_snapshot,
            (400, 1000, 500, 1900, 2000, version0 + 5),
            "total 400 + 1000 + 500 = 1900 minor over 2000 milli output"
        );
        assert_eq!(stock_row(pool, "output").await, (2000, 1900, 1));

        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type LIKE 'manufacturing%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(journals >= 2, "issue+pass-qc journals: {journals}");
        let postings: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(postings >= 2, "issue+pass-qc postings: {postings}");

        // S3 remaining cases (mfgcases64): finance60 cases 3, 5 and 7
        // plus the chart-currency and deny-port legs deferred by
        // mfgproofkit61. Each succeeding shape consumes the single
        // in_progress report transition, so every shape drives its
        // own second order (extra_order) at its own base version;
        // denied legs run first on the zero order and consume
        // nothing. Fixture mutations touch only this drive's own
        // rows and are restored; the same-account profile row stays
        // as a draft (its guard blocks DELETE).
        let deny_addr = serve(router_deny(&p)).await;

        // Second order for the zero-total case (finance60 case 3).
        let (zero_id, zero_v) = extra_order(&p, addr, &spec_id, &operation_id, "zero").await;
        let zero_before = case_counts(pool, &zero_id).await;
        assert_eq!((zero_before.1, zero_before.2, zero_before.3), (1, 1, 0));
        let zero_costs_before = order_costs(pool, &zero_id).await;
        assert_eq!(zero_costs_before, (400, 0, 0, None, None));

        // Chart-currency denial (finance60 case 6): the chart's base
        // currency leaves THB. Finance prepare still succeeds (THB
        // journal currency against fx-04 evidence), so the executor
        // functional-currency guard in apply is what fails:
        // version_conflict 409 CONFLICT, zero writes, chart restored.
        let chart_usd = sqlx::query(
            "UPDATE finance_charts SET base_currency='USD' WHERE id='chart-04'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(chart_usd.rows_affected(), 1);
        let chart_currency: String = sqlx::query_scalar(
            "SELECT base_currency FROM finance_charts WHERE id='chart-04'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(chart_currency, "USD");
        let chart_body = format!(
            r#"{{"entity":"order","id":"{zero_id}","action":"report","expectedVersion":{},"reason":"Report under a non-THB chart must fail.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            zero_v + 3
        );
        let (status, chart_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-chart-1"),
            Some(chart_body),
        )
        .await;
        assert_eq!(status, 409, "{chart_reply}");
        assert_eq!(
            chart_reply["error"]["code"], "CONFLICT",
            "{chart_reply}"
        );
        assert_eq!(
            order_row(pool, &zero_id).await,
            ("in_progress".to_owned(), zero_v + 3)
        );
        assert_eq!(order_costs(pool, &zero_id).await, zero_costs_before);
        assert_eq!(case_counts(pool, &zero_id).await, zero_before);
        let chart_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgcase-chart-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(chart_receipts, 0);
        let chart_restored = sqlx::query(
            "UPDATE finance_charts SET base_currency='THB' WHERE id='chart-04'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(chart_restored.rows_affected(), 1);
        let chart_base: String = sqlx::query_scalar(
            "SELECT base_currency FROM finance_charts WHERE id='chart-04'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(chart_base, "THB");

        // Deny-port positive denial (finance60 case 6): the second
        // router carries DenyProductionOrderReportPostingPort, whose
        // prepare refuses every positive total with unavailable().
        let denypos_body = format!(
            r#"{{"entity":"order","id":"{zero_id}","action":"report","expectedVersion":{},"reason":"Positive report through the deny port must fail.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            zero_v + 3
        );
        let (status, denypos_reply) = call(
            deny_addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-denypos-1"),
            Some(denypos_body),
        )
        .await;
        assert_eq!(status, 503, "{denypos_reply}");
        assert_eq!(
            denypos_reply["error"]["code"], "PRODUCTION_ORDER_UNAVAILABLE",
            "{denypos_reply}"
        );
        assert_eq!(
            order_row(pool, &zero_id).await,
            ("in_progress".to_owned(), zero_v + 3)
        );
        assert_eq!(order_costs(pool, &zero_id).await, zero_costs_before);
        assert_eq!(case_counts(pool, &zero_id).await, zero_before);
        let denypos_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgcase-denypos-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denypos_receipts, 0);

        // Zero-total report with no covering period (finance60
        // case 3): entry 2027-02-15 has no open period, but a zero
        // total never reaches the posting port, so it succeeds
        // guard-only with journalId null and no financial rows.
        let zero_body = format!(
            r#"{{"entity":"order","id":"{zero_id}","action":"report","expectedVersion":{},"reason":"Zero-cost report with no covering period.","entryDate":"2027-02-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"0","overheadCost":"0"}}"#,
            zero_v + 3
        );
        let (status, zero_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-zero-1"),
            Some(zero_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{zero_reply}");
        assert_eq!(zero_reply["data"]["status"], "awaiting_qc", "{zero_reply}");
        assert_eq!(zero_reply["data"]["version"], zero_v + 4, "{zero_reply}");
        assert_eq!(zero_reply["data"]["journalId"], serde_json::Value::Null, "{zero_reply}");
        assert_eq!(
            order_costs(pool, &zero_id).await,
            (400, 0, 0, Some(2000), Some(0))
        );
        assert_eq!(
            case_counts(pool, &zero_id).await,
            (zero_before.0, zero_before.1, zero_before.2, zero_before.3 + 1)
        );
        let zero_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id LIKE 'mfg-movement-mfgcase-zero-1-%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(zero_snapshots, 0);
        let zero_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgcase-zero-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(zero_receipts, 1);
        let (status, zero_replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-zero-1"),
            Some(zero_body),
        )
        .await;
        assert_eq!(status, 200, "{zero_replay}");
        assert_eq!(zero_replay["data"], zero_reply["data"], "{zero_replay}");
        assert_eq!(
            case_counts(pool, &zero_id).await,
            (zero_before.0, zero_before.1, zero_before.2, zero_before.3 + 1)
        );
        assert_eq!(
            order_costs(pool, &zero_id).await,
            (400, 0, 0, Some(2000), Some(0))
        );

        // Labor-only order (finance60 cases 5 and 7).
        let (labor_id, labor_v) = extra_order(&p, addr, &spec_id, &operation_id, "labor").await;
        let labor_before = case_counts(pool, &labor_id).await;
        assert_eq!((labor_before.1, labor_before.2, labor_before.3), (1, 1, 0));
        assert_eq!(order_costs(pool, &labor_id).await, (400, 0, 0, None, None));

        // Labor-only report: one balanced journal, one labor
        // movement at filtered index 0, no overhead leg or movement.
        let labor_body = format!(
            r#"{{"entity":"order","id":"{labor_id}","action":"report","expectedVersion":{},"reason":"Report labor-only conversion cost.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"0"}}"#,
            labor_v + 3
        );
        let (status, labor_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-labor-1"),
            Some(labor_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{labor_reply}");
        assert_eq!(labor_reply["data"]["status"], "awaiting_qc", "{labor_reply}");
        assert_eq!(labor_reply["data"]["version"], labor_v + 4, "{labor_reply}");
        assert_eq!(labor_reply["data"]["journalId"], "journal-mfgcase-labor-1", "{labor_reply}");
        assert_eq!(
            order_costs(pool, &labor_id).await,
            (400, 1000, 0, Some(2000), Some(0))
        );
        let labor_posting: (i64, i64) = sqlx::query_as(
            "SELECT source_order_version::bigint,amount_minor FROM manufacturing_order_postings WHERE order_id=$1 AND phase='report'",
        )
        .bind(&labor_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_posting, (labor_v + 4, 1000));
        let labor_period: String = sqlx::query_scalar(
            "SELECT period_id FROM finance_journals WHERE id='journal-mfgcase-labor-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_period, "period-04");
        assert_eq!(debit_sum(pool, "journal-mfgcase-labor-1", "acct04-wip").await, 1000);
        assert_eq!(credit_sum(pool, "journal-mfgcase-labor-1", "acct04-lab").await, 1000);
        assert_eq!(credit_sum(pool, "journal-mfgcase-labor-1", "acct04-ovh").await, 0);
        let labor_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='labor' AND amount_minor=1000",
        )
        .bind(&labor_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_movements, 1);
        let labor_ovh_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='overhead' AND amount_minor=500",
        )
        .bind(&labor_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_ovh_movements, 0);
        let labor_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id='mfg-movement-mfgcase-labor-1-0'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_snapshots, 1);
        assert_eq!(
            case_counts(pool, &labor_id).await,
            (labor_before.0 + 1, labor_before.1 + 1, labor_before.2 + 1, labor_before.3 + 1)
        );
        let (status, labor_replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-labor-1"),
            Some(labor_body),
        )
        .await;
        assert_eq!(status, 200, "{labor_replay}");
        assert_eq!(labor_replay["data"], labor_reply["data"], "{labor_replay}");
        assert_eq!(
            case_counts(pool, &labor_id).await,
            (labor_before.0 + 1, labor_before.1 + 1, labor_before.2 + 1, labor_before.3 + 1)
        );

        // Fail QC (independent reviewer) then rework (maker):
        // awaiting_qc -> qc_failed -> in_progress, costs untouched.
        let failqc_body = format!(
            r#"{{"entity":"order","id":"{labor_id}","action":"fail-qc","expectedVersion":{},"reason":"Independent QC rejects reported output.","entryDate":"2027-01-15"}}"#,
            labor_v + 4
        );
        let (status, failqc_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            reviewer("mfgcase-failqc-1"),
            Some(failqc_body),
        )
        .await;
        assert_eq!(status, 200, "{failqc_reply}");
        assert_eq!(failqc_reply["data"]["status"], "qc_failed", "{failqc_reply}");
        assert_eq!(failqc_reply["data"]["version"], labor_v + 5, "{failqc_reply}");
        assert_eq!(failqc_reply["data"]["journalId"], serde_json::Value::Null, "{failqc_reply}");
        let rework_body = format!(
            r#"{{"entity":"order","id":"{labor_id}","action":"rework","expectedVersion":{},"reason":"Return failed output to controlled rework.","entryDate":"2027-01-15"}}"#,
            labor_v + 5
        );
        let (status, rework_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-rework-1"),
            Some(rework_body),
        )
        .await;
        assert_eq!(status, 200, "{rework_reply}");
        assert_eq!(rework_reply["data"]["status"], "in_progress", "{rework_reply}");
        assert_eq!(rework_reply["data"]["version"], labor_v + 6, "{rework_reply}");
        assert_eq!(rework_reply["data"]["journalId"], serde_json::Value::Null, "{rework_reply}");
        assert_eq!(
            order_costs(pool, &labor_id).await,
            (400, 1000, 0, Some(2000), Some(0))
        );

        // Second report after rework (finance60 case 7): distinct
        // posting version, cumulative costs are the sum of both
        // deltas, WIP debits are the sum of both journals.
        let rework2_body = format!(
            r#"{{"entity":"order","id":"{labor_id}","action":"report","expectedVersion":{},"reason":"Report reworked output conversion cost.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"3","overheadCost":"2"}}"#,
            labor_v + 6
        );
        let (status, rework2_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-rework-report-2"),
            Some(rework2_body),
        )
        .await;
        assert_eq!(status, 200, "{rework2_reply}");
        assert_eq!(rework2_reply["data"]["status"], "awaiting_qc", "{rework2_reply}");
        assert_eq!(rework2_reply["data"]["version"], labor_v + 7, "{rework2_reply}");
        assert_eq!(rework2_reply["data"]["journalId"], "journal-mfgcase-rework-report-2", "{rework2_reply}");
        assert_eq!(
            order_costs(pool, &labor_id).await,
            (400, 1300, 200, Some(2000), Some(0))
        );
        let labor_postings: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT source_order_version::bigint,amount_minor FROM manufacturing_order_postings WHERE order_id=$1 AND phase='report' ORDER BY source_order_version",
        )
        .bind(&labor_id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(labor_postings, vec![(labor_v + 4, 1000), (labor_v + 7, 500)]);
        let labor_wip_debits: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(l.debit_minor),0)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.source_type='manufacturing_report' AND j.source_id=$1 AND l.account_id='acct04-wip'",
        )
        .bind(&labor_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(labor_wip_debits, 1500);
        assert_eq!(debit_sum(pool, "journal-mfgcase-rework-report-2", "acct04-wip").await, 500);
        assert_eq!(credit_sum(pool, "journal-mfgcase-rework-report-2", "acct04-lab").await, 300);
        assert_eq!(credit_sum(pool, "journal-mfgcase-rework-report-2", "acct04-ovh").await, 200);
        let rework2_labor_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='labor' AND amount_minor=300",
        )
        .bind(&labor_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rework2_labor_movements, 1);
        let rework2_ovh_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='overhead' AND amount_minor=200",
        )
        .bind(&labor_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rework2_ovh_movements, 1);
        let rework2_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id LIKE 'mfg-movement-mfgcase-rework-report-2-%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rework2_snapshots, 2);
        assert_eq!(
            case_counts(pool, &labor_id).await,
            (labor_before.0 + 2, labor_before.1 + 2, labor_before.2 + 3, labor_before.3 + 2)
        );

        // Overhead-only order (finance60 case 5): the single
        // overhead movement lands at filtered index 0.
        let (ovh_id, ovh_v) = extra_order(&p, addr, &spec_id, &operation_id, "overhead").await;
        let ovh_before = case_counts(pool, &ovh_id).await;
        assert_eq!((ovh_before.1, ovh_before.2, ovh_before.3), (1, 1, 0));
        assert_eq!(order_costs(pool, &ovh_id).await, (400, 0, 0, None, None));
        let ovh_body = format!(
            r#"{{"entity":"order","id":"{ovh_id}","action":"report","expectedVersion":{},"reason":"Report overhead-only conversion cost.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"0","overheadCost":"5"}}"#,
            ovh_v + 3
        );
        let (status, ovh_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-overhead-1"),
            Some(ovh_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{ovh_reply}");
        assert_eq!(ovh_reply["data"]["status"], "awaiting_qc", "{ovh_reply}");
        assert_eq!(ovh_reply["data"]["version"], ovh_v + 4, "{ovh_reply}");
        assert_eq!(ovh_reply["data"]["journalId"], "journal-mfgcase-overhead-1", "{ovh_reply}");
        assert_eq!(
            order_costs(pool, &ovh_id).await,
            (400, 0, 500, Some(2000), Some(0))
        );
        let ovh_posting: (i64, i64) = sqlx::query_as(
            "SELECT source_order_version::bigint,amount_minor FROM manufacturing_order_postings WHERE order_id=$1 AND phase='report'",
        )
        .bind(&ovh_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(ovh_posting, (ovh_v + 4, 500));
        let ovh_period: String = sqlx::query_scalar(
            "SELECT period_id FROM finance_journals WHERE id='journal-mfgcase-overhead-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(ovh_period, "period-04");
        assert_eq!(debit_sum(pool, "journal-mfgcase-overhead-1", "acct04-wip").await, 500);
        assert_eq!(credit_sum(pool, "journal-mfgcase-overhead-1", "acct04-ovh").await, 500);
        assert_eq!(credit_sum(pool, "journal-mfgcase-overhead-1", "acct04-lab").await, 0);
        let ovh_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='overhead' AND amount_minor=500",
        )
        .bind(&ovh_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(ovh_movements, 1);
        let ovh_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id='mfg-movement-mfgcase-overhead-1-0'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(ovh_snapshots, 1);
        assert_eq!(
            case_counts(pool, &ovh_id).await,
            (ovh_before.0 + 1, ovh_before.1 + 1, ovh_before.2 + 1, ovh_before.3 + 1)
        );
        let (status, ovh_replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-overhead-1"),
            Some(ovh_body),
        )
        .await;
        assert_eq!(status, 200, "{ovh_replay}");
        assert_eq!(ovh_replay["data"], ovh_reply["data"], "{ovh_replay}");
        assert_eq!(
            case_counts(pool, &ovh_id).await,
            (ovh_before.0 + 1, ovh_before.1 + 1, ovh_before.2 + 1, ovh_before.3 + 1)
        );

        // Deny-port pair on its own order (finance60 case 6):
        // positive total refused 503, zero total succeeds
        // guard-only through the same deny router.
        let (deny_id, deny_v) = extra_order(&p, addr, &spec_id, &operation_id, "deny").await;
        let deny_before = case_counts(pool, &deny_id).await;
        assert_eq!((deny_before.1, deny_before.2, deny_before.3), (1, 1, 0));
        assert_eq!(order_costs(pool, &deny_id).await, (400, 0, 0, None, None));
        let denypos2_body = format!(
            r#"{{"entity":"order","id":"{deny_id}","action":"report","expectedVersion":{},"reason":"Positive report must fail on the deny port.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            deny_v + 3
        );
        let (status, denypos2_reply) = call(
            deny_addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-deny-positive-1"),
            Some(denypos2_body),
        )
        .await;
        assert_eq!(status, 503, "{denypos2_reply}");
        assert_eq!(
            denypos2_reply["error"]["code"], "PRODUCTION_ORDER_UNAVAILABLE",
            "{denypos2_reply}"
        );
        assert_eq!(
            order_row(pool, &deny_id).await,
            ("in_progress".to_owned(), deny_v + 3)
        );
        assert_eq!(order_costs(pool, &deny_id).await, (400, 0, 0, None, None));
        assert_eq!(case_counts(pool, &deny_id).await, deny_before);
        let denypos2_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgcase-deny-positive-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denypos2_receipts, 0);
        let denyzero_body = format!(
            r#"{{"entity":"order","id":"{deny_id}","action":"report","expectedVersion":{},"reason":"Zero-cost report through the deny port.","entryDate":"2027-02-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"0","overheadCost":"0"}}"#,
            deny_v + 3
        );
        let (status, denyzero_reply) = call(
            deny_addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-deny-zero-1"),
            Some(denyzero_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{denyzero_reply}");
        assert_eq!(denyzero_reply["data"]["status"], "awaiting_qc", "{denyzero_reply}");
        assert_eq!(denyzero_reply["data"]["version"], deny_v + 4, "{denyzero_reply}");
        assert_eq!(denyzero_reply["data"]["journalId"], serde_json::Value::Null, "{denyzero_reply}");
        assert_eq!(
            order_costs(pool, &deny_id).await,
            (400, 0, 0, Some(2000), Some(0))
        );
        assert_eq!(
            case_counts(pool, &deny_id).await,
            (deny_before.0, deny_before.1, deny_before.2, deny_before.3 + 1)
        );
        let denyzero_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id LIKE 'mfg-movement-mfgcase-deny-zero-1-%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denyzero_snapshots, 0);
        let denyzero_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgcase-deny-zero-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denyzero_receipts, 1);
        let (status, denyzero_replay) = call(
            deny_addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-deny-zero-1"),
            Some(denyzero_body),
        )
        .await;
        assert_eq!(status, 200, "{denyzero_replay}");
        assert_eq!(denyzero_replay["data"], denyzero_reply["data"], "{denyzero_replay}");
        assert_eq!(
            case_counts(pool, &deny_id).await,
            (deny_before.0, deny_before.1, deny_before.2, deny_before.3 + 1)
        );

        // Same-account profile (finance60 case 5 tail): labor and
        // overhead both credit acct04-lab. The approved profile's
        // account columns are guard-immutable, so the swap is a
        // status-only draft of profile-04 plus a new approved
        // profile row; both statuses are restored after the report
        // and the new row stays draft (DELETE is guard-blocked).
        let (same_id, same_v) = extra_order(&p, addr, &spec_id, &operation_id, "sameacct").await;
        let same_before = case_counts(pool, &same_id).await;
        assert_eq!((same_before.1, same_before.2, same_before.3), (1, 1, 0));
        assert_eq!(order_costs(pool, &same_id).await, (400, 0, 0, None, None));
        let same_drafted = sqlx::query(
            "UPDATE manufacturing_accounting_profiles SET status='draft' WHERE id='profile-04'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(same_drafted.rows_affected(), 1);
        let same_inserted = sqlx::query(
            "INSERT INTO manufacturing_accounting_profiles(id,company_id,chart_id,currency,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id,scrap_account_id,status,version,created_by,reviewed_by,created_at,updated_at) VALUES('profile-04-sameacct','company','chart-04','THB','acct04-inv','acct04-wip','acct04-lab','acct04-lab','acct04-scr','approved',2,'creator-04','reviewer-04',1,1)",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(same_inserted.rows_affected(), 1);
        let same_accounts: (String, String) = sqlx::query_as(
            "SELECT labor_account_id,overhead_account_id FROM manufacturing_accounting_profiles WHERE id='profile-04-sameacct'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_accounts, ("acct04-lab".to_owned(), "acct04-lab".to_owned()));
        let same_body = format!(
            r#"{{"entity":"order","id":"{same_id}","action":"report","expectedVersion":{},"reason":"Report with labor and overhead on one account.","entryDate":"2027-01-15","outputQuantity":"2","scrapQuantity":"0","laborCost":"10","overheadCost":"5"}}"#,
            same_v + 3
        );
        let (status, same_reply) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-sameacct-1"),
            Some(same_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{same_reply}");
        assert_eq!(same_reply["data"]["status"], "awaiting_qc", "{same_reply}");
        assert_eq!(same_reply["data"]["version"], same_v + 4, "{same_reply}");
        assert_eq!(same_reply["data"]["journalId"], "journal-mfgcase-sameacct-1", "{same_reply}");
        assert_eq!(
            order_costs(pool, &same_id).await,
            (400, 1000, 500, Some(2000), Some(0))
        );
        let same_posting: (i64, String) = sqlx::query_as(
            "SELECT amount_minor,profile_id FROM manufacturing_order_postings WHERE order_id=$1 AND phase='report'",
        )
        .bind(&same_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_posting, (1500, "profile-04-sameacct".to_owned()));
        assert_eq!(debit_sum(pool, "journal-mfgcase-sameacct-1", "acct04-wip").await, 1500);
        let same_credits: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(*)::bigint,COALESCE(sum(credit_minor),0)::bigint,COALESCE(min(credit_minor),0)::bigint,COALESCE(max(credit_minor),0)::bigint FROM finance_journal_lines WHERE journal_id='journal-mfgcase-sameacct-1' AND account_id='acct04-lab' AND credit_minor>0",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_credits, (2, 1500, 500, 1000));
        let same_labor_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='labor' AND amount_minor=1000",
        )
        .bind(&same_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_labor_movements, 1);
        let same_ovh_movements: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='overhead' AND amount_minor=500",
        )
        .bind(&same_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_ovh_movements, 1);
        let same_snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='manufacturing_cost_movement' AND source_id LIKE 'mfg-movement-mfgcase-sameacct-1-%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_snapshots, 2);
        assert_eq!(
            case_counts(pool, &same_id).await,
            (same_before.0 + 1, same_before.1 + 1, same_before.2 + 2, same_before.3 + 1)
        );
        let same_retired = sqlx::query(
            "UPDATE manufacturing_accounting_profiles SET status='draft' WHERE id='profile-04-sameacct'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(same_retired.rows_affected(), 1);
        let profile_restored = sqlx::query(
            "UPDATE manufacturing_accounting_profiles SET status='approved' WHERE id='profile-04'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(profile_restored.rows_affected(), 1);
        let same_profile_status: String = sqlx::query_scalar(
            "SELECT status FROM manufacturing_accounting_profiles WHERE id='profile-04-sameacct'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(same_profile_status, "draft");
        let profile_status: String = sqlx::query_scalar(
            "SELECT status FROM manufacturing_accounting_profiles WHERE id='profile-04'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(profile_status, "approved");
        let (status, same_replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/production",
            maker("mfgcase-sameacct-1"),
            Some(same_body),
        )
        .await;
        assert_eq!(status, 200, "{same_replay}");
        assert_eq!(same_replay["data"], same_reply["data"], "{same_replay}");
        assert_eq!(
            case_counts(pool, &same_id).await,
            (same_before.0 + 1, same_before.1 + 1, same_before.2 + 2, same_before.3 + 1)
        );
        assert_eq!(
            order_costs(pool, &same_id).await,
            (400, 1000, 500, Some(2000), Some(0))
        );
        let (cancel_id, cancel_v) = extra_order(&p, addr, &spec_id, &operation_id, "cancel").await;
        assert_eq!(order_row(pool, &cancel_id).await, ("in_progress".to_owned(), cancel_v + 3));
        assert_eq!(order_costs(pool, &cancel_id).await, (400, 0, 0, None, None));
        let cancel_stock_a = stock_row(pool, "material-a").await;
        let cancel_stock_b = stock_row(pool, "material-b").await;
        let cancel_issue_a: (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(sum(-quantity_milli),0)::bigint,COALESCE(sum(-value_minor),0)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='issue' AND product_id='material-a'",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let cancel_issue_b: (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(sum(-quantity_milli),0)::bigint,COALESCE(sum(-value_minor),0)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='issue' AND product_id='material-b'",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!((cancel_issue_a.1, cancel_issue_b.1), (150, 250));
        let cancel_before: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='return'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1 AND phase='cancel'),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='material_return'),\
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_cancel'),\
             (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='manufacturing_cost_movement' AND source_id='mfg-movement-mfgcase-cancel-1-0')",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cancel_before, (0, 0, 0, 0, 0));
        let cancel_body = format!(
            r#"{{"expectedVersion":{},"reason":"Cancel released order and return issued materials.","entryDate":"2027-01-15"}}"#,
            cancel_v + 3
        );
        let cancel_path = format!("/api/v1/holdings/acme/manufacturing/orders/{cancel_id}/cancel");
        if std::env::var("ERPX_MANUFACTURING_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced")
            && std::env::var("ERPX_ENVIRONMENT").as_deref() == Ok("local")
        {
            let revoked = sqlx::query(
                "DELETE FROM company_package_grants WHERE company_id='company' AND package_id='manufacturing'",
            )
            .execute(pool)
            .await
            .unwrap();
            assert_eq!(revoked.rows_affected(), 1);
            let (status, denied) = call(
                addr,
                "POST",
                &cancel_path,
                maker("mfgcase-cancel-deny-1"),
                Some(cancel_body.clone()),
            )
            .await;
            assert_eq!(status, 403, "{denied}");
            assert_eq!(denied["error"]["code"], "PACKAGE_REQUIRED", "{denied}");
            assert_eq!(order_row(pool, &cancel_id).await, ("in_progress".to_owned(), cancel_v + 3));
            assert_eq!(order_costs(pool, &cancel_id).await, (400, 0, 0, None, None));
            assert_eq!(stock_row(pool, "material-a").await, cancel_stock_a);
            assert_eq!(stock_row(pool, "material-b").await, cancel_stock_b);
            let cancel_denied: (i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id='mfgcase-cancel-deny-1'),\
                 (SELECT count(*)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='return')",
            )
            .bind(&cancel_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(cancel_denied, (0, 0));
            package_grant(&p, "mfg04-manufacturing-grant-restore").await;
        }
        let (status, cancelled) = call(
            addr,
            "POST",
            &cancel_path,
            maker("mfgcase-cancel-1"),
            Some(cancel_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{cancelled}");
        assert_eq!(cancelled["data"]["status"], "cancelled", "{cancelled}");
        assert_eq!(cancelled["data"]["version"], cancel_v + 4, "{cancelled}");
        let cancel_journal = cancelled["data"]["journalId"].as_str().expect("cancel journal").to_owned();
        assert_eq!(order_row(pool, &cancel_id).await, ("cancelled".to_owned(), cancel_v + 4));
        assert_eq!(order_costs(pool, &cancel_id).await, (0, 0, 0, None, None));
        assert_eq!(
            stock_row(pool, "material-a").await,
            (cancel_stock_a.0 + cancel_issue_a.0, cancel_stock_a.1 + cancel_issue_a.1, cancel_stock_a.2 + 1)
        );
        assert_eq!(
            stock_row(pool, "material-b").await,
            (cancel_stock_b.0 + cancel_issue_b.0, cancel_stock_b.1 + cancel_issue_b.1, cancel_stock_b.2 + 1)
        );
        let cancel_return: (i64, i64) = sqlx::query_as(
            "SELECT count(*)::bigint,COALESCE(sum(value_minor),0)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='return'",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cancel_return, (2, 400));
        assert_eq!(debit_sum(pool, &cancel_journal, "acct04-inv").await, 400);
        assert_eq!(credit_sum(pool, &cancel_journal, "acct04-wip").await, 400);
        let cancel_posting: (i64, String) = sqlx::query_as(
            "SELECT amount_minor,journal_id FROM manufacturing_order_postings WHERE order_id=$1 AND phase='cancel'",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cancel_posting, (400, cancel_journal.clone()));
        let cancel_movement: i64 = sqlx::query_scalar(
            "SELECT amount_minor FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='material_return'",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cancel_movement, 400);
        let cancel_after_stock_a = stock_row(pool, "material-a").await;
        let cancel_after_stock_b = stock_row(pool, "material-b").await;
        let cancel_after: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='return'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1 AND phase='cancel'),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='material_return'),\
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_cancel'),\
             (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='manufacturing_cost_movement' AND source_id='mfg-movement-mfgcase-cancel-1-0')",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cancel_after, (2, 1, 1, 1, 1));
        let (status, replay) = call(
            addr,
            "POST",
            &cancel_path,
            maker("mfgcase-cancel-1"),
            Some(cancel_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], cancelled["data"], "{replay}");
        assert_eq!(order_row(pool, &cancel_id).await, ("cancelled".to_owned(), cancel_v + 4));
        assert_eq!(order_costs(pool, &cancel_id).await, (0, 0, 0, None, None));
        assert_eq!(stock_row(pool, "material-a").await, cancel_after_stock_a);
        assert_eq!(stock_row(pool, "material-b").await, cancel_after_stock_b);
        let cancel_replay: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM manufacturing_inventory_moves WHERE order_id=$1 AND phase='return'),\
             (SELECT count(*)::bigint FROM manufacturing_order_postings WHERE order_id=$1 AND phase='cancel'),\
             (SELECT count(*)::bigint FROM manufacturing_cost_movements WHERE order_id=$1 AND movement_kind='material_return'),\
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='manufacturing_cancel'),\
             (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='manufacturing_cost_movement' AND source_id='mfg-movement-mfgcase-cancel-1-0')",
        )
        .bind(&cancel_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cancel_replay, cancel_after);
    })
    .await;
}


