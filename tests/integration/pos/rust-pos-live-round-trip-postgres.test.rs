#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::pos::{PosBackend, PosConfiguration, PosService};
use erpx_pos_server::public::commands_http::{PosCommandHttpTarget, pos_command_router};
use erpx_pos_server::public::read_http::{PosWorkspaceHttpTarget, pos_workspace_router};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(
    p: &review::Prepared,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", p.maker_token.expose()),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "finance-fixture-a".to_owned(),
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

fn router(p: &review::Prepared) -> axum::Router {
    let service = PosService::new(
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
        backend: backend.clone(),
    }])
    .unwrap()
    .merge(
        pos_workspace_router(vec![PosWorkspaceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap(),
    )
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
        "UPDATE assignments SET modules_json='[\"finance\",\"pos\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"pos\"]' WHERE id='finance-fixture-b'",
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

async fn seed(p: &review::Prepared) {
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
         VALUES('shift','register','company','branch','fixture-a',1800000000000,100000,'open',1,'2027-01-15') ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn pos_live_sale_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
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
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let mut ch = hdrs(&p, "4", Some("pos-live-sale-1"));
        ch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let create_body =
            r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#
                .to_owned();
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pos/commands/sale.create",
            ch.clone(),
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("sale id").to_owned();
        assert_eq!(created["context"]["companyId"], "company", "{created}");
        assert_eq!(
            created["context"]["assignmentId"], "finance-fixture-a",
            "{created}"
        );
        assert_eq!(created["context"]["assignmentVersion"], 4, "{created}");
        assert_eq!(created["context"]["revision"], 7, "{created}");

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pos/commands/sale.create",
            ch,
            Some(create_body),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], id, "{replayed}");
        assert_eq!(replayed["context"]["assignmentVersion"], 4, "{replayed}");
        assert_eq!(replayed["context"]["revision"], 7, "{replayed}");
        let replay_count: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM pos_sales WHERE company_id='company'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(replay_count, 1);

        let (status, created_read) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports&sale={id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{created_read}");
        assert_eq!(created_read["data"]["sale"]["id"], id, "{created_read}");
        assert_eq!(created_read["data"]["sale"]["state"], "open", "{created_read}");
        assert_eq!(created_read["data"]["sale"]["version"], 1, "{created_read}");
        assert_eq!(
            created_read["data"]["lines"].as_array().unwrap().len(),
            0,
            "{created_read}"
        );

        let mut ah = hdrs(&p, "4", Some("pos-live-sale-add-1"));
        ah.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, added) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pos/commands/sale.add",
            ah,
            Some(
                format!(
                    r#"{{"id":"{id}","expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[],"discountMinor":0,"note":"Live line"}}"#
                ),
            ),
        )
        .await;
        assert_eq!(status, 200, "{added}");
        assert_eq!(added["data"]["id"], id, "{added}");
        assert_eq!(added["data"]["version"], 2, "{added}");
        assert_eq!(added["context"]["assignmentVersion"], 4, "{added}");
        assert_eq!(added["context"]["revision"], 7, "{added}");

        let (status, read) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/pos/backoffice-workspace?tab=reports&sale={id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["data"]["sale"]["id"], id, "{read}");
        assert_eq!(read["data"]["sale"]["state"], "open", "{read}");
        assert_eq!(read["data"]["sale"]["version"], 2, "{read}");
        assert_eq!(read["data"]["lines"].as_array().unwrap().len(), 1, "{read}");

        let totals: (String, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT state,subtotal_minor,tax_minor,total_minor,version FROM pos_sales WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(totals, ("open".into(), 10_000, 700, 10_700, 2));
        let line: (i64, i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,subtotal_minor,tax_minor FROM pos_lines WHERE sale_id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(line, (1000, 10_000, 700));

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pos.read",
                "pos.reports",
                "module.pos.read",
            ],
            5,
        )
        .await;

        let mut dh = hdrs(&p, "5", Some("pos-live-denied-sale"));
        dh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pos/commands/sale.create",
            dh,
            Some(
                r#"{"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail","currency":"THB"}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let mut dah = hdrs(&p, "5", Some("pos-live-denied-add"));
        dah.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_add) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pos/commands/sale.add",
            dah,
            Some(
                format!(
                    r#"{{"id":"{id}","expectedVersion":2,"productId":"product","quantityMilli":1000,"modifierIds":[],"discountMinor":0,"note":"Denied line"}}"#
                ),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_add}");

        let after: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM pos_sales WHERE company_id='company'),\
             (SELECT version::bigint FROM pos_sales WHERE id=$1),\
             (SELECT count(*)::bigint FROM pos_lines WHERE sale_id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 2, 1));
    })
    .await;
}

