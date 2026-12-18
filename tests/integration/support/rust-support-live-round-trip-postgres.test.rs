#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::support_read_http::{
    SupportReadHttpTarget, support_read_http_router,
};
use erpx_platform_composition::support_ticket_command::SupportTicketCommand;
use erpx_platform_composition::support_ticket_http::{
    SupportTicketHttpTarget, support_ticket_http_router,
};
use erpx_platform_composition::support_ticket_read::SupportTicketReadService;
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
struct TestClock(Arc<review::account::fixture::MutableClock>);
impl Clock for TestClock {
    fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
        self.0.now()
    }
}

fn hdrs(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={token}"),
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

fn router(p: &review::Prepared) -> axum::Router {
    let clock = || Arc::new(TestClock(p.system.scenario.clock.clone()));
    let command = Arc::new(SupportTicketCommand {
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        company: CompanyId::new("company").unwrap(),
        catalogue: Arc::new(current_package_catalogue().unwrap()),
        clock: clock(),
    });
    let service = Arc::new(SupportTicketReadService {
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        company: CompanyId::new("company").unwrap(),
        catalogue: Arc::new(current_package_catalogue().unwrap()),
        clock: clock(),
    });
    support_ticket_http_router(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        vec![SupportTicketHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            command,
        }],
    )
    .unwrap()
    .merge(
        support_read_http_router(
            Arc::new(review::account::fixture::account::policy()),
            review::account::fixture::account::holding_registry(),
            Arc::new(FieldServiceReadScopeHeaders),
            vec![SupportReadHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                service,
            }],
        )
        .unwrap(),
    )
}

async fn seed(p: &review::Prepared) {
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_support_agent','Synthetic Support agent',false,1,'active'),('*','custom_support_manager','Synthetic Support manager',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_support_agent',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"commerce.read\",\"module.support.read\",\"module.assets.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),('*','custom_support_manager',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"support.manage\",\"commerce.read\",\"module.support.read\",\"module.assets.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('person-a','fixture-a','company','Synthetic Agent','TH','active',1,'synthetic-fixture',0,0),('person-b','fixture-b','company','Synthetic Manager','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('engagement-a','person-a','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0),('engagement-b','person-b','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a','person-a','active','local',1),('company','fixture-b','local:fixture-b','person-b','active','local',1) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    for (user, assignment, role) in [
        ("fixture-a", "support-fixture-a", "custom_support_agent"),
        ("fixture-b", "support-fixture-b", "custom_support_manager"),
    ] {
        let session: String =
            sqlx::query_scalar("SELECT session_id FROM active_work_contexts WHERE user_id=$1")
                .bind(user)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES($1,$2,$3,'[\"support\"]','company',$4,$5,3,'holding')")
            .bind(assignment)
            .bind(user)
            .bind(role)
            .bind(0_i64)
            .bind(9_007_199_254_740_991_i64)
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("UPDATE active_work_contexts SET assignment_id=$2,assignment_version=3,revision=7,expires_at=$3,updated_at=$4 WHERE session_id=$1")
            .bind(&session)
            .bind(assignment)
            .bind(expires)
            .bind(now)
            .execute(pool.raw())
            .await
            .unwrap();
    }
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company','support',1,'active',0,$1,1,'Synthetic reviewed support purchase','public synthetic evidence',$2) ON CONFLICT DO NOTHING")
        .bind(expires)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'support-origin-grant','company','support','fixture-a','synthetic-request',NULL,jsonb_build_object('companyId','company','packageId','support','packageVersion',1,'state','active','startsAt',0,'endsAt',$1,'version',1,'reason','Synthetic reviewed support purchase','evidence','public synthetic evidence'),$2")
        .bind(expires)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn revoke_create(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_support_agent',2,$1::jsonb,'[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
    )
    .bind(
        serde_json::to_string(&[
            "records.read",
            "support.read",
            "support.work",
            "module.support.read",
        ])
        .unwrap(),
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_support_agent'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE assignments SET version=4 WHERE id='support-fixture-a'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='support-fixture-a'",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn find<'a>(rows: &'a [serde_json::Value], id: &str) -> Option<&'a serde_json::Value> {
    rows.iter().find(|row| row["id"] == id)
}

#[tokio::test]
async fn support_live_ticket_round_trip_and_denied_roles() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose();
        let reviewer = p.reviewer_token.expose();
        let agent = |key: Option<&str>| hdrs(&maker, "support-fixture-a", "3", key);
        let manager = |key: Option<&str>| hdrs(&reviewer, "support-fixture-b", "3", key);
        let create_body =
            r#"{"kind":"general","title":"Printer offline","issue":"The front desk printer is offline."}"#
                .to_owned();
        let mut ch = agent(Some("support-live-create-1"));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            ch,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("ticket id").to_owned();
        assert_eq!(id, "ticket-support-live-create-1", "{created}");
        assert_eq!(created["data"]["status"], "triage", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let mut rh = agent(Some("support-live-create-1"));
        rh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            rh,
            Some(create_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], created["data"], "{replay}");

        let triage_body = serde_json::json!({
            "id": &id,
            "action": "triage",
            "expectedVersion": 1,
            "reason": "Assign the customer report",
            "ownerId": "fixture-a",
            "dueDate": "2026-11-10"
        })
        .to_string();
        let mut dh = agent(Some("support-live-denied-triage"));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_triage) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            dh,
            Some(triage_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{denied_triage}");
        assert_eq!(
            denied_triage["error"]["code"], "SUPPORT_MANAGE_REQUIRED",
            "{denied_triage}"
        );

        let mut th = manager(Some("support-live-triage-1"));
        th.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, triaged) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            th,
            Some(triage_body),
        )
        .await;
        assert_eq!(status, 200, "{triaged}");
        assert_eq!(triaged["data"]["id"], id, "{triaged}");
        assert_eq!(triaged["data"]["status"], "open", "{triaged}");
        assert_eq!(triaged["data"]["version"], 2, "{triaged}");

        let start_body = serde_json::json!({
            "id": &id,
            "action": "start",
            "expectedVersion": 2,
            "reason": "Start customer assistance"
        })
        .to_string();
        let mut mh = manager(Some("support-live-denied-start"));
        mh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_start) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            mh,
            Some(start_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{denied_start}");
        assert_eq!(
            denied_start["error"]["code"], "SUPPORT_OWNER_REQUIRED",
            "{denied_start}"
        );

        let mut sh = agent(Some("support-live-start-1"));
        sh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, started) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            sh,
            Some(start_body),
        )
        .await;
        assert_eq!(status, 200, "{started}");
        assert_eq!(started["data"]["status"], "in_progress", "{started}");
        assert_eq!(started["data"]["version"], 3, "{started}");

        let resolve_body = serde_json::json!({
            "id": &id,
            "action": "resolve",
            "expectedVersion": 3,
            "reason": "The printer is working again"
        })
        .to_string();
        let mut rsh = agent(Some("support-live-resolve-1"));
        rsh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, resolved) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            rsh,
            Some(resolve_body),
        )
        .await;
        assert_eq!(status, 200, "{resolved}");
        assert_eq!(resolved["data"]["status"], "resolved", "{resolved}");
        assert_eq!(resolved["data"]["version"], 4, "{resolved}");

        let confirm_body = serde_json::json!({
            "id": &id,
            "action": "confirm-general",
            "expectedVersion": 4,
            "reason": "The manager verified the fix"
        })
        .to_string();
        let mut dah = agent(Some("support-live-denied-confirm"));
        dah.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_confirm) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            dah,
            Some(confirm_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{denied_confirm}");
        assert_eq!(
            denied_confirm["error"]["code"], "SUPPORT_MANAGE_REQUIRED",
            "{denied_confirm}"
        );

        let mut cph = manager(Some("support-live-confirm-1"));
        cph.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, confirmed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            cph,
            Some(confirm_body),
        )
        .await;
        assert_eq!(status, 200, "{confirmed}");
        assert_eq!(confirmed["data"]["id"], id, "{confirmed}");
        assert_eq!(confirmed["data"]["status"], "closed", "{confirmed}");
        assert_eq!(confirmed["data"]["version"], 5, "{confirmed}");

        let stale_body = serde_json::json!({
            "id": &id,
            "action": "start",
            "expectedVersion": 4,
            "reason": "Stale start"
        })
        .to_string();
        let mut sth = agent(Some("support-live-stale-1"));
        sth.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, stale) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            sth,
            Some(stale_body),
        )
        .await;
        assert_eq!(status, 409, "{stale}");
        assert_eq!(stale["error"]["code"], "SUPPORT_STATE_CHANGED", "{stale}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/support?id={id}"),
            agent(None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["row"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["row"]["status"], "closed", "{detail}");
        assert_eq!(detail["data"]["row"]["version"], 5, "{detail}");
        let history = detail["data"]["history"].as_array().expect("history");
        assert_eq!(history.len(), 5, "{detail}");
        assert_eq!(history[0]["action"], "confirm-general", "{detail}");
        assert_eq!(history[1]["action"], "resolve", "{detail}");
        assert_eq!(history[2]["action"], "start", "{detail}");
        assert_eq!(history[3]["action"], "triage", "{detail}");
        assert_eq!(history[4]["action"], "create", "{detail}");

        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/support",
            agent(None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        let items = workspace["data"]["items"].as_array().expect("items");
        let row = find(items, &id).expect("ticket reread");
        assert_eq!(row["status"], "closed", "{row}");
        assert_eq!(row["version"], 5, "{row}");

        let db_row: (String, i64, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT status,version,confirmed_by,confirmation_reason FROM support_tickets WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            db_row,
            (
                "closed".to_owned(),
                5,
                Some("fixture-b".to_owned()),
                Some("The manager verified the fix".to_owned())
            )
        );
        let counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM support_ticket_events WHERE ticket_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('support-live-create-1','support-live-triage-1','support-live-start-1','support-live-resolve-1','support-live-confirm-1')),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id IN ('support-live-create-1','support-live-triage-1','support-live-start-1','support-live-resolve-1','support-live-confirm-1')),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ('support-live-create-1','support-live-triage-1','support-live-start-1','support-live-resolve-1','support-live-confirm-1'))",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (5, 5, 5, 5));
        let denied_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('support-live-denied-triage','support-live-denied-start','support-live-denied-confirm','support-live-stale-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denied_receipts, 0);

        revoke_create(&p).await;

        let denied_create =
            r#"{"kind":"general","title":"Denied printer","issue":"No create permission remains."}"#
                .to_owned();
        let mut dch = hdrs(&maker, "support-fixture-a", "4", Some("support-live-denied-create"));
        dch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_create_out) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/support",
            dch,
            Some(denied_create),
        )
        .await;
        assert_eq!(status, 403, "{denied_create_out}");

        let after: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM support_tickets WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='support-live-denied-create')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 0));

        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/support",
            hdrs(&maker, "support-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        let items = workspace["data"]["items"].as_array().expect("items");
        let row = find(items, &id).expect("ticket reread after denial");
        assert_eq!(row["status"], "closed", "{row}");
        assert_eq!(row["version"], 5, "{row}");
    })
    .await;
}

