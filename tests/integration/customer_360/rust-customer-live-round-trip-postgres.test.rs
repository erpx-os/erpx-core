#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_customer_360_server::public::customer_notes_http::{
    CustomerNotesHttpTarget, customer_notes_http_router,
};
use erpx_customer_360_server::public::customer_activity_http::{
    CustomerActivityHttpTarget, customer_activity_http_router,
};
use erpx_customer_360_server::public::customer_timeline_activity_http::{
    CustomerTimelineActivityHttpTarget, customer_timeline_activity_http_router,
};
use erpx_customer_360_server::public::customer_timeline_http::{
    CustomerTimelineHttpTarget, customer_timeline_http_router,
};
use erpx_customer_product_ui::port::{CustomerError, CustomerPort, HttpCustomerPort};
use erpx_customer_product_ui::{NoteChangeInput, NoteCreateInput};
use erpx_platform_composition::customer_360::{
    Customer360Backend, Customer360Configuration, Customer360Service,
};
use erpx_platform_composition::customer_360_notes::{CustomerNotesBackend, CustomerNotesService};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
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

fn hdrs_b(
    p: &review::Prepared,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = hdrs(p, assignment_version, key);
    for (name, value) in &mut headers {
        if name == "cookie" {
            *value = format!("__Host-erpx-product={}", p.reviewer_token.expose());
        }
        if name == "x-erpx-context-assignment" {
            *value = "finance-fixture-b".to_owned();
        }
    }
    headers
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
    let service = CustomerNotesService::new(
        p.authorizer.clone(),
        Customer360Configuration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(CustomerNotesBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    let notes = customer_notes_http_router(vec![CustomerNotesHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend,
    }])
    .unwrap();
    let timeline_service = Customer360Service::new(
        p.authorizer.clone(),
        Customer360Configuration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let timeline_backend = Arc::new(Customer360Backend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(timeline_service),
    ));
    let timeline_activity =
        customer_timeline_activity_http_router(vec![CustomerTimelineActivityHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: "company".into(),
            backend: timeline_backend.clone(),
        }])
        .unwrap();
    let activity = customer_activity_http_router(vec![CustomerActivityHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: timeline_backend.clone(),
    }])
    .unwrap();
    let timeline = customer_timeline_http_router(vec![CustomerTimelineHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        company_id: "company".into(),
        backend: timeline_backend,
    }])
    .unwrap();
    timeline.merge(timeline_activity).merge(activity).merge(notes)
}

async fn grant(p: &review::Prepared, revision: i64, permissions: &[&str], version: i64) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)",
    )
    .bind(
        serde_json::to_string(
            &{
                let mut owned: Vec<&str> = permissions.to_vec();
                if !owned.contains(&"module.field_service.read") {
                    owned.push("module.field_service.read");
                }
                owned
            },
        )
        .unwrap(),
    )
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
        "UPDATE assignments SET modules_json='[\"finance\",\"customer_360\",\"field_service\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET modules_json='[\"finance\",\"customer_360\",\"field_service\"]',version=$1 WHERE id='finance-fixture-b'",
    )
    .bind(version)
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
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_version=$1 WHERE assignment_id='finance-fixture-b'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('customer-live','company','customer','CUST-LIVE','Live Customer','THB','active',1,0,0) ON CONFLICT DO NOTHING",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO field_service_agreements(id,company_id,branch_id,department_id,customer_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,version,created_at,updated_at) VALUES('agreement-live-1','company','branch-live',NULL,'customer-live','Live Service Agreement','2026-01-01','2026-12-31','THB',0,'draft','fixture',1,1800000000000,1800000000000) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_agreements(id,company_id,branch_id,department_id,customer_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,version,created_at,updated_at) VALUES('agreement-foreign-1','foreign','branch-live',NULL,'customer-live','Foreign Service Agreement','2026-01-01','2026-12-31','THB',0,'draft','fixture',1,1800000001000,1800000001000) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_agreement_events(id,agreement_id,version,action,actor_id,reason,status,created_at) VALUES('agreement-live-event-1','agreement-live-1',1,'create','fixture','seed','draft',1800000000000) ON CONFLICT DO NOTHING;\
         INSERT INTO field_service_agreement_events(id,agreement_id,version,action,actor_id,reason,status,created_at) VALUES('agreement-foreign-event-1','agreement-foreign-1',1,'create','fixture','seed','draft',1800000001000) ON CONFLICT DO NOTHING",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn notes(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body["data"]["notes"].as_array().cloned().unwrap_or_default()
}

fn activity_rows(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body["data"]["rows"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn customer_live_note_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.customer_360.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let create_body = serde_json::json!({
            "customerId": "customer-live",
            "expectedVersion": 1,
            "channel": "phone",
            "occurredAt": 1800000000000_i64,
            "body": "Live contact summary"
        })
        .to_string();
        let mut ch = hdrs(&p, "4", Some("customer-live-note-1"));
        ch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/customer-notes",
            ch,
            Some(create_body),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("note id").to_owned();
        assert_eq!(id, "contact-customer-live-note-1", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        assert_eq!(created["data"]["status"], "active", "{created}");

        let (status, read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customer-notes?customerId=customer-live",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["data"]["customer"]["id"], "customer-live", "{read}");
        assert_eq!(read["data"]["customer"]["version"], 1, "{read}");
        assert_eq!(read["data"]["canCreate"], true, "{read}");
        let rows = notes(&read);
        assert_eq!(rows.len(), 1, "{read}");
        assert_eq!(rows[0]["id"], id, "{read}");
        assert_eq!(rows[0]["body"], "Live contact summary", "{read}");
        assert_eq!(rows[0]["channel"], "phone", "{read}");
        assert_eq!(rows[0]["status"], "active", "{read}");
        assert_eq!(rows[0]["version"], 1, "{read}");
        assert_eq!(rows[0]["canChange"], true, "{read}");

        let correct_body = serde_json::json!({
            "id": id,
            "expectedVersion": 1,
            "action": "correct",
            "body": "Corrected live summary",
            "reason": "Live correction reason"
        })
        .to_string();
        let mut uh = hdrs(&p, "4", Some("customer-live-note-correct-1"));
        uh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, corrected) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/customer-notes",
            uh,
            Some(correct_body),
        )
        .await;
        assert_eq!(status, 200, "{corrected}");
        assert_eq!(corrected["data"]["id"], id, "{corrected}");
        assert_eq!(corrected["data"]["version"], 2, "{corrected}");
        assert_eq!(corrected["data"]["status"], "active", "{corrected}");

        let (status, read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customer-notes?customerId=customer-live",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        let rows = notes(&read);
        assert_eq!(rows.len(), 1, "{read}");
        assert_eq!(rows[0]["body"], "Corrected live summary", "{read}");
        assert_eq!(rows[0]["version"], 2, "{read}");
        let history = read["data"]["history"].as_array().unwrap();
        assert_eq!(history.len(), 2, "{read}");
        assert!(history.iter().any(|row| row["action"] == "create"), "{read}");
        assert!(
            history.iter().any(|row| row["action"] == "correct"),
            "{read}"
        );

        let stored: (String, String, i64, String, String) = sqlx::query_as(
            "SELECT body,status,version::bigint,channel,customer_id FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "Corrected live summary".into(),
                "active".into(),
                2,
                "phone".into(),
                "customer-live".into()
            )
        );
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(events, 2);
        let party_version: i64 =
            sqlx::query_scalar("SELECT version::bigint FROM finance_parties WHERE id='customer-live'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(party_version, 1);

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "module.customer_360.read",
            ],
            5,
        )
        .await;

        let denied_body = serde_json::json!({
            "customerId": "customer-live",
            "expectedVersion": 1,
            "channel": "phone",
            "occurredAt": 1800000000000_i64,
            "body": "Denied live summary"
        })
        .to_string();
        let mut dh = hdrs(&p, "5", Some("customer-live-denied-note"));
        dh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/customer-notes",
            dh,
            Some(denied_body),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let denied_correct_body = serde_json::json!({
            "id": id,
            "expectedVersion": 2,
            "action": "correct",
            "body": "Denied live correction",
            "reason": "Denied correction reason"
        })
        .to_string();
        let mut dch = hdrs(&p, "5", Some("customer-live-denied-correct"));
        dch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_correct) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/customer-notes",
            dch,
            Some(denied_correct_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_correct}");

        let after: (i64, i64, i64, String) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM customer_contact_notes WHERE company_id='company' AND customer_id='customer-live'),\
             (SELECT version::bigint FROM customer_contact_notes WHERE id=$1),\
             (SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1),\
             (SELECT body FROM customer_contact_notes WHERE id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 2, 2, "Corrected live summary".into()));

        let (status, read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customer-notes?customerId=customer-live",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        let rows = notes(&read);
        assert_eq!(rows.len(), 1, "{read}");
        assert_eq!(rows[0]["body"], "Corrected live summary", "{read}");
        assert_eq!(read["data"]["canCreate"], false, "{read}");

        grant(
            &p,
            4,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.customer_360.read",
            ],
            6,
        )
        .await;
        let (status, read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customer-notes?customerId=customer-live",
            hdrs_b(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["data"]["canCreate"], true, "{read}");
        let rows = notes(&read);
        assert_eq!(rows.len(), 1, "{read}");
        assert_eq!(rows[0]["canChange"], true, "{read}");

        grant(
            &p,
            5,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "module.customer_360.read",
            ],
            7,
        )
        .await;
        let revoked_body = serde_json::json!({
            "id": id,
            "expectedVersion": 2,
            "action": "correct",
            "body": "Revoked manager correction",
            "reason": "Revoked manager correction reason"
        })
        .to_string();
        let mut rh = hdrs_b(&p, "7", Some("customer-live-revoked-correct"));
        rh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, revoked) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/customer-notes",
            rh,
            Some(revoked_body),
        )
        .await;
        assert_eq!(status, 403, "{revoked}");
        assert_eq!(
            revoked["error"]["code"], "CUSTOMER_NOTE_OWNER_REQUIRED",
            "{revoked}"
        );

        let (status, read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customer-notes?customerId=customer-live",
            hdrs_b(&p, "7", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["data"]["canCreate"], true, "{read}");
        let rows = notes(&read);
        assert_eq!(rows.len(), 1, "{read}");
        assert_eq!(rows[0]["body"], "Corrected live summary", "{read}");
        assert_eq!(rows[0]["version"], 2, "{read}");
        assert_eq!(rows[0]["canChange"], false, "{read}");
        let history = read["data"]["history"].as_array().unwrap();
        assert_eq!(history.len(), 2, "{read}");
        let after: (i64, i64, i64, String) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM customer_contact_notes WHERE company_id='company' AND customer_id='customer-live'),\
             (SELECT version::bigint FROM customer_contact_notes WHERE id=$1),\
             (SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1),\
             (SELECT body FROM customer_contact_notes WHERE id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 2, 2, "Corrected live summary".into()));
    })
    .await;
}

struct DioxusTransport {
    addr: std::net::SocketAddr,
    phase: Arc<AtomicU8>,
}

fn phase_name(phase: u8) -> &'static str {
    match phase {
        1 => "connect",
        2 => "write",
        3 => "read",
        4 => "parse",
        _ => "setup",
    }
}

fn kind_name(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::TimedOut => "timed_out",
        std::io::ErrorKind::WouldBlock => "would_block",
        _ => "other",
    }
}

impl DioxusTransport {
    fn blocking(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let addr = self.addr;
        let phase = self.phase.clone();
        let task_phase = phase.clone();
        let method = method.to_owned();
        let url = url.to_owned();
        let headers = headers.to_owned();
        let body = body.map(str::to_owned);
        let handle = tokio::runtime::Handle::current();
        let joined = tokio::task::block_in_place(|| {
            handle.block_on(tokio::task::spawn_blocking(move || {
                exchange_raw(addr, &method, &url, &headers, body.as_deref(), &task_phase)
            }))
        });
        joined.map_err(|_| {
            format!(
                "dioxus transport failed phase={}",
                phase_name(phase.load(Ordering::SeqCst))
            )
        })
    }
}

fn exchange_raw(
    addr: std::net::SocketAddr,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    phase: &Arc<AtomicU8>,
) -> TransportResponse {
    let path = url
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|index| &rest[index..]))
        .expect("dioxus url path");
    let mut raw = format!("{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\n");
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("host") {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = body {
        raw.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    raw.push_str("connection: close\r\n\r\n");
    if let Some(body) = body {
        raw.push_str(body);
    }
    phase.store(1, Ordering::SeqCst);
    let mut stream = TcpStream::connect(addr).unwrap_or_else(|error| {
        panic!(
            "dioxus transport failed phase=connect kind={}",
            kind_name(&error)
        )
    });
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .expect("write timeout");
    phase.store(2, Ordering::SeqCst);
    stream
        .write_all(raw.as_bytes())
        .unwrap_or_else(|error| {
            panic!(
                "dioxus transport failed phase=write kind={}",
                kind_name(&error)
            )
        });
    phase.store(3, Ordering::SeqCst);
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap_or_else(|error| {
        panic!(
            "dioxus transport failed phase=read kind={}",
            kind_name(&error)
        )
    });
    phase.store(4, Ordering::SeqCst);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .expect("dioxus response status");
    let body = text.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned();
    TransportResponse { status, body }
}

impl Transport for DioxusTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.blocking("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.blocking("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.blocking("PATCH", url, headers, Some(body))
    }
}

fn dioxus_port(
    addr: std::net::SocketAddr,
    headers: Vec<(String, String)>,
) -> HttpCustomerPort<DioxusTransport> {
    HttpCustomerPort::new(
        format!("http://{addr}"),
        "acme",
        headers,
        DioxusTransport {
            addr,
            phase: Arc::new(AtomicU8::new(0)),
        },
    )
}

async fn all_timeline_ids(
    port: &HttpCustomerPort<DioxusTransport>,
    customer: &str,
) -> Vec<String> {
    let mut ids = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = port
            .get_customer_page(customer, cursor.as_deref())
            .await
            .expect("timeline page read")
            .expect("timeline customer page");
        ids.extend(page.items.iter().map(|item| item.id.clone()));
        cursor = page.next_cursor.clone();
        if cursor.is_none() {
            break;
        }
    }
    ids
}

async fn fresh_context(p: &review::Prepared) -> Context {
    let row: (String, String, i64, i64) = sqlx::query_as(
        "SELECT company_id,assignment_id,revision,assignment_version FROM active_work_contexts \
         WHERE assignment_id='finance-fixture-a' AND company_id='company' AND user_id='fixture-a'",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .expect("fresh maker work context");
    let revision = u64::try_from(row.2).expect("fresh context revision");
    let assignment_version = u64::try_from(row.3).expect("fresh assignment version");
    Context::new(row.0, row.1, revision, assignment_version, None, None)
        .expect("fresh maker context")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn customer_dioxus_caller_composition_postgres_round_trip() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.customer_360.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch-live','branch','branch-live','Branch Live','company','company','branch-live','active'),('branch-other','branch','branch-other','Branch Other','company','company','branch-other','active'),('department-live','department','department-live','Department Live','branch-live','company','branch-live','active'),('department-other','department','department-other','Department Other','branch-live','company','branch-live','active') ON CONFLICT DO NOTHING;\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('customer-foreign-co','company','customer','CUST-FCO','Foreign Co Customer','THB','active',1,0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-so-live','company','branch-live',NULL,'sales','SO-LIVE-3001','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',1800000003000,1800000003000),('order-so-other','company','branch-other',NULL,'sales','SO-LIVE-3002','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',1800000004000,1800000004000),('order-so-dept','company','branch-live','department-live','sales','SO-LIVE-3003','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',1800000005000,1800000005000) ON CONFLICT DO NOTHING;\
             INSERT INTO field_service_agreements(id,company_id,branch_id,department_id,customer_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,version,created_at,updated_at) VALUES('agreement-foreigncust-1','company','branch-live',NULL,'customer-foreign-co','Foreign Customer Agreement','2026-01-01','2026-12-31','THB',0,'draft','fixture',1,1800000006000,1800000006000),('agreement-branch-other-1','company','branch-other',NULL,'customer-live','Other Branch Agreement','2026-01-01','2026-12-31','THB',0,'draft','fixture',1,1800000007000,1800000007000),('agreement-live-dept','company','branch-live','department-live','customer-live','Live Dept Agreement','2026-01-01','2026-12-31','THB',0,'draft','fixture',1,1800000008000,1800000008000),('agreement-dept-other-1','company','branch-live','department-other','customer-live','Other Dept Agreement','2026-01-01','2026-12-31','THB',0,'draft','fixture',1,1800000009000,1800000009000) ON CONFLICT DO NOTHING;\
             INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES('ticket-so-live','company','branch-live',NULL,'order-so-live','customer-live','Live service case','Live issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000003000,1800000003000),('ticket-so-divbranch','company','branch-live',NULL,'order-so-live','customer-live','Divergent branch service case','Divergent branch issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000004000,1800000004000),('ticket-so-divso','company','branch-other',NULL,'order-so-other','customer-live','Divergent commerce service case','Divergent commerce issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000005000,1800000005000),('ticket-so-foreigncust','company','branch-live',NULL,'order-so-live','customer-live','Foreign customer agreement case','Foreign customer issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000006000,1800000006000),('ticket-so-agbranch','company','branch-live',NULL,'order-so-live','customer-live','Divergent agreement branch case','Divergent agreement branch issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000007000,1800000007000),('ticket-so-dept','company','branch-live','department-live','order-so-dept','customer-live','Dept service case','Dept issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000008000,1800000008000),('ticket-so-deptdiv','company','branch-live','department-live','order-so-dept','customer-live','Divergent dept service case','Divergent dept issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000009000,1800000009000),('ticket-so-agdept','company','branch-live','department-live','order-so-dept','customer-live','Divergent agreement dept case','Divergent agreement dept issue','fixture-a','2026-11-25','open',1,'fixture-a',1800000010000,1800000010000) ON CONFLICT DO NOTHING;\
             INSERT INTO field_service_orders(id,company_id,branch_id,department_id,ticket_id,ticket_version,agreement_id,agreement_version,issue,site,technician_id,status,version,created_by,created_at,updated_at) VALUES('so-live-1','company','branch-live',NULL,'ticket-so-live',1,'agreement-live-1',1,'Live issue','Live site','technician','scheduled',1,'fixture-a',1800000003000,1800000003000),('so-divbranch-1','company','branch-other',NULL,'ticket-so-divbranch',1,'agreement-live-1',1,'Divergent branch issue','Divergent site','technician','scheduled',1,'fixture-a',1800000004000,1800000004000),('so-divso-1','company','branch-live',NULL,'ticket-so-divso',1,'agreement-live-1',1,'Divergent commerce issue','Divergent site','technician','scheduled',1,'fixture-a',1800000005000,1800000005000),('so-foreigncust-1','company','branch-live',NULL,'ticket-so-foreigncust',1,'agreement-foreigncust-1',1,'Foreign customer issue','Foreign site','technician','scheduled',1,'fixture-a',1800000006000,1800000006000),('so-agbranch-1','company','branch-live',NULL,'ticket-so-agbranch',1,'agreement-branch-other-1',1,'Divergent agreement branch issue','Divergent site','technician','scheduled',1,'fixture-a',1800000007000,1800000007000),('so-dept-1','company','branch-live','department-live','ticket-so-dept',1,'agreement-live-dept',1,'Dept issue','Dept site','technician','scheduled',1,'fixture-a',1800000008000,1800000008000),('so-deptdiv-1','company','branch-live','department-other','ticket-so-deptdiv',1,'agreement-live-dept',1,'Divergent dept issue','Divergent site','technician','scheduled',1,'fixture-a',1800000009000,1800000009000),('so-agdept-1','company','branch-live','department-live','ticket-so-agdept',1,'agreement-dept-other-1',1,'Divergent agreement dept issue','Divergent site','technician','scheduled',1,'fixture-a',1800000010000,1800000010000) ON CONFLICT DO NOTHING;\
             INSERT INTO field_service_order_events(id,order_id,version,action,actor_id,reason,status,technician_id,details_json,created_at) VALUES('service-order-live-event-1','so-live-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000003000),('service-order-divbranch-event-1','so-divbranch-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000004000),('service-order-divso-event-1','so-divso-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000005000),('service-order-foreigncust-event-1','so-foreigncust-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000006000),('service-order-agbranch-event-1','so-agbranch-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000007000),('service-order-dept-event-1','so-dept-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000008000),('service-order-deptdiv-event-1','so-deptdiv-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000009000),('service-order-agdept-event-1','so-agdept-1',1,'schedule','fixture-a','seed','scheduled','technician','{}',1800000010000) ON CONFLICT DO NOTHING",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        let mut fill_sql = String::new();
        for version in 2..30_i64 {
            fill_sql.push_str(&format!(
                "INSERT INTO field_service_order_events(id,order_id,version,action,actor_id,reason,status,technician_id,details_json,created_at) VALUES('service-order-live-fill-{version}','so-live-1',{version},'schedule','fixture-a','seed','scheduled','technician','{{}}',{});",
                1_799_999_999_000 - (version - 2) * 1000
            ));
        }
        sqlx::raw_sql(sqlx::AssertSqlSafe(fill_sql))
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('customer-foreign','foreign','customer','CUST-FRN','Foreign Customer','THB','active',1,0,0) ON CONFLICT DO NOTHING",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        for order_sql in [
            "INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-live','company','company','sales','SO-LIVE-2045','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
            "INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-foreign','foreign','company','sales','SO-FOREIGN-2045','customer-foreign',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
            "INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-purchase','company','company','purchase','PO-LIVE-2045','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
        ] {
            sqlx::query(order_sql)
                .execute(p.system.holdings[0].raw())
                .await
                .unwrap();
        }
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let port = dioxus_port(addr, hdrs(&p, "4", None)).with_context(fresh_context(&p).await);
        for index in 0..31_i64 {
            sqlx::query(
                "INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES($1,'company','company','sales',$2,'customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',$3,$3) ON CONFLICT DO NOTHING",
            )
            .bind(format!("order-cursor-{index:02}"))
            .bind(format!("SO-CURSOR-{index:02}"))
            .bind(1_700_000_000_000_i64 + index * 1_000)
            .execute(pool)
            .await
            .unwrap();
        }

        let detail = port
            .get_customer_page("customer-live", None)
            .await
            .expect("composition timeline read")
            .expect("customer-live in company scope");
        assert_eq!(detail.customer.id, "customer-live");
        assert_eq!(detail.customer.name, "Live Customer");
        assert_eq!(detail.customer.code, "CUST-LIVE");
        assert!(
            detail.items.iter().all(|item| item.source_type != "contact"),
            "no contact timeline rows before the order note: {:?}",
            detail.items
        );
        let item = detail
            .items
            .iter()
            .find(|item| item.id == "service-agreement:agreement-live-event-1")
            .expect("live agreement event in timeline");
        assert_eq!(item.source_id, "agreement-live-1");
        assert_eq!(item.source_type, "field_service");
        assert_eq!(item.title, "Field service agreement · Live Service Agreement");
        assert_eq!(item.status, "create");
        assert_eq!(item.version, 1);
        assert_eq!(item.at, 1800000000000);
        assert_eq!(item.href, "/field-service");
        assert!(
            !detail
                .items
                .iter()
                .any(|item| item.id == "service-agreement:agreement-foreign-event-1"),
            "{detail:?}"
        );
        assert!(
            detail
                .coverage
                .iter()
                .any(|entry| entry == "Field Service agreements and visits"),
            "{:?}",
            detail.coverage
        );
        let service_item = detail
            .items
            .iter()
            .find(|item| item.id == "service-order:service-order-live-event-1")
            .expect("live service order event in timeline");
        assert_eq!(service_item.source_id, "so-live-1");
        assert_eq!(service_item.source_type, "field_service");
        assert_eq!(service_item.title, "Field service · Live service case");
        assert_eq!(service_item.status, "schedule");
        assert_eq!(service_item.version, 1);
        assert_eq!(service_item.at, 1800000003000);
        assert_eq!(service_item.href, "/field-service/so-live-1");
        assert_eq!(detail.items.len(), 30, "{detail:?}");
        let mut union_ids: Vec<String> =
            detail.items.iter().map(|item| item.id.clone()).collect();
        let mut cursor = detail
            .next_cursor
            .clone()
            .expect("seeded cursor orders and service fill events exceed the default 30-item page");
        assert!(!cursor.is_empty());
        let mut pages = 1_usize;
        while !cursor.is_empty() {
            let next_page = port
                .get_customer_page("customer-live", Some(&cursor))
                .await
                .expect("composition timeline cursor page")
                .expect("customer-live cursor page");
            pages += 1;
            assert!(!next_page.items.is_empty(), "{next_page:?}");
            for seen in &next_page.items {
                assert!(!union_ids.contains(&seen.id), "duplicate across pages: {seen:?}");
            }
            assert!(
                !next_page
                    .items
                    .iter()
                    .any(|item| item.id == "service-agreement:agreement-foreign-event-1"),
                "{next_page:?}"
            );
            union_ids.extend(next_page.items.iter().map(|item| item.id.clone()));
            match next_page.next_cursor.clone() {
                Some(next) => {
                    assert!(!next.is_empty());
                    cursor = next;
                }
                None => cursor = String::new(),
            }
        }
        assert!(pages > 1, "{pages}");
        assert!(
            union_ids
                .iter()
                .all(|id| id != "service-agreement:agreement-foreign-event-1"),
            "{union_ids:?}"
        );
        assert!(
            union_ids
                .iter()
                .all(|id| id != "service-order:service-order-foreigncust-event-1"),
            "{union_ids:?}"
        );
        assert!(
            union_ids.contains(&"service-order:service-order-live-fill-29".to_owned()),
            "{union_ids:?}"
        );
        for index in 0..31 {
            assert!(
                union_ids.contains(&format!("order:order-cursor-{index:02}")),
                "seeded cursor order {index:02} missing from page union: {union_ids:?}"
            );
        }
        sqlx::query("DELETE FROM commerce_orders WHERE left(id,13)='order-cursor-'")
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(
            port.get_customer_page("customer-foreign", None).await,
            Ok(None)
        );
        let mut branch_hdrs = hdrs(&p, "4", None);
        branch_hdrs.push(("x-erpx-workspace-branch".to_owned(), "branch-live".to_owned()));
        let fresh = fresh_context(&p).await;
        let branch_context = Context::new(
            fresh.company(),
            fresh.assignment(),
            fresh.revision(),
            fresh.assignment_version(),
            Some("branch-live".to_owned()),
            None,
        )
        .expect("scoped branch-live context");
        let branch_port = dioxus_port(addr, branch_hdrs.clone()).with_context(branch_context);
        let branch_ids = all_timeline_ids(&branch_port, "customer-live").await;
        assert!(
            branch_ids.contains(&"service-order:service-order-live-event-1".to_owned()),
            "{branch_ids:?}"
        );
        assert!(
            !branch_ids.contains(&"service-order:service-order-agbranch-event-1".to_owned()),
            "{branch_ids:?}"
        );
        assert!(
            !branch_ids.contains(&"service-order:service-order-divbranch-event-1".to_owned()),
            "{branch_ids:?}"
        );
        assert!(
            !branch_ids.contains(&"service-order:service-order-divso-event-1".to_owned()),
            "{branch_ids:?}"
        );
        assert!(
            !branch_ids.contains(&"service-order:service-order-foreigncust-event-1".to_owned()),
            "{branch_ids:?}"
        );
        let mut dept_hdrs = hdrs(&p, "4", None);
        dept_hdrs.push(("x-erpx-workspace-branch".to_owned(), "branch-live".to_owned()));
        dept_hdrs.push((
            "x-erpx-workspace-department".to_owned(),
            "department-live".to_owned(),
        ));
        let fresh = fresh_context(&p).await;
        let dept_context = Context::new(
            fresh.company(),
            fresh.assignment(),
            fresh.revision(),
            fresh.assignment_version(),
            Some("branch-live".to_owned()),
            Some("department-live".to_owned()),
        )
        .expect("scoped department-live context");
        let dept_port = dioxus_port(addr, dept_hdrs.clone()).with_context(dept_context);
        let dept_ids = all_timeline_ids(&dept_port, "customer-live").await;
        assert!(
            dept_ids.contains(&"service-order:service-order-dept-event-1".to_owned()),
            "{dept_ids:?}"
        );
        assert!(
            !dept_ids.contains(&"service-order:service-order-agdept-event-1".to_owned()),
            "{dept_ids:?}"
        );
        assert!(
            !dept_ids.contains(&"service-order:service-order-deptdiv-event-1".to_owned()),
            "{dept_ids:?}"
        );
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&query=service-order-live-event-1",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let rows = activity_rows(&body);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0]["id"], "service-order:service-order-live-event-1");
        assert_eq!(rows[0]["customer_id"], "customer-live");
        assert_eq!(rows[0]["customer_name"], "Live Customer");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&customerId=customer-foreign-co&query=service-order-live-event-1",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&customerId=customer-live&query=service-order-foreigncust-event-1",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&query=service-order-divbranch-event-1",
            branch_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&query=service-order-agbranch-event-1",
            branch_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&query=service-order-dept-event-1",
            dept_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let rows = activity_rows(&body);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0]["customer_id"], "customer-live");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&query=service-order-agdept-event-1",
            dept_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/timeline-activity?from=1800000000000&to=1800000011000&query=service-order-deptdiv-event-1",
            dept_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/activity?from=1800000000000&to=1800000011000&limit=100&recordId=service-order%3Aservice-order-live-event-1",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let rows = activity_rows(&body);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0]["id"], "service-order:service-order-live-event-1");
        assert_eq!(rows[0]["customer_id"], "customer-live");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/activity?from=1800000000000&to=1800000011000&limit=100&recordId=service-order%3Aservice-order-foreigncust-event-1",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/activity?from=1800000000000&to=1800000011000&limit=100&recordId=service-order%3Aservice-order-agbranch-event-1",
            branch_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");
        let (status, body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customers/activity?from=1800000000000&to=1800000011000&limit=100&recordId=service-order%3Aservice-order-divbranch-event-1",
            branch_hdrs.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(activity_rows(&body).is_empty(), "{body}");

        assert_eq!(
            port.list_notes("customer-foreign").await,
            Err(CustomerError::NotFound)
        );

        let order_view = port
            .list_notes_for_order("order-live")
            .await
            .expect("scoped order notes read");
        assert_eq!(
            order_view.order.as_ref().expect("order source").id,
            "order-live"
        );
        assert_eq!(order_view.customer.id, "customer-live");
        assert!(order_view.notes.is_empty());
        assert_eq!(
            port.list_notes_for_order("order-foreign").await,
            Err(CustomerError::NotFound)
        );
        assert_eq!(
            port.list_notes_for_order("order-purchase").await,
            Err(CustomerError::Invalid(
                "Use a customer sales order or quotation.".into()
            ))
        );
        for order_sql in [
            "INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-purchase-foreign','foreign','company',NULL,'purchase','PO-FOREIGN-2045','customer-foreign',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
            "INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-purchase-branch-live','company','branch-live',NULL,'purchase','PO-BRANCH-2045','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
            "INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-purchase-branch-other','company','branch-other',NULL,'purchase','PO-BRANCH-OTHER-2045','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
            "INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-purchase-dept-live','company','branch-live','department-live','purchase','PO-DEPT-2045','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
            "INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-purchase-dept-other','company','branch-live','department-other','purchase','PO-DEPT-OTHER-2045','customer-live',NULL,'THB','2026-11-01','2026-11-10',100,0,'confirmed',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
        ] {
            sqlx::query(order_sql).execute(pool).await.unwrap();
        }
        assert_eq!(
            port.list_notes_for_order("order-purchase-foreign").await,
            Err(CustomerError::NotFound)
        );
        assert_eq!(
            branch_port.list_notes_for_order("order-purchase-branch-other").await,
            Err(CustomerError::NotFound)
        );
        assert_eq!(
            branch_port.list_notes_for_order("order-purchase-branch-live").await,
            Err(CustomerError::Invalid(
                "Use a customer sales order or quotation.".into()
            ))
        );
        assert_eq!(
            dept_port.list_notes_for_order("order-purchase-dept-other").await,
            Err(CustomerError::NotFound)
        );
        assert_eq!(
            dept_port.list_notes_for_order("order-purchase-dept-live").await,
            Err(CustomerError::Invalid(
                "Use a customer sales order or quotation.".into()
            ))
        );
        assert_eq!(
            port.list_notes_for_order("order-purchase-missing").await,
            Err(CustomerError::NotFound)
        );

        let before = port.list_notes("customer-live").await.expect("empty notes");
        assert!(before.notes.is_empty());
        assert!(before.can_create);

        let input = NoteCreateInput {
            customer_id: Some("customer-live".to_owned()),
            order_id: None,
            expected_version: 1,
            channel: "phone".to_owned(),
            occurred_at: 1_800_000_000_000,
            body: "Dioxus composition note".to_owned(),
        };
        let created = port
            .create_note(&input, "customer-live-dioxus-note-1")
            .await
            .expect("composition note create");
        assert_eq!(created.id, "contact-customer-live-dioxus-note-1");
        assert_eq!(created.version, 1);
        assert_eq!(created.status, "active");

        let replayed = port
            .create_note(&input, "customer-live-dioxus-note-1")
            .await
            .expect("composition note idempotent replay");
        assert_eq!(replayed, created);

        let after = port
            .list_notes("customer-live")
            .await
            .expect("composition notes reload");
        assert_eq!(after.notes.len(), 1);
        assert_eq!(after.notes[0].id, created.id);
        assert_eq!(after.notes[0].body, "Dioxus composition note");
        assert_eq!(after.notes[0].customer_id, "customer-live");
        assert_eq!(after.customer.id, "customer-live");
        assert_eq!(after.notes[0].channel, "phone");
        assert_eq!(after.notes[0].occurred_at, 1_800_000_000_000);
        assert_eq!(after.notes[0].status, "active");
        assert_eq!(after.notes[0].version, 1);
        assert_eq!(after.notes[0].order_id, None);
        assert!(after.notes[0].can_change);
        assert_eq!(after.history.len(), 1);
        assert_eq!(after.history[0].note_id, created.id);
        assert_eq!(after.history[0].action, "create");
        assert_eq!(after.history[0].body, "Dioxus composition note");
        assert_eq!(after.history[0].version, 1);
        assert_eq!(after.history[0].reason, "Initial contact record");

        let correct = NoteChangeInput {
            id: created.id.clone(),
            expected_version: 1,
            action: "correct".to_owned(),
            body: "Dioxus corrected note".to_owned(),
            reason: "Dioxus correction reason".to_owned(),
        };
        let corrected = port
            .change_note(&correct, "customer-live-dioxus-note-correct-1")
            .await
            .expect("composition note correct");
        assert_eq!(corrected.id, created.id);
        assert_eq!(corrected.version, 2);
        assert_eq!(corrected.status, "active");

        let after_correct = port
            .list_notes("customer-live")
            .await
            .expect("composition notes reload after correct");
        assert_eq!(after_correct.notes.len(), 1);
        assert_eq!(after_correct.notes[0].id, created.id);
        assert_eq!(after_correct.notes[0].body, "Dioxus corrected note");
        assert_eq!(after_correct.notes[0].status, "active");
        assert_eq!(after_correct.notes[0].version, 2);
        assert!(after_correct.notes[0].can_change);
        assert_eq!(after_correct.history.len(), 2);
        assert!(
            after_correct
                .history
                .iter()
                .any(|row| row.action == "correct" && row.version == 2
                    && row.body == "Dioxus corrected note"
                    && row.reason == "Dioxus correction reason")
        );

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "module.customer_360.read",
            ],
            5,
        )
        .await;
        let port5 =
            dioxus_port(addr, hdrs(&p, "5", None)).with_context(fresh_context(&p).await);
        let denied_correct = NoteChangeInput {
            id: created.id.clone(),
            expected_version: 2,
            action: "correct".to_owned(),
            body: "Denied dioxus correction".to_owned(),
            reason: "Denied dioxus correction reason".to_owned(),
        };
        assert_eq!(
            port5.change_note(
                &denied_correct,
                "customer-live-dioxus-denied-correct-1"
            )
            .await,
            Err(CustomerError::Unauthorized)
        );
        let denied_archive = NoteChangeInput {
            id: created.id.clone(),
            expected_version: 2,
            action: "archive".to_owned(),
            body: "Dioxus corrected note".to_owned(),
            reason: "Denied dioxus archive reason".to_owned(),
        };
        assert_eq!(
            port5.change_note(
                &denied_archive,
                "customer-live-dioxus-denied-archive-1"
            )
            .await,
            Err(CustomerError::Unauthorized)
        );
        let denied_order_create = NoteCreateInput {
            customer_id: None,
            order_id: Some("order-live".to_owned()),
            expected_version: 1,
            channel: "phone".to_owned(),
            occurred_at: 1_800_000_000_000,
            body: "Denied dioxus order note".to_owned(),
        };
        assert_eq!(
            port5.create_note(
                &denied_order_create,
                "customer-live-dioxus-denied-order-1"
            )
            .await,
            Err(CustomerError::Unauthorized)
        );
        let still_readable = port5
            .get_customer_page("customer-live", None)
            .await
            .expect("timeline read with commerce.read after sales revocation")
            .expect("customer-live remains readable");
        assert_eq!(still_readable.customer.id, "customer-live");
        assert!(
            still_readable
                .items
                .iter()
                .any(|item| item.id == "service-agreement:agreement-live-event-1"),
            "{still_readable:?}"
        );
        assert!(
            !still_readable
                .items
                .iter()
                .any(|item| item.id == "service-agreement:agreement-foreign-event-1"),
            "{still_readable:?}"
        );
        let order_counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM customer_contact_notes WHERE order_id='order-live'),\
             (SELECT count(*)::bigint FROM customer_contact_notes WHERE company_id='company')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(order_counts, (0, 1));
        let unchanged: (String, String, i64, i64) = sqlx::query_as(
            "SELECT body,status,version::bigint,(SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1) FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&created.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            unchanged,
            (
                "Dioxus corrected note".to_owned(),
                "active".to_owned(),
                2,
                2
            )
        );

        grant(
            &p,
            4,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.customer_360.read",
            ],
            6,
        )
        .await;
        let port6 =
            dioxus_port(addr, hdrs(&p, "6", None)).with_context(fresh_context(&p).await);
        let (status, both_read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/customer-notes?customerId=customer-live&orderId=order-live",
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 422, "{both_read}");
        assert_eq!(both_read["error"]["code"], "SOURCE_REQUIRED", "{both_read}");
        let both_body = serde_json::json!({
            "customerId": "customer-live",
            "orderId": "order-live",
            "expectedVersion": 1,
            "channel": "phone",
            "occurredAt": 1_800_000_000_000_i64,
            "body": "Both source dioxus note"
        })
        .to_string();
        let mut both_hdrs = hdrs(&p, "6", Some("customer-live-dioxus-both-source-1"));
        both_hdrs.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, both_created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/customer-notes",
            both_hdrs,
            Some(both_body),
        )
        .await;
        assert_eq!(status, 422, "{both_created}");
        assert_eq!(
            both_created["error"]["code"], "SOURCE_REQUIRED",
            "{both_created}"
        );
        let order_counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM customer_contact_notes WHERE order_id='order-live'),\
             (SELECT count(*)::bigint FROM customer_contact_notes WHERE company_id='company')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(order_counts, (0, 1));
        let archive = NoteChangeInput {
            id: created.id.clone(),
            expected_version: 2,
            action: "archive".to_owned(),
            body: "Dioxus corrected note".to_owned(),
            reason: "Retire corrected dioxus note".to_owned(),
        };
        let archived = port6
            .change_note(&archive, "customer-live-dioxus-note-archive-1")
            .await
            .expect("composition note archive");
        assert_eq!(archived.id, created.id);
        assert_eq!(archived.version, 3);
        assert_eq!(archived.status, "archived");

        let after_archive = port6
            .list_notes("customer-live")
            .await
            .expect("composition notes reload after archive");
        assert_eq!(after_archive.notes.len(), 1);
        assert_eq!(after_archive.notes[0].id, created.id);
        assert_eq!(after_archive.notes[0].body, "Dioxus corrected note");
        assert_eq!(after_archive.notes[0].status, "archived");
        assert_eq!(after_archive.notes[0].version, 3);
        assert!(!after_archive.notes[0].can_change);
        assert_eq!(after_archive.history.len(), 3);
        assert!(
            after_archive
                .history
                .iter()
                .any(|row| row.action == "archive" && row.version == 3
                    && row.reason == "Retire corrected dioxus note")
        );

        let row: (String, String, i64, String, String, i64, Option<String>) = sqlx::query_as(
            "SELECT body,status,version,channel,customer_id,occurred_at,order_id FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&created.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "Dioxus corrected note".into(),
                "archived".into(),
                3,
                "phone".into(),
                "customer-live".into(),
                1_800_000_000_000,
                None
            )
        );
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1",
        )
        .bind(&created.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(events, 3);
        let party_version: i64 =
            sqlx::query_scalar("SELECT version::bigint FROM finance_parties WHERE id='customer-live'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(party_version, 1);

        let stored: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM customer_contact_notes WHERE company_id='company' AND customer_id='customer-live'),\
             (SELECT count(*)::bigint FROM customer_contact_notes WHERE company_id='foreign')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stored, (1, 0));

        grant(
            &p,
            5,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "module.customer_360.read",
            ],
            7,
        )
        .await;
        let port5 =
            dioxus_port(addr, hdrs(&p, "7", None)).with_context(fresh_context(&p).await);
        let read_only = port5
            .list_notes("customer-live")
            .await
            .expect("notes read without commerce.sales");
        assert_eq!(read_only.notes.len(), 1);
        assert!(!read_only.can_create);
        assert_eq!(
            port5.create_note(&input, "customer-live-dioxus-denied-1").await,
            Err(CustomerError::Unauthorized)
        );

        grant(
            &p,
            6,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.customer_360.read",
            ],
            8,
        )
        .await;
        let port8 =
            dioxus_port(addr, hdrs(&p, "8", None)).with_context(fresh_context(&p).await);
        let order_note_input = NoteCreateInput {
            customer_id: None,
            order_id: Some("order-live".to_owned()),
            expected_version: 1,
            channel: "phone".to_owned(),
            occurred_at: 1_800_000_000_000,
            body: "Dioxus order note".to_owned(),
        };
        let order_note = port8
            .create_note(&order_note_input, "customer-live-dioxus-order-note-1")
            .await
            .expect("composition order note create");
        assert_eq!(order_note.id, "contact-customer-live-dioxus-order-note-1");
        assert_eq!(order_note.version, 1);
        assert_eq!(order_note.status, "active");
        let order_after = port8
            .list_notes_for_order("order-live")
            .await
            .expect("composition order notes reload");
        assert_eq!(order_after.notes.len(), 1);
        assert_eq!(order_after.notes[0].id, order_note.id);
        assert_eq!(
            order_after.notes[0].order_id.as_deref(),
            Some("order-live")
        );
        assert!(order_after.notes[0].can_change);

        sqlx::query(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch-b','branch','branch-b','Branch B','company','company','branch-b','active') ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        let mut scoped_hdrs = hdrs(&p, "8", None);
        scoped_hdrs.push((
            "x-erpx-workspace-branch".to_owned(),
            "branch-b".to_owned(),
        ));
        let fresh = fresh_context(&p).await;
        let scoped_context = Context::new(
            fresh.company(),
            fresh.assignment(),
            fresh.revision(),
            fresh.assignment_version(),
            Some("branch-b".to_owned()),
            None,
        )
        .expect("scoped branch-b context");
        let scoped = dioxus_port(addr, scoped_hdrs).with_context(scoped_context);
        let scoped_correct = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 1,
            action: "correct".to_owned(),
            body: "Scoped dioxus correction".to_owned(),
            reason: "Scoped dioxus correction reason".to_owned(),
        };
        assert_eq!(
            scoped
                .change_note(
                    &scoped_correct,
                    "customer-live-dioxus-scoped-order-correct-1"
                )
                .await,
            Err(CustomerError::NotFound)
        );
        let scoped_archive = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 1,
            action: "archive".to_owned(),
            body: "Dioxus order note".to_owned(),
            reason: "Scoped dioxus archive reason".to_owned(),
        };
        assert_eq!(
            scoped
                .change_note(
                    &scoped_archive,
                    "customer-live-dioxus-scoped-order-archive-1"
                )
                .await,
            Err(CustomerError::NotFound)
        );
        let scoped_unchanged: (String, String, i64, i64) = sqlx::query_as(
            "SELECT body,status,version::bigint,(SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1) FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&order_note.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            scoped_unchanged,
            ("Dioxus order note".to_owned(), "active".to_owned(), 1, 1)
        );

        let authorized_correct = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 1,
            action: "correct".to_owned(),
            body: "Dioxus order note corrected".to_owned(),
            reason: "Authorized dioxus order correction".to_owned(),
        };
        let corrected = port8
            .change_note(
                &authorized_correct,
                "customer-live-dioxus-order-note-correct-1",
            )
            .await
            .expect("authorized order note correct");
        assert_eq!(corrected.id, order_note.id);
        assert_eq!(corrected.version, 2);
        assert_eq!(corrected.status, "active");
        let after_authorized: (String, String, i64, i64) = sqlx::query_as(
            "SELECT body,status,version::bigint,(SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1) FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&order_note.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            after_authorized,
            (
                "Dioxus order note corrected".to_owned(),
                "active".to_owned(),
                2,
                2
            )
        );
        let scoped_stale_correct = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 1,
            action: "correct".to_owned(),
            body: "Scoped stale correction".to_owned(),
            reason: "Scoped stale correction reason".to_owned(),
        };
        assert_eq!(
            scoped
                .change_note(
                    &scoped_stale_correct,
                    "customer-live-dioxus-scoped-order-correct-stale-1"
                )
                .await,
            Err(CustomerError::NotFound)
        );
        let scoped_stale_archive = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 1,
            action: "archive".to_owned(),
            body: "Dioxus order note corrected".to_owned(),
            reason: "Scoped stale archive reason".to_owned(),
        };
        assert_eq!(
            scoped
                .change_note(
                    &scoped_stale_archive,
                    "customer-live-dioxus-scoped-order-archive-stale-1"
                )
                .await,
            Err(CustomerError::NotFound)
        );
        let inscope_stale = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 1,
            action: "correct".to_owned(),
            body: "Stale correction".to_owned(),
            reason: "Stale correction reason".to_owned(),
        };
        assert!(matches!(
            port8
                .change_note(&inscope_stale, "customer-live-dioxus-order-note-stale-1")
                .await,
            Err(CustomerError::Conflict(_))
        ));
        let after_stale: (String, String, i64, i64) = sqlx::query_as(
            "SELECT body,status,version::bigint,(SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1) FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&order_note.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            after_stale,
            (
                "Dioxus order note corrected".to_owned(),
                "active".to_owned(),
                2,
                2
            )
        );
        let authorized_archive = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 2,
            action: "archive".to_owned(),
            body: "Dioxus order note corrected".to_owned(),
            reason: "Authorized dioxus order archive".to_owned(),
        };
        let archived_order = port8
            .change_note(
                &authorized_archive,
                "customer-live-dioxus-order-note-archive-1",
            )
            .await
            .expect("authorized order note archive");
        assert_eq!(archived_order.version, 3);
        assert_eq!(archived_order.status, "archived");
        let scoped_archived_correct = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 3,
            action: "correct".to_owned(),
            body: "Scoped archived correction".to_owned(),
            reason: "Scoped archived correction reason".to_owned(),
        };
        assert_eq!(
            scoped
                .change_note(
                    &scoped_archived_correct,
                    "customer-live-dioxus-scoped-order-correct-archived-1"
                )
                .await,
            Err(CustomerError::NotFound)
        );
        let scoped_archived_archive = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 3,
            action: "archive".to_owned(),
            body: "Dioxus order note corrected".to_owned(),
            reason: "Scoped archived archive reason".to_owned(),
        };
        assert_eq!(
            scoped
                .change_note(
                    &scoped_archived_archive,
                    "customer-live-dioxus-scoped-order-archive-archived-1"
                )
                .await,
            Err(CustomerError::NotFound)
        );
        let inscope_archived = NoteChangeInput {
            id: order_note.id.clone(),
            expected_version: 3,
            action: "correct".to_owned(),
            body: "Archived correction".to_owned(),
            reason: "Archived correction reason".to_owned(),
        };
        assert!(matches!(
            port8
                .change_note(
                    &inscope_archived,
                    "customer-live-dioxus-order-note-correct-archived-1"
                )
                .await,
            Err(CustomerError::Conflict(_))
        ));
        let after_archived_scoped: (String, String, i64, i64) = sqlx::query_as(
            "SELECT body,status,version::bigint,(SELECT count(*)::bigint FROM customer_contact_note_history WHERE note_id=$1) FROM customer_contact_notes WHERE id=$1 AND company_id='company'",
        )
        .bind(&order_note.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            after_archived_scoped,
            (
                "Dioxus order note corrected".to_owned(),
                "archived".to_owned(),
                3,
                3
            )
        );
        let archived_order_view = port8
            .list_notes_for_order("order-live")
            .await
            .expect("archived order notes reload");
        assert_eq!(archived_order_view.notes.len(), 1);
        assert_eq!(archived_order_view.notes[0].status, "archived");
        assert!(!archived_order_view.notes[0].can_change);

        let timeline_after = port8
            .get_customer_page("customer-live", None)
            .await
            .expect("timeline after order note")
            .expect("authenticated customer timeline after order note");
        let mut contact_history: Vec<(i64, String)> = timeline_after
            .items
            .iter()
            .filter(|item| item.source_type == "contact" && item.source_id == order_note.id)
            .map(|item| {
                assert_eq!(item.title, "Contact · phone");
                assert_eq!(item.href, "/commerce/orders/order-live/notes");
                (item.version, item.status.clone())
            })
            .collect();
        contact_history.sort();
        assert_eq!(
            contact_history,
            vec![
                (1, "create".to_owned()),
                (2, "correct".to_owned()),
                (3, "archive".to_owned())
            ]
        );
        assert!(
            all_timeline_ids(&port8, "customer-live")
                .await
                .iter()
                .any(|id| id == "order:order-live")
        );
        assert_eq!(
            port8
                .get_customer_page("customer-foreign", None)
                .await
                .expect("foreign timeline after order note"),
            None
        );

        sqlx::query(
            "INSERT INTO field_service_order_events(id,order_id,version,action,actor_id,reason,status,technician_id,details_json,created_at) VALUES('service-order-live-event-30','so-live-1',30,'schedule','fixture-a','reread','scheduled','technician','{}',1800000012000) ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        assert!(
            all_timeline_ids(&port8, "customer-live")
                .await
                .iter()
                .any(|id| id == "service-order:service-order-live-event-30"),
            "service order event inserted after the first timeline read must appear on reread"
        );

        let anonymous = dioxus_port(
            addr,
            vec![(
                "origin".to_owned(),
                "https://acme.example.test".to_owned(),
            )],
        );
        assert_eq!(
            anonymous.list_notes("customer-live").await,
            Err(CustomerError::Unauthorized)
        );
        assert_eq!(
            anonymous.get_customer_page("customer-live", None).await,
            Err(CustomerError::Unauthorized)
        );
    })
    .await;
}

