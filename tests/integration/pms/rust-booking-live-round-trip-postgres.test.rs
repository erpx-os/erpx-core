#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_pms_server::public::booking::PmsBookingMailConfig;
use erpx_pms_server::public::public_booking_http::{PublicBookingTarget, public_booking_router};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::pms::{PmsBackend, PmsConfiguration, PmsService};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

const SECRET: &str = "booking-live-round-trip-secret";
const KEY: &str = "11111111-2222-4333-8444-555555555555";
const ORIGIN: &str = "https://acme.example.test";

fn ensure_env() {
    static GATE: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let gate = GATE.get_or_init(|| std::sync::Mutex::new(()));
    let _guard = gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if std::env::var("BETTER_AUTH_SECRET").as_deref() == Ok(SECRET)
        && std::env::var("PMS_STRIPE_BOOKING_ENABLED").as_deref() != Ok("false")
    {
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().expect("test binary path"))
        .env("BETTER_AUTH_SECRET", SECRET)
        .env_remove("PMS_STRIPE_BOOKING_ENABLED")
        .args(std::env::args().skip(1))
        .status()
        .expect("re-exec test binary");
    std::process::exit(status.code().unwrap_or(1));
}

fn post_headers(origin: &str, token: Option<&str>, key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), origin.to_owned()),
        ("content-type".to_owned(), "application/json".to_owned()),
    ];
    if let Some(token) = token {
        headers.push(("authorization".to_owned(), format!("Bearer {token}")));
    }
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
    .with_pool(p.system.holdings[0].clone())
    .with_booking_mail_config(Arc::new(PmsBookingMailConfig::new(
        SECRET.to_owned(),
        "booking@example.test".to_owned(),
        ORIGIN.to_owned(),
    )));
    let backend = Arc::new(PmsBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    public_booking_router(vec![PublicBookingTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend,
    }])
    .unwrap()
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
        "revision": 1,
        "booking": {
            "published": true,
            "rateIds": ["rate-1"],
            "roomContent": [],
            "cancellationDays": 1,
            "cancellationTime": "12:00"
        }
    })
    .to_string()
}

async fn seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','company','north','Riverside','2027-01-15','open',$1,1,'maker',1)",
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
            serde_json::json!({"name":"rate-1","typeId":"type-1","from":"2027-01-01","to":"2027-01-31","price":100000,"extraAdult":0,"childBands":[],"collection":null,"includedGuests":2,"minNights":1,"maxNights":30,"stopSell":false,"closedArrival":false,"closedDeparture":false,"market":"public","partyId":"","package":"","active":true,"calendar":[]}),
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

async fn count(p: &review::Prepared, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn booking_live_guest_round_trip_and_denied_access() {
    ensure_env();
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let (status, catalog) = call(
            addr,
            "GET",
            "/api/public/booking/acme/catalog",
            vec![],
            None,
        )
        .await;
        assert_eq!(status, 200, "{catalog}");
        let hotels = catalog["data"].as_array().expect("catalog array");
        assert_eq!(hotels.len(), 1, "{catalog}");
        assert_eq!(hotels[0]["id"], "property-1", "{catalog}");
        assert_eq!(hotels[0]["name"], "Riverside", "{catalog}");

        let availability_body = serde_json::json!({
            "search": {"arrival": "2027-01-16", "departure": "2027-01-18", "adults": 2, "childAges": [], "quantity": 1},
            "propertyId": "property-1"
        })
        .to_string();
        let (status, availability) = call(
            addr,
            "POST",
            "/api/public/booking/acme/availability",
            post_headers(ORIGIN, None, None),
            Some(availability_body),
        )
        .await;
        assert_eq!(status, 200, "{availability}");
        assert_eq!(availability["data"][0]["hotel"]["id"], "property-1", "{availability}");
        let offer = &availability["data"][0]["offers"][0];
        assert_eq!(offer["dueNow"], 0, "{availability}");
        let offer_total = offer["total"].as_i64().expect("offer total");
        assert!(offer_total > 0, "{availability}");

        let quote_body = serde_json::json!({
            "propertyId": "property-1",
            "rooms": [{"typeId": "type-1", "rateId": "rate-1", "arrival": "2027-01-16", "departure": "2027-01-18", "adults": 2, "childAges": [], "quantity": 1}]
        })
        .to_string();
        let (status, quoted) = call(
            addr,
            "POST",
            "/api/public/booking/acme/quote",
            post_headers(ORIGIN, None, None),
            Some(quote_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{quoted}");
        assert_eq!(quoted["data"]["quote"]["currency"], "THB", "{quoted}");
        assert_eq!(quoted["data"]["quote"]["dueNow"], 0, "{quoted}");
        assert_eq!(quoted["data"]["quote"]["total"], offer_total, "{quoted}");
        let quote_token = quoted["data"]["token"]
            .as_str()
            .expect("quote token")
            .to_owned();
        assert!(!quote_token.is_empty(), "{quoted}");

        let reserve_body = serde_json::json!({
            "propertyId": "property-1",
            "guest": {"name": "Live Booker", "email": "booker@example.test", "phone": "0812345678"},
            "notes": "Live booking round trip",
            "quoteToken": quote_token
        })
        .to_string();
        let (status, created) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            post_headers(ORIGIN, None, Some(KEY)),
            Some(reserve_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let rid = created["data"]["id"].as_str().expect("booking id").to_owned();
        let number = created["data"]["number"]
            .as_str()
            .expect("booking number")
            .to_owned();
        assert!(number.starts_with("PMS-"), "{created}");
        assert_eq!(created["data"]["state"], "confirmed", "{created}");
        assert_eq!(created["data"]["currency"], "THB", "{created}");
        assert_eq!(created["data"]["total"], offer_total, "{created}");
        let management = created["data"]["managementToken"]
            .as_str()
            .expect("management token")
            .to_owned();
        assert!(!management.is_empty(), "{created}");

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            post_headers(ORIGIN, None, Some(KEY)),
            Some(reserve_body),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], rid, "{replayed}");
        assert_eq!(replayed["data"]["number"], number, "{replayed}");
        assert_eq!(replayed["data"]["managementToken"], management, "{replayed}");

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(version, 1);
        let guest_email: String = sqlx::query_scalar(
            "SELECT data_json::jsonb->>'email' FROM pms_records WHERE property_id='property-1' AND kind='guest'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(guest_email, "booker@example.test");
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation'"
            )
            .await,
            1
        );
        let stay_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='stay' AND data_json::jsonb->>'reservationId'=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stay_count, 1);
        let token_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_tokens WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(token_count, 1);
        let email_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_emails WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(email_count, 1);
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_booking_receipts WHERE id='11111111-2222-4333-8444-555555555555'"
            )
            .await,
            1
        );

        let (status, managed) = call(
            addr,
            "POST",
            "/api/public/booking/acme/manage",
            post_headers(ORIGIN, Some(&management), None),
            Some("{}".to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{managed}");
        assert_eq!(managed["data"]["id"], rid, "{managed}");
        assert_eq!(managed["data"]["number"], number, "{managed}");
        assert_eq!(managed["data"]["state"], "confirmed", "{managed}");

        let recover_body = serde_json::json!({"number": number, "email": "booker@example.test"}).to_string();
        let (status, recovered) = call(
            addr,
            "POST",
            "/api/public/booking/acme/recover",
            post_headers(ORIGIN, None, None),
            Some(recover_body),
        )
        .await;
        assert_eq!(status, 200, "{recovered}");
        assert_eq!(
            recovered["data"]["message"],
            "If these details match a booking, an access link will be emailed to you",
            "{recovered}"
        );
        let token_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_tokens WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(token_count, 2);
        let email_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_emails WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(email_count, 2);

        let denied_reserve_body = serde_json::json!({
            "propertyId": "property-1",
            "guest": {"name": "Denied Booker", "email": "denied@example.test", "phone": "0812345678"},
            "notes": "",
            "quoteToken": quote_token
        })
        .to_string();
        let (status, denied_origin) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            post_headers(
                "https://evil.example.test",
                None,
                Some("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"),
            ),
            Some(denied_reserve_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_origin}");
        assert_eq!(denied_origin["error"]["code"], "ORIGIN_FORBIDDEN", "{denied_origin}");

        let (status, denied_manage) = call(
            addr,
            "POST",
            "/api/public/booking/acme/manage",
            post_headers(ORIGIN, Some("bogus.token"), None),
            Some("{}".to_owned()),
        )
        .await;
        assert_eq!(status, 401, "{denied_manage}");

        let empty_quote_body = serde_json::json!({"propertyId": "property-1", "rooms": []}).to_string();
        let (status, denied_quote) = call(
            addr,
            "POST",
            "/api/public/booking/acme/quote",
            post_headers(ORIGIN, None, None),
            Some(empty_quote_body),
        )
        .await;
        assert_eq!(status, 422, "{denied_quote}");
        assert_eq!(
            denied_quote["error"]["code"],
            "PMS_PUBLIC_QUOTE_REQUEST_INVALID",
            "{denied_quote}"
        );

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(version, 1);
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='guest' AND data_json::jsonb->>'email'='denied@example.test'"
            )
            .await,
            0
        );
        let token_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_tokens WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(token_count, 2);
        let email_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_emails WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(email_count, 2);

        let quote2_body = serde_json::json!({
            "propertyId": "property-1",
            "rooms": [{"typeId": "type-1", "rateId": "rate-1", "arrival": "2027-01-20", "departure": "2027-01-22", "adults": 2, "childAges": [], "quantity": 1}]
        })
        .to_string();
        let (status, quoted2) = call(
            addr,
            "POST",
            "/api/public/booking/acme/quote",
            post_headers(ORIGIN, None, None),
            Some(quote2_body),
        )
        .await;
        assert_eq!(status, 200, "{quoted2}");
        assert_eq!(quoted2["data"]["quote"]["dueNow"], 0, "{quoted2}");
        let quote2_total = quoted2["data"]["quote"]["total"]
            .as_i64()
            .expect("quote2 total");
        let quote2_token = quoted2["data"]["token"]
            .as_str()
            .expect("quote2 token")
            .to_owned();

        let reserve2_body = serde_json::json!({
            "propertyId": "property-1",
            "guest": {"name": "Second Booker", "email": "second@example.test", "phone": "0812345678"},
            "notes": "Rollback and replay round trip",
            "quoteToken": quote2_token
        })
        .to_string();
        let headers2 = |key: &str| {
            let mut headers = post_headers(ORIGIN, None, Some(key));
            headers.push(("cf-connecting-ip".to_owned(), "203.0.113.9".to_owned()));
            headers
        };
        sqlx::raw_sql(
            "CREATE FUNCTION pms_booking_email_fault() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'pms_test_forced_email_failure'; END; $$; CREATE TRIGGER pms_booking_email_fault BEFORE INSERT ON pms_booking_emails FOR EACH ROW EXECUTE FUNCTION pms_booking_email_fault()",
        )
        .execute(pool)
        .await
        .unwrap();
        let (status, faulted) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            headers2("22222222-3333-4444-8555-666666666666"),
            Some(reserve2_body.clone()),
        )
        .await;
        assert_eq!(status, 503, "{faulted}");
        assert_eq!(faulted["error"]["code"], "PMS_UNAVAILABLE", "{faulted}");
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='guest' AND data_json::jsonb->>'email'='second@example.test'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='stay'"
            )
            .await,
            1
        );
        assert_eq!(
            count(&p, "SELECT count(*)::bigint FROM pms_booking_tokens").await,
            2
        );
        assert_eq!(
            count(&p, "SELECT count(*)::bigint FROM pms_booking_emails").await,
            2
        );
        let receipt2_count: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM pms_booking_receipts WHERE id=$1")
                .bind("22222222-3333-4444-8555-666666666666")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(receipt2_count, 0);
        sqlx::raw_sql(
            "DROP TRIGGER pms_booking_email_fault ON pms_booking_emails; DROP FUNCTION pms_booking_email_fault()",
        )
        .execute(pool)
        .await
        .unwrap();

        let (status, created2) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            headers2("22222222-3333-4444-8555-666666666666"),
            Some(reserve2_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created2}");
        let rid2 = created2["data"]["id"].as_str().expect("booking2 id").to_owned();
        let number2 = created2["data"]["number"]
            .as_str()
            .expect("booking2 number")
            .to_owned();
        assert_ne!(rid2, rid, "{created2}");
        assert!(number2.starts_with("PMS-"), "{created2}");
        assert_eq!(created2["data"]["state"], "confirmed", "{created2}");
        assert_eq!(created2["data"]["total"], quote2_total, "{created2}");
        let management2 = created2["data"]["managementToken"]
            .as_str()
            .expect("management2 token")
            .to_owned();
        assert!(!management2.is_empty(), "{created2}");
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation'"
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='guest' AND data_json::jsonb->>'email'='second@example.test'"
            )
            .await,
            1
        );
        let stay2_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='stay' AND data_json::jsonb->>'reservationId'=$1",
        )
        .bind(&rid2)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stay2_count, 1);
        let token2_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_tokens WHERE reservation_id=$1",
        )
        .bind(&rid2)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(token2_count, 1);
        let email2_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_emails WHERE reservation_id=$1",
        )
        .bind(&rid2)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(email2_count, 1);
        let receipt2_count: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM pms_booking_receipts WHERE id=$1")
                .bind("22222222-3333-4444-8555-666666666666")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(receipt2_count, 1);

        let (status, replayed2) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            headers2("22222222-3333-4444-8555-666666666666"),
            Some(reserve2_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed2}");
        assert_eq!(replayed2["data"]["id"], rid2, "{replayed2}");
        assert_eq!(replayed2["data"]["number"], number2, "{replayed2}");
        assert_eq!(
            replayed2["data"]["managementToken"], management2,
            "{replayed2}"
        );

        let conflict2_body = serde_json::json!({
            "propertyId": "property-1",
            "guest": {"name": "Second Booker", "email": "second@example.test", "phone": "0812345678"},
            "notes": "different notes",
            "quoteToken": quoted2["data"]["token"].as_str().expect("quote2 token again")
        })
        .to_string();
        let (status, conflicted2) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            headers2("22222222-3333-4444-8555-666666666666"),
            Some(conflict2_body),
        )
        .await;
        assert_eq!(status, 409, "{conflicted2}");
        assert_eq!(
            conflicted2["error"]["code"], "PMS_KEY_REUSED",
            "{conflicted2}"
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation'"
            )
            .await,
            2
        );
        let token2_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_tokens WHERE reservation_id=$1",
        )
        .bind(&rid2)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(token2_count, 1);

        sqlx::query(
            "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-foreign','other-company','north','Foreign Riverside','2027-01-15','open',$1,1,'maker',1)",
        )
        .bind(config())
        .execute(pool)
        .await
        .unwrap();
        let cross_body = serde_json::json!({
            "propertyId": "property-foreign",
            "guest": {"name": "Cross Booker", "email": "cross@example.test", "phone": "0812345678"},
            "notes": "",
            "quoteToken": quote_token
        })
        .to_string();
        let (status, cross_denied) = call(
            addr,
            "POST",
            "/api/public/booking/acme/reservations",
            post_headers(
                ORIGIN,
                None,
                Some("33333333-4444-4555-8666-777777777777"),
            ),
            Some(cross_body),
        )
        .await;
        assert_eq!(status, 422, "{cross_denied}");
        assert_eq!(
            cross_denied["error"]["code"], "PMS_QUOTE_INVALID",
            "{cross_denied}"
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-1' AND kind='reservation'"
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE property_id='property-foreign'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_records WHERE kind='guest' AND data_json::jsonb->>'email'='cross@example.test'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*)::bigint FROM pms_booking_receipts WHERE id='33333333-4444-4555-8666-777777777777'"
            )
            .await,
            0
        );
        let foreign_version: i64 = sqlx::query_scalar(
            "SELECT version FROM pms_properties WHERE company_id='other-company' AND id='property-foreign'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_version, 1);
        let token_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_tokens WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(token_count, 2);
        let email_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM pms_booking_emails WHERE reservation_id=$1",
        )
        .bind(&rid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(email_count, 2);
    })
    .await;
}
