#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::pms::{PmsBackend, PmsConfiguration, PmsService};
use erpx_pms_server::public::pms_http::{PmsHttpTarget, pms_http_router};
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
