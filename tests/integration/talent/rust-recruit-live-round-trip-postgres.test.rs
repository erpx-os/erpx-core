#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::talent::{TalentBackend, TalentConfiguration, TalentService};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use erpx_talent_server::public::requisition_http::{
    TalentRequisitionHttpTarget, talent_requisition_http_router,
};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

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
        (
            "x-erpx-workspace-branch".to_owned(),
            "branch".to_owned(),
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
    let service = TalentService::new(
        p.authorizer.clone(),
        TalentConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(TalentBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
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
        "UPDATE assignments SET modules_json='[\"talent\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"talent\"]' WHERE id='finance-fixture-b'",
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
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn json_headers(headers: &mut Vec<(String, String)>) {
    headers.push((
        "content-type".to_owned(),
        "application/json".to_owned(),
    ));
}

#[tokio::test]
async fn recruit_live_requisition_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "records.read",
                "records.write",
                "records.review",
                "module.talent.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose();
        let reviewer = p.reviewer_token.expose();

        let create_body = serde_json::json!({
            "jobTitle": "Service specialist",
            "openings": 2,
            "targetStartDate": "2027-02-01",
            "description": "Serve customer cases and complete field handoffs."
        })
        .to_string();
        let mut ch = hdrs(&maker, "finance-fixture-a", "4", Some("recruit-live-create-1"));
        json_headers(&mut ch);
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/requisitions",
            ch,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("requisition id").to_owned();
        assert_eq!(id, "talent-req-recruit-live-create-1", "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        assert_eq!(created["context"]["userId"], "fixture-a", "{created}");
        assert_eq!(created["context"]["branchId"], "branch", "{created}");

        let mut rh = hdrs(&maker, "finance-fixture-a", "4", Some("recruit-live-create-1"));
        json_headers(&mut rh);
        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/requisitions",
            rh,
            Some(create_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], created["data"], "{replay}");

        let approve_body = serde_json::json!({
            "action": "approve",
            "expectedVersion": 1,
            "reason": "Headcount and scope reviewed"
        })
        .to_string();
        let mut sah = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-self-approve"),
        );
        json_headers(&mut sah);
        let (status, self_approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            sah,
            Some(approve_body.clone()),
        )
        .await;
        assert_eq!(status, 409, "{self_approved}");
        assert_eq!(self_approved["error"]["code"], "CONFLICT", "{self_approved}");

        let (status, draft) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{draft}");
        assert_eq!(draft["data"]["requisition"]["status"], "draft", "{draft}");
        assert_eq!(draft["data"]["requisition"]["version"], 1, "{draft}");
        assert_eq!(draft["data"]["events"].as_array().unwrap().len(), 1, "{draft}");

        let mut ah = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-approve-1"),
        );
        json_headers(&mut ah);
        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            ah,
            Some(approve_body),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["id"], id, "{approved}");
        assert_eq!(approved["data"]["status"], "approved", "{approved}");
        assert_eq!(approved["data"]["version"], 2, "{approved}");
        assert_eq!(approved["context"]["userId"], "fixture-b", "{approved}");

        let open_body = serde_json::json!({
            "action": "open",
            "expectedVersion": 2,
            "reason": "Approved role is ready for applications"
        })
        .to_string();
        let mut oh = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-open-1"),
        );
        json_headers(&mut oh);
        let (status, opened) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            oh,
            Some(open_body),
        )
        .await;
        assert_eq!(status, 200, "{opened}");
        assert_eq!(opened["data"]["status"], "open", "{opened}");
        assert_eq!(opened["data"]["version"], 3, "{opened}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        let requisition = &detail["data"]["requisition"];
        assert_eq!(requisition["id"], id, "{detail}");
        assert_eq!(requisition["status"], "open", "{detail}");
        assert_eq!(requisition["version"], 3, "{detail}");
        assert_eq!(requisition["branch_id"], "branch", "{detail}");
        assert_eq!(requisition["job_title"], "Service specialist", "{detail}");
        assert_eq!(requisition["openings"], 2, "{detail}");
        assert_eq!(requisition["created_by"], "fixture-a", "{detail}");
        assert_eq!(requisition["reviewed_by"], "fixture-b", "{detail}");
        assert_eq!(requisition["canClose"], true, "{detail}");
        let events = detail["data"]["events"].as_array().expect("events");
        assert_eq!(events.len(), 3, "{detail}");
        assert_eq!(events[0]["action"], "create", "{detail}");
        assert_eq!(events[1]["action"], "approve", "{detail}");
        assert_eq!(events[1]["actor_id"], "fixture-b", "{detail}");
        assert_eq!(events[2]["action"], "open", "{detail}");
        assert_eq!(events[2]["status"], "open", "{detail}");

        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/talent/requisitions",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        let rows = workspace["data"]["requisitions"].as_array().expect("requisitions");
        assert_eq!(rows.len(), 1, "{workspace}");
        assert_eq!(rows[0]["id"], id, "{workspace}");
        assert_eq!(rows[0]["status"], "open", "{workspace}");

        let row: (String, String, String, String, i64, String, Option<String>, i64) =
            sqlx::query_as(
                "SELECT company_id,branch_id,job_title,status,version,created_by,reviewed_by,openings \
                 FROM talent_requisitions WHERE id=$1",
            )
            .bind(&id)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            row,
            (
                "company".into(),
                "branch".into(),
                "Service specialist".into(),
                "open".into(),
                3,
                "fixture-a".into(),
                Some("fixture-b".into()),
                2,
            )
        );
        let event_rows: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT version,action,status FROM talent_requisition_events \
             WHERE requisition_id=$1 ORDER BY version",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            event_rows,
            vec![
                (1, "create".into(), "draft".into()),
                (2, "approve".into(), "approved".into()),
                (3, "open".into(), "open".into()),
            ]
        );

        grant(
            &p,
            3,
            &["records.read", "records.review", "module.talent.read"],
            5,
        )
        .await;

        let denied_create = serde_json::json!({
            "jobTitle": "Denied specialist",
            "openings": 1,
            "targetStartDate": "2027-03-01",
            "description": "This write must be rejected."
        })
        .to_string();
        let mut dh = hdrs(&maker, "finance-fixture-a", "5", Some("recruit-live-denied-create"));
        json_headers(&mut dh);
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/requisitions",
            dh,
            Some(denied_create),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let close_body = serde_json::json!({
            "action": "close",
            "expectedVersion": 3,
            "reason": "Denied close must not persist"
        })
        .to_string();
        let mut dch = hdrs(&maker, "finance-fixture-a", "5", Some("recruit-live-denied-close"));
        json_headers(&mut dch);
        let (status, denied_close) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            dch,
            Some(close_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_close}");

        let after: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM talent_requisitions WHERE company_id='company'),\
             (SELECT version::bigint FROM talent_requisitions WHERE id=$1),\
             (SELECT count(*)::bigint FROM talent_requisition_events WHERE requisition_id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 3, 3));
    })
    .await;
}



