#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_customer_360_server::public::customer_notes_http::{
    CustomerNotesHttpTarget, customer_notes_http_router,
};
use erpx_customer_product_ui::NoteCreateInput;
use erpx_customer_product_ui::port::{CustomerError, CustomerPort, HttpCustomerPort};
use erpx_platform_composition::customer_360::Customer360Configuration;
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
    customer_notes_http_router(vec![CustomerNotesHttpTarget {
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
        "UPDATE assignments SET modules_json='[\"finance\",\"customer_360\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"customer_360\"]' WHERE id='finance-fixture-b'",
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
    sqlx::query(
        "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('customer-live','company','customer','CUST-LIVE','Live Customer','THB','active',1,0,0) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn notes(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body["data"]["notes"].as_array().cloned().unwrap_or_default()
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
        sqlx::query(
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('customer-foreign','foreign','customer','CUST-FRN','Foreign Customer','THB','active',1,0,0) ON CONFLICT DO NOTHING",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let port = dioxus_port(addr, hdrs(&p, "4", None)).with_context(fresh_context(&p).await);

        assert_eq!(
            port.list_notes("customer-foreign").await,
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
                "Dioxus composition note".into(),
                "active".into(),
                1,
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
        assert_eq!(events, 1);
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
    })
    .await;
}

