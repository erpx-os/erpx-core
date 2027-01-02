#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::pms::{PmsBackend, PmsConfiguration, PmsService};
use erpx_pms_server::public::pms_http::{PmsHttpTarget, pms_http_router};
use erpx_pms_server::public::booking::PmsBookingMailConfig;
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
    let service = PmsService::new(
        p.authorizer.clone(),
        PmsConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    )
    .with_pool(p.system.holdings[0].clone());
    let backend = Arc::new(PmsBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    pms_http_router(vec![PmsHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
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
        "UPDATE assignments SET modules_json='[\"finance\",\"pms\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"pms\"]' WHERE id='finance-fixture-b'",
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

fn config() -> String {
    serde_json::json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": {"cash": "cash"},
        "taxBps": 700,
        "serviceBps": 1000,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": "reviewer",
        "revision": 1
    })
    .to_string()
}

async fn seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','company','north','Riverside','2026-11-04','open',$1,1,'maker',1)",
    )
    .bind(config())
    .execute(pool)
    .await
    .unwrap();
    for (id, kind, data) in [
        (
            "type-1",
            "room_type",
            serde_json::json!({"name":"Deluxe","capacity":2,"amenities":""}),
        ),
        (
            "room-a",
            "room",
            serde_json::json!({"number":"room-a","typeId":"type-1","building":"Main","floor":"1","active":true,"cleanliness":"clean","cleaningCycle":0,"dnd":false,"observedOccupied":null}),
        ),
        (
            "rate-1",
            "rate",
            serde_json::json!({"name":"rate-1","typeId":"type-1","from":"2026-11-01","to":"2026-11-30","price":100000,"extraAdult":0,"childBands":[],"collection":null,"includedGuests":2,"minNights":1,"maxNights":30,"stopSell":false,"closedArrival":false,"closedDeparture":false,"market":"public","partyId":"","package":"","active":true,"calendar":[]}),
        ),
    ] {
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,'property-1',$2,$3,1,1)",
        )
        .bind(id)
        .bind(kind)
        .bind(data.to_string())
        .execute(pool)
        .await
        .unwrap();
    }
}

fn records(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body["data"]["snapshot"]["records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn find<'a>(rows: &'a [serde_json::Value], kind: &str, id: &str) -> Option<&'a serde_json::Value> {
    rows.iter()
        .find(|row| row["kind"] == kind && row["id"] == id)
}

#[tokio::test]
async fn pms_live_guest_reservation_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.reservations",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let guest_body = serde_json::json!({
            "operation": "guest.save",
            "propertyId": "property-1",
            "expectedVersion": 1,
            "input": {"name": "Live Guest", "email": "live@example.test", "phone": "0812345678"}
        })
        .to_string();
        let mut gh = hdrs(&p, "4", Some("pms-live-guest-1"));
        gh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, guest) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pms",
            gh,
            Some(guest_body),
        )
        .await;
        assert_eq!(status, 200, "{guest}");
        let gid = guest["data"]["id"].as_str().expect("guest id").to_owned();
        assert_eq!(guest["data"]["propertyId"], "property-1", "{guest}");
        assert_eq!(guest["data"]["version"], 2, "{guest}");

        let reservation_body = serde_json::json!({
            "operation": "reservation.create",
            "propertyId": "property-1",
            "expectedVersion": 2,
            "input": {
                "guestId": gid,
                "source": "direct",
                "notes": "Live round trip",
                "rooms": [{"typeId": "type-1", "rateId": "rate-1", "arrival": "2026-11-04", "departure": "2026-11-06", "adults": 2}]
            }
        })
        .to_string();
        let mut rh = hdrs(&p, "4", Some("pms-live-reservation-1"));
        rh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, reservation) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pms",
            rh,
            Some(reservation_body),
        )
        .await;
        assert_eq!(status, 200, "{reservation}");
        let rid = reservation["data"]["id"]
            .as_str()
            .expect("reservation id")
            .to_owned();
        assert_eq!(reservation["data"]["propertyId"], "property-1", "{reservation}");
        assert_eq!(reservation["data"]["version"], 3, "{reservation}");

        let (status, desk) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/pms/front-desk?property=property-1&status=arrivals",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{desk}");
        let rows = records(&desk);
        let grow = find(&rows, "guest", &gid).expect("guest reread");
        assert_eq!(grow["data"]["name"], "Live Guest", "{grow}");
        let rrow = find(&rows, "reservation", &rid).expect("reservation reread");
        assert_eq!(rrow["data"]["guestId"], gid, "{rrow}");
        let srow = rows
            .iter()
            .find(|row| row["kind"] == "stay")
            .expect("stay reread");
        assert_eq!(srow["data"]["reservationId"], rid, "{srow}");
        assert_eq!(srow["data"]["guestId"], gid, "{srow}");

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(version, 3);
        let name: String = sqlx::query_scalar(
            "SELECT data_json::jsonb->>'name' FROM pms_records WHERE id=$1 AND kind='guest'",
        )
        .bind(&gid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(name, "Live Guest");

        sqlx::query(
            "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-foreign','other-company','north','Foreign Riverside','2026-11-04','open',$1,1,'maker',1)",
        )
        .bind(config())
        .execute(pool)
        .await
        .unwrap();
        let foreign_body = serde_json::json!({
            "operation": "guest.save",
            "propertyId": "property-foreign",
            "expectedVersion": 1,
            "input": {"name": "Foreign Guest", "email": "foreign@example.test", "phone": ""}
        })
        .to_string();
        let mut fh = hdrs(&p, "4", Some("pms-live-foreign-guest"));
        fh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, foreign_denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pms",
            fh,
            Some(foreign_body),
        )
        .await;
        assert_eq!(status, 404, "{foreign_denied}");
        assert_eq!(
            foreign_denied["error"]["code"], "PMS_NOT_FOUND",
            "{foreign_denied}"
        );
        let foreign_version: i64 = sqlx::query_scalar(
            "SELECT version FROM pms_properties WHERE company_id='other-company' AND id='property-foreign'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_version, 1);
        let foreign_records: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-foreign'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_records, 0);
        let foreign_guests: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_records WHERE kind='guest' AND data_json::jsonb->>'email'='foreign@example.test'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_guests, 0);
        let foreign_receipts: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id='pms-live-foreign-guest'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(foreign_receipts, 0);

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            5,
        )
        .await;

        let denied_body = serde_json::json!({
            "operation": "reservation.create",
            "propertyId": "property-1",
            "expectedVersion": 3,
            "input": {
                "guestId": gid,
                "source": "direct",
                "rooms": [{"typeId": "type-1", "rateId": "rate-1", "arrival": "2026-11-04", "departure": "2026-11-06", "adults": 2}]
            }
        })
        .to_string();
        let mut dh = hdrs(&p, "5", Some("pms-live-denied-reservation"));
        dh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pms",
            dh,
            Some(denied_body),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let denied_guest_body = serde_json::json!({
            "operation": "guest.save",
            "propertyId": "property-1",
            "expectedVersion": 3,
            "input": {"name": "Denied Guest", "email": "", "phone": ""}
        })
        .to_string();
        let mut dgh = hdrs(&p, "5", Some("pms-live-denied-guest"));
        dgh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_guest) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/pms",
            dgh,
            Some(denied_guest_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_guest}");

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(version, 3);
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation' AND data_json::jsonb->>'guestId'=$1",
        )
        .bind(&gid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(count, 1);

        let (status, desk) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/pms/front-desk?property=property-1&status=arrivals",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{desk}");
        let rows = records(&desk);
        assert!(find(&rows, "reservation", &rid).is_some(), "{desk}");
    })
    .await;
}

fn linen_config() -> String {
    serde_json::json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": {
            "cash": "cash", "bank": "bank", "edc": "edc", "receivable": "receivable",
            "advance": "advance", "deposit": "deposit", "revenue": "revenue",
            "service": "service", "tax": "tax", "prepaidTax": "prepaidTax",
            "inventory": "inventory", "consumption": "consumption",
            "commission": "commission", "cashDifference": "cashDifference"
        },
        "taxBps": 700,
        "serviceBps": 1000,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": "reviewer",
        "revision": 1
    })
    .to_string()
}

async fn grant_linen(p: &review::Prepared) {
    grant(
        p,
        2,
        &[
            "finance.read",
            "finance.approve",
            "records.read",
            "pms.read",
            "pms.housekeeping",
            "module.finance.read",
            "module.pms.read",
        ],
        4,
    )
    .await;
}

async fn seed_linen_gl(p: &review::Prepared, period_state: &str) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','company','north','Riverside','2026-11-04','open',$1,1,'maker',1)",
    )
    .bind(linen_config())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('item-1','property-1','item',$1,1,1)",
    )
    .bind(
        serde_json::json!({"name": "Towel", "kind": "linen", "productId": "prod-1", "warehouseId": "wh-1", "price": 500, "clean": 10, "issued": 2, "laundry": 2, "lost": 0})
            .to_string(),
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pms_linen_pools(item_id,property_id,fresh_units,deducted_units,legacy_deducted_units,version,updated_at) VALUES('item-1','property-1',5,9,9,1,1)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','company','Company',NULL,'company',NULL,'active'),('north','branch','north','North','company','company','north','active') ON CONFLICT(id) DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('wh-1','company','north','WH-1','Main warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES('prod-1','company','TOWEL-1','Towel',500);\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('wh-1','prod-1',10000,5000,1);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Chart','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('inventory','company','chart','130','Inventory','asset',0,0),('consumption','company','chart','500','Consumption','expense',0,0) ON CONFLICT DO NOTHING",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('period-2026-11','company','2026-11','2026-11-01','2026-11-30',$1,0)",
    )
    .bind(period_state)
    .execute(pool)
    .await
    .unwrap();
}

async fn open_linen_period(p: &review::Prepared) {
    sqlx::query("UPDATE finance_periods SET state='open' WHERE id='period-2026-11'")
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
}

async fn linen_issue(
    addr: std::net::SocketAddr,
    p: &review::Prepared,
    key: &str,
    quantity: i64,
    expected_version: i64,
) -> (u16, serde_json::Value) {
    let body = serde_json::json!({
        "operation": "linen.issue",
        "propertyId": "property-1",
        "expectedVersion": expected_version,
        "input": {"itemId": "item-1", "quantity": quantity}
    })
    .to_string();
    let mut headers = hdrs(p, "4", Some(key));
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    call(
        addr,
        "POST",
        "/api/v1/holdings/acme/pms",
        headers,
        Some(body),
    )
    .await
}

async fn linen_item(p: &review::Prepared) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        r#"SELECT (data_json::jsonb->>'clean')::bigint,(data_json::jsonb->>'issued')::bigint,(data_json::jsonb->>'laundry')::bigint,(data_json::jsonb->>'lost')::bigint,version FROM pms_records WHERE property_id='property-1' AND id='item-1'"#,
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn linen_pool(p: &review::Prepared) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT fresh_units,deducted_units,legacy_deducted_units FROM pms_linen_pools WHERE item_id='item-1'",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn linen_stock(p: &review::Prepared) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT quantity_milli,value_minor,version FROM commerce_stock WHERE warehouse_id='wh-1' AND product_id='prod-1'",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn linen_property_version(p: &review::Prepared) -> i64 {
    sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap()
}

async fn linen_move_count(p: &review::Prepared) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM pms_stock_moves WHERE property_id='property-1'")
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap()
}

async fn key_counts(p: &review::Prepared, key: &str) -> (i64, i64, i64) {
    let pool = p.system.holdings[0].raw();
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(pool)
            .await
            .unwrap();
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
        .bind(key)
        .fetch_one(pool)
        .await
        .unwrap();
    let outbox: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
        .bind(key)
        .fetch_one(pool)
        .await
        .unwrap();
    (receipts, audit, outbox)
}

async fn gl_counts(p: &review::Prepared) -> (i64, i64, i64, i64) {
    let pool = p.system.holdings[0].raw();
    let journals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_journals WHERE company_id='company' AND source_type='pms' AND period_id='period-2026-11'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let lines: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_type='pms' AND j.period_id='period-2026-11'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let postings: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pms_postings WHERE property_id='property-1'")
            .fetch_one(pool)
            .await
            .unwrap();
    let credit: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(l.credit_minor),0)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_type='pms' AND l.account_id='inventory'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (journals, lines, postings, credit)
}

async fn journal_head(
    p: &review::Prepared,
) -> (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
) {
    sqlx::query_as(
        "SELECT id,chart_id,period_id,entry_date,currency,status,source_id,memo FROM finance_journals WHERE company_id='company' AND source_type='pms' AND period_id='period-2026-11'",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn journal_lines(p: &review::Prepared) -> Vec<(String, i64, i64, i64, i64)> {
    sqlx::query_as(
        "SELECT l.account_id,l.debit_minor,l.credit_minor,l.base_debit_minor,l.base_credit_minor FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_type='pms' AND j.period_id='period-2026-11' ORDER BY l.ordinal",
    )
    .fetch_all(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn posting_head(p: &review::Prepared) -> (String, String, String, String) {
    sqlx::query_as(
        "SELECT source_key,record_id,journal_id,business_date FROM pms_postings WHERE property_id='property-1'",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn linen_excess_issue_posts_single_gl_journal_at_exact_cost() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_linen(&p).await;
        seed_linen_gl(&p, "open").await;
        let addr = serve(router(&p)).await;
        let (status, issued) = linen_issue(addr, &p, "linen-gl-excess-0001", 7, 1).await;
        assert_eq!(status, 200, "{issued}");
        let move_id = issued["data"]["id"].as_str().expect("move id").to_owned();
        assert_eq!(issued["data"]["version"], 2, "{issued}");
        assert_eq!(linen_item(&p).await, (3, 9, 2, 0, 2));
        assert_eq!(linen_pool(&p).await, (3, 11, 9));
        assert_eq!(linen_stock(&p).await, (8_000, 4_000, 2));
        assert_eq!(linen_move_count(&p).await, 1);
        assert_eq!(key_counts(&p, "linen-gl-excess-0001").await, (1, 1, 1));
        assert_eq!(gl_counts(&p).await, (1, 2, 1, 1_000));
        assert_eq!(
            journal_lines(&p).await,
            vec![
                ("consumption".to_owned(), 1_000, 0, 1_000, 0),
                ("inventory".to_owned(), 0, 1_000, 0, 1_000),
            ]
        );
        let head = journal_head(&p).await;
        assert_eq!(head.1, "chart");
        assert_eq!(head.2, "period-2026-11");
        assert_eq!(head.3, "2026-11-04");
        assert_eq!(head.4, "THB");
        assert_eq!(head.5, "posted");
        assert_eq!(head.6, "property-1");
        assert_eq!(head.7, format!("stock:{move_id}"));
        let posting = posting_head(&p).await;
        assert_eq!(posting.0, format!("stock:{move_id}"));
        assert_eq!(posting.1, move_id);
        assert_eq!(posting.2, head.0);
        assert_eq!(posting.3, "2026-11-04");
    })
    .await;
}

#[tokio::test]
async fn linen_excess_issue_rolls_back_fully_when_period_closed() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_linen(&p).await;
        seed_linen_gl(&p, "closed").await;
        let addr = serve(router(&p)).await;
        let (status, denied) = linen_issue(addr, &p, "linen-gl-closed-001", 7, 1).await;
        assert_eq!(status, 409, "{denied}");
        assert_eq!(denied["error"]["code"], "PMS_PERIOD_CLOSED", "{denied}");
        assert_eq!(linen_item(&p).await, (10, 2, 2, 0, 1));
        assert_eq!(linen_pool(&p).await, (5, 9, 9));
        assert_eq!(linen_stock(&p).await, (10_000, 5_000, 1));
        assert_eq!(linen_property_version(&p).await, 1);
        assert_eq!(linen_move_count(&p).await, 0);
        assert_eq!(gl_counts(&p).await, (0, 0, 0, 0));
        assert_eq!(key_counts(&p, "linen-gl-closed-001").await, (0, 0, 0));
        open_linen_period(&p).await;
        let (status, issued) = linen_issue(addr, &p, "linen-gl-closed-001", 7, 1).await;
        assert_eq!(status, 200, "{issued}");
        assert_eq!(linen_item(&p).await, (3, 9, 2, 0, 2));
        assert_eq!(linen_pool(&p).await, (3, 11, 9));
        assert_eq!(linen_stock(&p).await, (8_000, 4_000, 2));
        assert_eq!(linen_move_count(&p).await, 1);
        assert_eq!(gl_counts(&p).await, (1, 2, 1, 1_000));
        assert_eq!(key_counts(&p, "linen-gl-closed-001").await, (1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn linen_covered_issue_posts_no_gl_journal() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_linen(&p).await;
        seed_linen_gl(&p, "open").await;
        let addr = serve(router(&p)).await;
        let (status, issued) = linen_issue(addr, &p, "linen-gl-covered01", 3, 1).await;
        assert_eq!(status, 200, "{issued}");
        assert_eq!(linen_item(&p).await, (7, 5, 2, 0, 2));
        assert_eq!(linen_pool(&p).await, (5, 9, 9));
        assert_eq!(linen_stock(&p).await, (10_000, 5_000, 1));
        assert_eq!(linen_move_count(&p).await, 0);
        assert_eq!(gl_counts(&p).await, (0, 0, 0, 0));
        let (status, issued) = linen_issue(addr, &p, "linen-gl-covered02", 2, 2).await;
        assert_eq!(status, 200, "{issued}");
        assert_eq!(linen_item(&p).await, (5, 7, 2, 0, 3));
        assert_eq!(linen_pool(&p).await, (5, 9, 9));
        assert_eq!(linen_stock(&p).await, (10_000, 5_000, 1));
        assert_eq!(linen_move_count(&p).await, 0);
        assert_eq!(gl_counts(&p).await, (0, 0, 0, 0));
    })
    .await;
}

#[tokio::test]
async fn linen_excess_replay_posts_no_duplicate_gl_credit() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_linen(&p).await;
        seed_linen_gl(&p, "open").await;
        let addr = serve(router(&p)).await;
        let (status, issued) = linen_issue(addr, &p, "linen-gl-replay-001", 7, 1).await;
        assert_eq!(status, 200, "{issued}");
        let move_id = issued["data"]["id"].as_str().expect("move id").to_owned();
        assert_eq!(gl_counts(&p).await, (1, 2, 1, 1_000));
        let (status, replayed) = linen_issue(addr, &p, "linen-gl-replay-001", 7, 1).await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], move_id.as_str(), "{replayed}");
        assert_eq!(replayed["data"]["version"], 2, "{replayed}");
        assert_eq!(linen_item(&p).await, (3, 9, 2, 0, 2));
        assert_eq!(linen_pool(&p).await, (3, 11, 9));
        assert_eq!(linen_stock(&p).await, (8_000, 4_000, 2));
        assert_eq!(linen_move_count(&p).await, 1);
        assert_eq!(key_counts(&p, "linen-gl-replay-001").await, (1, 1, 1));
        assert_eq!(gl_counts(&p).await, (1, 2, 1, 1_000));
        let (status, conflict) = linen_issue(addr, &p, "linen-gl-replay-001", 3, 1).await;
        assert_eq!(status, 409, "{conflict}");
        assert_eq!(
            conflict["error"]["code"], "IDEMPOTENCY_CONFLICT",
            "{conflict}"
        );
        assert_eq!(linen_stock(&p).await, (8_000, 4_000, 2));
        assert_eq!(gl_counts(&p).await, (1, 2, 1, 1_000));
    })
    .await;
}

async fn gl_counts_company(p: &review::Prepared, company: &str) -> (i64, i64, i64, i64) {
    let pool = p.system.holdings[0].raw();
    let journals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_journals WHERE company_id=$1 AND source_type='pms'",
    )
    .bind(company)
    .fetch_one(pool)
    .await
    .unwrap();
    let lines: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND j.source_type='pms'",
    )
    .bind(company)
    .fetch_one(pool)
    .await
    .unwrap();
    let postings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pms_postings p JOIN finance_journals j ON j.id=p.journal_id WHERE j.company_id=$1",
    )
    .bind(company)
    .fetch_one(pool)
    .await
    .unwrap();
    let credit: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(l.credit_minor),0)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND j.source_type='pms' AND l.account_id='inventory'",
    )
    .bind(company)
    .fetch_one(pool)
    .await
    .unwrap();
    (journals, lines, postings, credit)
}

async fn seed_linen_gl_other_company(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','other-company','north','Riverside','2026-11-04','open',$1,1,'maker',1)",
    )
    .bind(linen_config())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('item-1','property-1','item',$1,1,1)",
    )
    .bind(
        serde_json::json!({"name": "Towel", "kind": "linen", "productId": "prod-1", "warehouseId": "wh-1", "price": 500, "clean": 10, "issued": 2, "laundry": 2, "lost": 0})
            .to_string(),
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pms_linen_pools(item_id,property_id,fresh_units,deducted_units,legacy_deducted_units,version,updated_at) VALUES('item-1','property-1',5,9,9,1,1)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('other-company','company','other-company','Other Company',NULL,'other-company',NULL,'active'),('north','branch','north','North','other-company','other-company','north','active') ON CONFLICT(id) DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('wh-1','other-company','north','WH-1','Main warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES('prod-1','other-company','TOWEL-1','Towel',500);\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('wh-1','prod-1',10000,5000,1);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','other-company','Chart','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('inventory','other-company','chart','130','Inventory','asset',0,0),('consumption','other-company','chart','500','Consumption','expense',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('period-2026-11','other-company','2026-11','2026-11-01','2026-11-30','open',0)",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn flip_linen_fixtures_to_company(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','company','Company',NULL,'company',NULL,'active') ON CONFLICT(id) DO NOTHING;\
         UPDATE pms_properties SET company_id='company' WHERE id='property-1' AND company_id='other-company';\
         UPDATE organization_nodes SET company_id='company' WHERE id='other-company' AND company_id='other-company';\
         UPDATE organization_nodes SET company_id='company' WHERE id='north' AND company_id='other-company';\
         UPDATE commerce_warehouses SET company_id='company' WHERE id='wh-1' AND company_id='other-company';\
         UPDATE commerce_products SET company_id='company' WHERE id='prod-1' AND company_id='other-company';\
         UPDATE finance_charts SET company_id='company' WHERE id='chart' AND company_id='other-company';\
         UPDATE finance_accounts SET company_id='company' WHERE chart_id='chart' AND company_id='other-company';\
         UPDATE finance_periods SET company_id='company' WHERE id='period-2026-11' AND company_id='other-company'",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn assert_pms_write_does_not_leak(p: &review::Prepared) {
    use sqlx::Acquire;
    let pool = p.system.holdings[0].raw();
    let mut conn = pool.acquire().await.unwrap();
    {
        let mut tx = conn.begin().await.unwrap();
        sqlx::query("SELECT set_config('erpx.pms_write','on',true)")
            .execute(&mut *tx)
            .await
            .unwrap();
        let inside: Option<String> =
            sqlx::query_scalar("SELECT current_setting('erpx.pms_write',true)")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(inside.as_deref(), Some("on"));
        tx.rollback().await.unwrap();
    }
    {
        let mut tx = conn.begin().await.unwrap();
        let after: Option<String> =
            sqlx::query_scalar("SELECT current_setting('erpx.pms_write',true)")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_ne!(
            after.as_deref(),
            Some("on"),
            "pms_write leaked across transactions: {after:?}"
        );
        let err = sqlx::query(
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,created_by,created_at,updated_at) VALUES('lx744-leak-probe','company','chart','period-2026-11','LX744-LEAK-1','2026-11-04','THB','pms','fixture-a',0,0)",
        )
        .execute(&mut *tx)
        .await
        .unwrap_err();
        let db_err = err.as_database_error().expect("database error");
        assert_eq!(db_err.code().as_deref(), Some("23514"), "{err}");
        assert!(
            db_err.message().contains("PMS_OWNER_WORKFLOW_REQUIRED"),
            "{}",
            db_err.message()
        );
        tx.rollback().await.unwrap();
    }
}

#[tokio::test]
async fn linen_cross_company_issue_denied_journals_unchanged_then_retry_posts_once() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_linen(&p).await;
        seed_linen_gl_other_company(&p).await;
        let addr = serve(router(&p)).await;
        assert_eq!(linen_item(&p).await, (10, 2, 2, 0, 1));
        assert_eq!(linen_pool(&p).await, (5, 9, 9));
        assert_eq!(linen_stock(&p).await, (10_000, 5_000, 1));
        assert_eq!(linen_property_version(&p).await, 1);
        assert_eq!(linen_move_count(&p).await, 0);
        assert_eq!(gl_counts_company(&p, "other-company").await, (0, 0, 0, 0));
        assert_eq!(gl_counts_company(&p, "company").await, (0, 0, 0, 0));
        let (status, denied) = linen_issue(addr, &p, "linen-gl-xcompany-001", 7, 1).await;
        assert_eq!(status, 404, "{denied}");
        assert_eq!(denied["error"]["code"], "PMS_NOT_FOUND", "{denied}");
        assert_eq!(linen_item(&p).await, (10, 2, 2, 0, 1));
        assert_eq!(linen_pool(&p).await, (5, 9, 9));
        assert_eq!(linen_stock(&p).await, (10_000, 5_000, 1));
        assert_eq!(linen_property_version(&p).await, 1);
        assert_eq!(linen_move_count(&p).await, 0);
        assert_eq!(gl_counts_company(&p, "other-company").await, (0, 0, 0, 0));
        assert_eq!(gl_counts_company(&p, "company").await, (0, 0, 0, 0));
        assert_eq!(key_counts(&p, "linen-gl-xcompany-001").await, (0, 0, 0));
        assert_pms_write_does_not_leak(&p).await;
        assert_eq!(gl_counts_company(&p, "company").await, (0, 0, 0, 0));
        flip_linen_fixtures_to_company(&p).await;
        let (status, issued) = linen_issue(addr, &p, "linen-gl-xcompany-001", 7, 1).await;
        assert_eq!(status, 200, "{issued}");
        let move_id = issued["data"]["id"].as_str().expect("move id").to_owned();
        assert_eq!(linen_item(&p).await, (3, 9, 2, 0, 2));
        assert_eq!(linen_pool(&p).await, (3, 11, 9));
        assert_eq!(linen_stock(&p).await, (8_000, 4_000, 2));
        assert_eq!(linen_move_count(&p).await, 1);
        assert_eq!(key_counts(&p, "linen-gl-xcompany-001").await, (1, 1, 1));
        assert_eq!(gl_counts_company(&p, "company").await, (1, 2, 1, 1_000));
        assert_eq!(gl_counts_company(&p, "other-company").await, (0, 0, 0, 0));
        let (status, replayed) = linen_issue(addr, &p, "linen-gl-xcompany-001", 7, 1).await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], move_id.as_str(), "{replayed}");
        assert_eq!(linen_stock(&p).await, (8_000, 4_000, 2));
        assert_eq!(gl_counts_company(&p, "company").await, (1, 2, 1, 1_000));
        assert_eq!(gl_counts_company(&p, "other-company").await, (0, 0, 0, 0));
    })
    .await;
}

const STAFF_CHANGE_SECRET: &str = "pms-staff-change-secret";
const STAFF_CHANGE_ORIGIN: &str = "https://acme.example.test";

fn staff_change_ensure_env() {
    static GATE: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let gate = GATE.get_or_init(|| std::sync::Mutex::new(()));
    let _guard = gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if std::env::var("BETTER_AUTH_SECRET").as_deref() == Ok(STAFF_CHANGE_SECRET)
        && std::env::var("PMS_STRIPE_BOOKING_ENABLED").as_deref() != Ok("false")
    {
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().expect("test binary path"))
        .env("BETTER_AUTH_SECRET", STAFF_CHANGE_SECRET)
        .env_remove("PMS_STRIPE_BOOKING_ENABLED")
        .args(std::env::args().skip(1))
        .status()
        .expect("re-exec test binary");
    std::process::exit(status.code().unwrap_or(1));
}

fn staff_change_router(p: &review::Prepared) -> axum::Router {
    let service = PmsService::new(
        p.authorizer.clone(),
        PmsConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    )
    .with_pool(p.system.holdings[0].clone())
    .with_booking_mail_config(Arc::new(PmsBookingMailConfig::new(
        STAFF_CHANGE_SECRET.to_owned(),
        "booking@example.test".to_owned(),
        STAFF_CHANGE_ORIGIN.to_owned(),
    )));
    let backend = Arc::new(PmsBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    pms_http_router(vec![PmsHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: STAFF_CHANGE_ORIGIN.into(),
        backend,
    }])
    .unwrap()
}

async fn staff_change_seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let policy = serde_json::json!({
        "deadline": 9_000_000_000_000i64,
        "text": "Free cancellation",
        "collection": {"changesAllowed": true, "cancellationsAllowed": true}
    });
    let config = serde_json::json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": {"cash": "cash"},
        "taxBps": 0,
        "serviceBps": 0,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": "reviewer",
        "revision": 1,
        "onlineAccounting": {"approvedBy": "finance"},
        "booking": {
            "published": true,
            "address": "1 River",
            "contactEmail": "stay@example.com",
            "contactPhone": "+66",
            "cancellationDays": 7,
            "cancellationTime": "12:00",
            "rateIds": ["rate-1"],
            "description": "d",
            "roomContent": []
        }
    })
    .to_string();
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','company','north','Riverside','2026-11-04','open',$1,1,'maker',1)",
    )
    .bind(config)
    .execute(pool)
    .await
    .unwrap();
    for (id, kind, data, version) in [
        (
            "type-1",
            "room_type",
            serde_json::json!({"name": "Deluxe", "capacity": 2}),
            1i64,
        ),
        (
            "room-1",
            "room",
            serde_json::json!({"typeId": "type-1", "active": true, "name": "101"}),
            1i64,
        ),
        (
            "rate-1",
            "rate",
            serde_json::json!({
                "name": "Flex",
                "typeId": "type-1",
                "market": "public",
                "active": true,
                "stopSell": false,
                "closedArrival": false,
                "closedDeparture": false,
                "from": "2020-01-01",
                "to": "2099-12-31",
                "minNights": 1,
                "maxNights": 365,
                "includedGuests": 2,
                "extraAdult": 0,
                "price": 100000,
                "package": "Breakfast",
                "calendar": [],
                "childBands": [],
                "collection": {"method": "pay_at_hotel", "depositPercent": 30, "changesAllowed": true, "cancellationsAllowed": true}
            }),
            1i64,
        ),
        (
            "guest-1",
            "guest",
            serde_json::json!({"name": "Ada", "email": "ada@example.com"}),
            1i64,
        ),
        (
            "reservation-1",
            "reservation",
            serde_json::json!({
                "number": "BK-1",
                "state": "confirmed",
                "guestId": "guest-1",
                "bookingPolicy": policy.clone()
            }),
            7i64,
        ),
        (
            "stay-1",
            "stay",
            serde_json::json!({
                "reservationId": "reservation-1",
                "typeId": "type-1",
                "rateId": "rate-1",
                "guestAccountId": "account-1",
                "arrival": "2026-11-10",
                "departure": "2026-11-11",
                "adults": 2,
                "childAges": [],
                "state": "reserved",
                "prices": [{"date": "2026-11-10", "net": 100000, "service": 0, "tax": 0, "total": 100000}],
                "bookingPolicy": policy
            }),
            1i64,
        ),
        (
            "account-1",
            "guest_account",
            serde_json::json!({"reservationId": "reservation-1", "advance": 0, "advanceTax": 0, "deposit": 0, "due": 100000, "state": "open"}),
            1i64,
        ),
    ] {
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,'property-1',$2,$3,$4,1)",
        )
        .bind(id)
        .bind(kind)
        .bind(data.to_string())
        .bind(version)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn staff_change_post(
    addr: std::net::SocketAddr,
    p: &review::Prepared,
    version: &str,
    key: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let mut headers = hdrs(p, version, Some(key));
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    call(
        addr,
        "POST",
        "/api/v1/holdings/acme/pms/booking-changes",
        headers,
        Some(body.to_string()),
    )
    .await
}

async fn staff_change_state(p: &review::Prepared) -> (i64, String, String, i64) {
    let pool = p.system.holdings[0].raw();
    let changes: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM pms_booking_changes WHERE reservation_id='reservation-1'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let stay: (String, String) = sqlx::query_as(
        "SELECT data_json::jsonb->>'state',data_json::jsonb->>'arrival' FROM pms_records WHERE id='stay-1' AND kind='stay'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let property_version: i64 =
        sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
            .fetch_one(pool)
            .await
            .unwrap();
    (changes, stay.0, stay.1, property_version)
}

#[tokio::test]
async fn staff_booking_change_override_requires_reservations_composed_http() {
    staff_change_ensure_env();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.reservations",
                "pms.approve",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            4,
        )
        .await;
        staff_change_seed(&p).await;
        let addr = serve(staff_change_router(&p)).await;
        let room = serde_json::json!({
            "typeId": "type-1",
            "rateId": "rate-1",
            "arrival": "2026-11-12",
            "departure": "2026-11-13",
            "adults": 2,
            "childAges": [],
            "quantity": 1
        });
        let baseline = staff_change_state(&p).await;
        assert_eq!(
            baseline,
            (0, "reserved".to_owned(), "2026-11-10".to_owned(), 1)
        );

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.approve",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            5,
        )
        .await;
        let (status, denied_quote) = staff_change_post(
            addr,
            &p,
            "5",
            "11111111-2222-4333-8444-555555555501",
            serde_json::json!({
                "action": "change-quote",
                "reservationId": "reservation-1",
                "reason": "Guest requested",
                "override": true,
                "items": [{"stayId": "stay-1", "room": room.clone()}]
            }),
        )
        .await;
        assert_eq!(status, 403, "{denied_quote}");
        assert_eq!(
            denied_quote["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_quote}"
        );
        assert_eq!(staff_change_state(&p).await, baseline);

        let (status, denied_missing) = staff_change_post(
            addr,
            &p,
            "5",
            "11111111-2222-4333-8444-555555555502",
            serde_json::json!({
                "action": "change-quote",
                "reservationId": "reservation-missing",
                "reason": "Guest requested",
                "override": true,
                "items": [{"stayId": "stay-1", "room": room.clone()}]
            }),
        )
        .await;
        assert_eq!(status, 403, "{denied_missing}");
        assert_eq!(
            denied_missing["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_missing}"
        );
        assert_eq!(staff_change_state(&p).await, baseline);

        let (status, denied_confirm) = staff_change_post(
            addr,
            &p,
            "5",
            "11111111-2222-4333-8444-555555555503",
            serde_json::json!({
                "action": "change-confirm",
                "reservationId": "reservation-1",
                "reason": "Guest requested",
                "override": true,
                "proposalToken": "denied-proposal-token"
            }),
        )
        .await;
        assert_eq!(status, 403, "{denied_confirm}");
        assert_eq!(
            denied_confirm["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_confirm}"
        );
        assert_eq!(staff_change_state(&p).await, baseline);

        grant(
            &p,
            4,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.reservations",
                "pms.approve",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            6,
        )
        .await;
        let (status, quoted) = staff_change_post(
            addr,
            &p,
            "6",
            "11111111-2222-4333-8444-555555555504",
            serde_json::json!({
                "action": "change-quote",
                "reservationId": "reservation-1",
                "reason": "Guest requested",
                "override": true,
                "items": [{"stayId": "stay-1", "room": room}]
            }),
        )
        .await;
        assert_eq!(status, 200, "{quoted}");
        let token = quoted["data"]["token"]
            .as_str()
            .expect("proposal token")
            .to_owned();
        assert!(!token.is_empty(), "{quoted}");
        assert_eq!(
            quoted["data"]["proposal"]["staff"]["override"].as_bool(),
            Some(true),
            "{quoted}"
        );
        assert_eq!(staff_change_state(&p).await, baseline);

        let confirm_body = serde_json::json!({
            "action": "change-confirm",
            "reservationId": "reservation-1",
            "reason": "Guest requested",
            "override": true,
            "proposalToken": token
        });
        let (status, confirmed) = staff_change_post(
            addr,
            &p,
            "6",
            "11111111-2222-4333-8444-555555555505",
            confirm_body.clone(),
        )
        .await;
        assert_eq!(status, 200, "{confirmed}");
        let applied = staff_change_state(&p).await;
        assert_eq!(applied.0, 1, "{applied:?}");
        assert_eq!(applied.1, "reserved", "{applied:?}");
        assert_eq!(applied.2, "2026-11-12", "{applied:?}");

        grant(
            &p,
            5,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.approve",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            7,
        )
        .await;
        let (status, denied_replay) = staff_change_post(
            addr,
            &p,
            "7",
            "11111111-2222-4333-8444-555555555505",
            confirm_body.clone(),
        )
        .await;
        assert_eq!(status, 403, "{denied_replay}");
        assert_eq!(
            denied_replay["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_replay}"
        );
        assert_eq!(staff_change_state(&p).await, applied);

        grant(
            &p,
            6,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "pms.read",
                "pms.reservations",
                "pms.approve",
                "pms.frontdesk",
                "module.finance.read",
                "module.pms.read",
            ],
            8,
        )
        .await;
        let (status, replayed) = staff_change_post(
            addr,
            &p,
            "8",
            "11111111-2222-4333-8444-555555555505",
            confirm_body,
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(staff_change_state(&p).await, applied);
    })
    .await;
}
