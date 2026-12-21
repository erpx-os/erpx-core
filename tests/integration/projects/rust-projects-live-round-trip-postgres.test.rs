#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_composition::business_http::BusinessScopeSlugs;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::project_members::ProjectMemberBackend;
use erpx_platform_composition::project_read::ProjectReadBackend;
use erpx_platform_composition::projects::{
    ProjectsBackend, ProjectsConfiguration, ProjectsService,
};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use erpx_projects_server::public::project_actuals::today_utc;
use erpx_projects_server::public::project_actuals_http::{
    ProjectActualsHttpTarget, project_actuals_router,
};
use erpx_projects_server::public::project_members_http::{
    ProjectMemberHttpTarget, project_members_router,
};
use erpx_projects_server::public::project_read_http::{
    ProjectReadHttpTarget, projects_read_router,
};
use erpx_projects_server::public::project_save_http::{ProjectSaveHttpTarget, project_save_router};
use std::collections::BTreeSet;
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

fn hdrs_member(p: &review::Prepared) -> Vec<(String, String)> {
    vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", p.reviewer_token.expose()),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "finance-fixture-b".to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
        ),
    ]
}

fn hdrs_member_key(p: &review::Prepared, key: &str) -> Vec<(String, String)> {
    let mut headers = hdrs_member(p);
    headers.push(("idempotency-key".to_owned(), key.to_owned()));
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
    let service = Arc::new(ProjectsService::new(
        p.authorizer.clone(),
        ProjectsConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
        Arc::new(current_package_catalogue().unwrap()),
        p.system.holdings[0].clone(),
    ));
    let policy = Arc::new(review::account::fixture::account::policy());
    let scopes: Arc<dyn BusinessScopeSlugs> = Arc::new(FinanceJournalReadScopeHeaders);
    let backend = Arc::new(ProjectsBackend::new(
        policy.clone(),
        scopes.clone(),
        service,
    ));
    let actuals_backend = backend.clone();
    let read_backend = Arc::new(ProjectReadBackend::new(
        p.system.holdings[0].clone(),
        p.system.scenario.clock.clone(),
        HoldingId::new("h001").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
        PackageEnforcementMode::Enforced,
        policy.clone(),
        scopes.clone(),
        p.authorizer.clone(),
        CompanyId::new("company").unwrap(),
    ));
    let member_backend = Arc::new(
        ProjectMemberBackend::new(
            p.system.holdings[0].clone(),
            policy,
            scopes,
            p.authorizer.clone(),
            HoldingId::new("h001").unwrap(),
            Arc::new(BTreeSet::from([CompanyId::new("company").unwrap()])),
        )
        .with_purchase_gate(
            Arc::new(current_package_catalogue().unwrap()),
            PackageEnforcementMode::Enforced,
            p.system.scenario.clock.clone(),
        ),
    );
    project_save_router(vec![ProjectSaveHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
    .merge(
        projects_read_router(vec![ProjectReadHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: read_backend,
        }])
        .unwrap(),
    )
    .merge(
        project_members_router(vec![ProjectMemberHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: member_backend,
        }])
        .unwrap(),
    )
    .merge(
        project_actuals_router(vec![ProjectActualsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: actuals_backend,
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
        "UPDATE assignments SET modules_json='[\"finance\",\"projects\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"projects\"]' WHERE id='finance-fixture-b'",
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
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','projects',1,'active',$1,$2,1,'Live Projects round trip purchase','synthetic evidence',$1)",
    )
    .bind(now - 1000)
    .bind(now + 3_600_000)
    .execute(&mut *tx)
    .await
    .unwrap();
    let after = serde_json::json!({
        "companyId": "company",
        "packageId": "projects",
        "packageVersion": 1,
        "state": "active",
        "startsAt": now - 1000,
        "endsAt": now + 3_600_000,
        "version": 1,
        "reason": "Live Projects round trip purchase",
        "evidence": "synthetic evidence"
    });
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES('evt-projects-live','company','projects','fixture-a','test',NULL,$1,0)",
    )
    .bind(after)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
         VALUES('person-fixture-a','fixture-a','company','Fixture A','TH','active',1,'fixture-a',0,0),\
         ('person-fixture-b','fixture-b','company','Fixture B','TH','active',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) \
         VALUES('engagement-fixture-a','person-fixture-a','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,'Staff','THB',1,'fixture-a',0,0),\
         ('engagement-fixture-b','person-fixture-b','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,'Staff','THB',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_cost_package(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','projects-costs',1,'active',$1,$2,1,'Live Projects costs purchase','synthetic evidence',$1)",
    )
    .bind(now - 1000)
    .bind(now + 3_600_000)
    .execute(&mut *tx)
    .await
    .unwrap();
    let after = serde_json::json!({
        "companyId": "company",
        "packageId": "projects-costs",
        "packageVersion": 1,
        "state": "active",
        "startsAt": now - 1000,
        "endsAt": now + 3_600_000,
        "version": 1,
        "reason": "Live Projects costs purchase",
        "evidence": "synthetic evidence"
    });
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES('evt-projects-live-costs','company','projects-costs','fixture-a','test',NULL,$1,0)",
    )
    .bind(after)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn seed_expense_line(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at) VALUES('actuals-expense-account','company','chart','510','Project actuals expense','expense','THB',0,0);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES('actuals-expense-journal','company','chart','period','J-PROJECT-ACTUALS','2026-01-01','THB','posted','fixture-a','fixture-b',0,0,0);\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,ordinal) VALUES('actuals-expense-line','actuals-expense-journal','actuals-expense-account',10007,0,0),('actuals-cash-line','actuals-expense-journal','cash',0,10007,1)",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn json_headers(headers: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut headers = headers;
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    headers
}

#[tokio::test]
async fn projects_live_create_edit_read_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &["records.read", "records.write", "module.projects.read"],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let create_body = r#"{"title":"Live delivery","description":"Live round trip","memberUserIds":["fixture-b"],"expectedVersion":1}"#;
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-create-1"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("project id").to_owned();
        assert_eq!(id, "project-projects-live-create-1", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        assert_eq!(created["context"]["userId"], "fixture-a", "{created}");

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-create-1"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], created["data"], "{replayed}");

        let edit_body = r#"{"title":"Live delivery revised","description":"Live round trip","memberUserIds":["fixture-b"],"expectedVersion":1}"#;
        let (status, edited) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            json_headers(hdrs(&p, "4", Some("projects-live-edit-1"))),
            Some(edit_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{edited}");
        assert_eq!(edited["data"]["id"], id, "{edited}");
        assert_eq!(edited["data"]["version"], 2, "{edited}");

        let (status, read) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["data"]["id"], id, "{read}");
        assert_eq!(read["data"]["title"], "Live delivery revised", "{read}");
        assert_eq!(read["data"]["version"], 2, "{read}");
        assert_eq!(read["data"]["owner_user_id"], "fixture-a", "{read}");
        assert_eq!(read["data"]["company_id"], "company", "{read}");
        assert_eq!(read["is_owner"], true, "{read}");
        assert_eq!(read["can_write"], true, "{read}");
        assert_eq!(read["data"]["can_write"], true, "{read}");

        let (status, list) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/projects",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{list}");
        let listed: Vec<&str> = list["data"]
            .as_array()
            .expect("project list")
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(listed, vec![id.as_str()], "{list}");
        let listed_row = list["data"]
            .as_array()
            .expect("project list rows")
            .iter()
            .find(|row| row["id"] == id.as_str())
            .expect("listed project row");
        assert_eq!(listed_row["is_owner"], true, "{list}");
        assert_eq!(listed_row["can_write"], true, "{list}");

        let (status, milestones) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{milestones}");
        assert_eq!(milestones["is_owner"], true, "{milestones}");
        assert_eq!(milestones["can_write"], true, "{milestones}");

        let (status, members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/members"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{members}");
        assert_eq!(members["is_owner"], true, "{members}");
        assert_eq!(members["can_write"], true, "{members}");
        let member_rows: Vec<&str> = members["data"]
            .as_array()
            .expect("member rows")
            .iter()
            .filter_map(|row| row["user_id"].as_str())
            .collect();
        assert_eq!(member_rows, vec!["fixture-b"], "{members}");

        let (status, member_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{member_detail}");
        assert_eq!(member_detail["is_owner"], false, "{member_detail}");
        assert_eq!(member_detail["can_write"], false, "{member_detail}");
        assert_eq!(member_detail["data"]["can_write"], false, "{member_detail}");

        let (status, member_milestones) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{member_milestones}");
        assert_eq!(member_milestones["is_owner"], false, "{member_milestones}");
        assert_eq!(member_milestones["can_write"], false, "{member_milestones}");

        let (status, member_members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/members"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{member_members}");
        assert_eq!(member_members["is_owner"], false, "{member_members}");
        assert_eq!(member_members["can_write"], false, "{member_members}");

        let (status, replayed_edit) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            json_headers(hdrs(&p, "4", Some("projects-live-edit-1"))),
            Some(edit_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{replayed_edit}");
        assert_eq!(replayed_edit["data"]["id"], id, "{replayed_edit}");
        assert_eq!(replayed_edit["data"]["version"], 2, "{replayed_edit}");
        assert_eq!(replayed_edit["data"]["title"], "Live delivery revised", "{replayed_edit}");

        let member_edit_body = r#"{"title":"Member hijack","description":"Member must not edit","memberUserIds":["fixture-b"],"expectedVersion":2}"#;
        let (status, member_edit) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            json_headers(hdrs_member_key(&p, "projects-live-member-edit-denied")),
            Some(member_edit_body.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{member_edit}");
        assert_eq!(member_edit["error"]["code"], "PROJECT_OWNER_REQUIRED", "{member_edit}");

        let row: (String, String, i64, String) = sqlx::query_as(
            "SELECT title,owner_user_id,version::bigint,lifecycle_status FROM staff_projects WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "Live delivery revised".to_owned(),
                "fixture-a".to_owned(),
                2,
                "active".to_owned()
            )
        );
        let members: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_project_members WHERE project_id=$1 ORDER BY user_id",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(members, vec!["fixture-b".to_owned()]);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-create-1','projects-live-edit-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(receipts, 2);
        let member_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='projects-live-member-edit-denied'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(member_receipts, 0);

        grant(&p, 3, &["records.read", "module.projects.read"], 5).await;

        let (status, denied_create) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "5", Some("projects-live-denied-create"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{denied_create}");

        let denied_edit =
            r#"{"title":"Denied delivery","description":"Must not persist","memberUserIds":["fixture-b"],"expectedVersion":2}"#;
        let (status, denied_edit) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            json_headers(hdrs(&p, "5", Some("projects-live-denied-edit"))),
            Some(denied_edit.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{denied_edit}");

        let after: (i64, i64, String, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_projects WHERE company_id='company'),\
             (SELECT version::bigint FROM staff_projects WHERE id=$1),\
             (SELECT title FROM staff_projects WHERE id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-denied-create','projects-live-denied-edit'))",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 2, "Live delivery revised".to_owned(), 0));

        let (status, read) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["data"]["title"], "Live delivery revised", "{read}");
        assert_eq!(read["data"]["version"], 2, "{read}");
        assert_eq!(read["is_owner"], true, "{read}");
        assert_eq!(read["can_write"], false, "{read}");
        assert_eq!(read["data"]["can_write"], false, "{read}");

        let (status, reduced_milestones) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{reduced_milestones}");
        assert_eq!(reduced_milestones["is_owner"], true, "{reduced_milestones}");
        assert_eq!(reduced_milestones["can_write"], false, "{reduced_milestones}");

        let (status, reduced_members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/members"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{reduced_members}");
        assert_eq!(reduced_members["is_owner"], true, "{reduced_members}");
        assert_eq!(reduced_members["can_write"], false, "{reduced_members}");
        let reduced_member_rows: Vec<&str> = reduced_members["data"]
            .as_array()
            .expect("reduced member rows")
            .iter()
            .filter_map(|row| row["user_id"].as_str())
            .collect();
        assert_eq!(reduced_member_rows, vec!["fixture-b"], "{reduced_members}");
    })
    .await;
}

#[tokio::test]
async fn projects_zero_member_owner_members_envelope() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &["records.read", "records.write", "module.projects.read"],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let create_body = r#"{"title":"Zero member delivery","description":"No members","memberUserIds":[],"expectedVersion":1}"#;
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-zero-create-1"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("project id").to_owned();
        assert_eq!(id, "project-projects-live-zero-create-1", "{created}");

        let member_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_project_members WHERE project_id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(member_count, 0);

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["owner_user_id"], "fixture-a", "{detail}");
        assert_eq!(detail["is_owner"], true, "{detail}");
        assert_eq!(detail["can_write"], true, "{detail}");
        assert_eq!(detail["data"]["can_write"], true, "{detail}");

        let (status, milestones) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{milestones}");
        assert_eq!(milestones["is_owner"], true, "{milestones}");
        assert_eq!(milestones["can_write"], true, "{milestones}");

        let (status, members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/members"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{members}");
        assert_eq!(members["is_owner"], true, "{members}");
        assert_eq!(members["can_write"], true, "{members}");
        assert_eq!(members["data"], serde_json::json!([]), "{members}");

        let (status, member_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 404, "{member_detail}");

        let (status, member_members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/members"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 404, "{member_members}");

        let outsider_edit_body = r#"{"title":"Outsider hijack","description":"Outsider must not edit","memberUserIds":[],"expectedVersion":1}"#;
        let (status, outsider_edit) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            json_headers(hdrs_member_key(&p, "projects-live-outsider-edit-denied")),
            Some(outsider_edit_body.to_owned()),
        )
        .await;
        assert_eq!(status, 404, "{outsider_edit}");

        let outsider_row: (String, i64) = sqlx::query_as(
            "SELECT title,version::bigint FROM staff_projects WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(outsider_row, ("Zero member delivery".to_owned(), 1));
        let outsider_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='projects-live-outsider-edit-denied'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(outsider_receipts, 0);

        grant(&p, 3, &["records.read", "module.projects.read"], 5).await;

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["is_owner"], true, "{detail}");
        assert_eq!(detail["can_write"], false, "{detail}");
        assert_eq!(detail["data"]["can_write"], false, "{detail}");

        let (status, milestones) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{milestones}");
        assert_eq!(milestones["is_owner"], true, "{milestones}");
        assert_eq!(milestones["can_write"], false, "{milestones}");

        let (status, members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/members"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{members}");
        assert_eq!(members["is_owner"], true, "{members}");
        assert_eq!(members["can_write"], false, "{members}");
        assert_eq!(members["data"], serde_json::json!([]), "{members}");
    })
    .await;
}

#[tokio::test]
async fn projects_live_exact_actuals_round_trip_and_permission_denials() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "records.read",
                "records.write",
                "module.projects.read",
                "finance.read",
                "finance.write",
                "finance.approve",
                "module.finance.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        seed_cost_package(&p).await;
        seed_expense_line(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let work_date = today_utc(p.system.scenario.clock.now());

        let create_body = r#"{"title":"Actuals delivery","description":"Live actuals round trip","memberUserIds":["fixture-b"],"expectedVersion":1}"#;
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-actuals-create-1"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("project id").to_owned();
        assert_eq!(id, "project-projects-live-actuals-create-1", "{created}");

        let log_body = format!(r#"{{"workDate":"{work_date}","minutes":375}}"#);
        let (status, submitted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            json_headers(hdrs_member_key(&p, "projects-live-worklog-1")),
            Some(log_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{submitted}");
        let log_id = submitted["data"]["id"].as_str().expect("work log id").to_owned();
        assert_eq!(log_id, "project-time-projects-live-worklog-1", "{submitted}");
        assert_eq!(submitted["data"]["version"], 1, "{submitted}");
        assert_eq!(submitted["data"]["state"], "submitted", "{submitted}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            json_headers(hdrs_member_key(&p, "projects-live-worklog-1")),
            Some(log_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], submitted["data"], "{replayed}");

        let self_body = format!(r#"{{"workDate":"{work_date}","minutes":125}}"#);
        let (status, self_submitted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            json_headers(hdrs(&p, "4", Some("projects-live-worklog-self-1"))),
            Some(self_body),
        )
        .await;
        assert_eq!(status, 200, "{self_submitted}");
        let self_log_id = self_submitted["data"]["id"].as_str().expect("self work log id").to_owned();
        assert_eq!(self_log_id, "project-time-projects-live-worklog-self-1", "{self_submitted}");

        let approve_body = r#"{"action":"approve","expectedVersion":1,"reason":"Verified live delivery time."}"#;
        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs/{log_id}/decision"),
            json_headers(hdrs(&p, "4", Some("projects-live-worklog-approve-1"))),
            Some(approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["id"], log_id, "{approved}");
        assert_eq!(approved["data"]["version"], 2, "{approved}");
        assert_eq!(approved["data"]["state"], "approved", "{approved}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs/{log_id}/decision"),
            json_headers(hdrs(&p, "4", Some("projects-live-worklog-approve-1"))),
            Some(approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], approved["data"], "{replayed}");

        let (status, self_review) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs/{self_log_id}/decision"),
            json_headers(hdrs(&p, "4", Some("projects-live-worklog-self-review"))),
            Some(approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 409, "{self_review}");
        assert_eq!(self_review["error"]["code"], "SELF_REVIEW_FORBIDDEN", "{self_review}");

        let member_approve_body = r#"{"action":"approve","expectedVersion":2,"reason":"Member attempts owner review."}"#;
        let (status, member_decision) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs/{log_id}/decision"),
            json_headers(hdrs_member_key(&p, "projects-live-worklog-member-decide")),
            Some(member_approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{member_decision}");
        assert_eq!(member_decision["error"]["code"], "PROJECT_OWNER_REQUIRED", "{member_decision}");

        let (status, owner_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{owner_logs}");
        let owner_rows = owner_logs["data"].as_array().expect("owner work log rows");
        assert_eq!(owner_rows.len(), 2, "{owner_logs}");
        let member_row = owner_rows.iter().find(|row| row["id"] == log_id.as_str()).expect("member work log row");
        assert_eq!(member_row["user_id"], "fixture-b", "{owner_logs}");
        assert_eq!(member_row["work_date"], work_date.as_str(), "{owner_logs}");
        assert_eq!(member_row["minutes"], 375, "{owner_logs}");
        assert_eq!(member_row["state"], "approved", "{owner_logs}");
        assert_eq!(member_row["version"], 2, "{owner_logs}");
        assert_eq!(member_row["reviewed_by"], "fixture-a", "{owner_logs}");
        assert_eq!(member_row["is_actor"], false, "{owner_logs}");
        assert_eq!(member_row["can_review"], true, "{owner_logs}");
        let self_row = owner_rows.iter().find(|row| row["id"] == self_log_id.as_str()).expect("self work log row");
        assert_eq!(self_row["user_id"], "fixture-a", "{owner_logs}");
        assert_eq!(self_row["minutes"], 125, "{owner_logs}");
        assert_eq!(self_row["state"], "submitted", "{owner_logs}");
        assert_eq!(self_row["version"], 1, "{owner_logs}");
        assert_eq!(self_row["is_actor"], true, "{owner_logs}");
        assert_eq!(self_row["can_review"], false, "{owner_logs}");

        let (status, member_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{member_logs}");
        let member_rows = member_logs["data"].as_array().expect("member work log rows");
        assert_eq!(member_rows.len(), 1, "{member_logs}");
        assert_eq!(member_rows[0]["id"], log_id.as_str(), "{member_logs}");
        assert_eq!(member_rows[0]["minutes"], 375, "{member_logs}");
        assert_eq!(member_rows[0]["is_actor"], true, "{member_logs}");
        assert_eq!(member_rows[0]["can_review"], false, "{member_logs}");

        let cap_body = format!(
            r#"{{"projectId":"{id}","sourceLineId":"actuals-expense-line","amount":"100.08"}}"#
        );
        let (status, capped) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "4", Some("projects-live-cost-cap"))),
            Some(cap_body),
        )
        .await;
        assert_eq!(status, 422, "{capped}");
        assert_eq!(capped["error"]["code"], "PROJECT_COST_CAP_EXCEEDED", "{capped}");

        let cost_body = format!(
            r#"{{"projectId":"{id}","sourceLineId":"actuals-expense-line","amount":"25.01"}}"#
        );
        let (status, cost_created) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "4", Some("projects-live-cost-1"))),
            Some(cost_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{cost_created}");
        let allocation_id = cost_created["data"]["id"].as_str().expect("allocation id").to_owned();
        assert_eq!(allocation_id, "project-cost-projects-live-cost-1", "{cost_created}");
        assert_eq!(cost_created["data"]["version"], 1, "{cost_created}");
        assert_eq!(cost_created["data"]["state"], "draft", "{cost_created}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "4", Some("projects-live-cost-1"))),
            Some(cost_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], cost_created["data"], "{replayed}");

        let (status, sources) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-sources"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{sources}");
        let source_rows = sources["data"].as_array().expect("cost source rows");
        let source = source_rows
            .iter()
            .find(|row| row["source_line_id"] == "actuals-expense-line")
            .expect("expense cost source row");
        assert_eq!(source["debit_minor"], "10007", "{sources}");
        assert_eq!(source["remaining_minor"], "7506", "{sources}");
        assert_eq!(source["debit"], "100.07", "{sources}");
        assert_eq!(source["remaining"], "75.06", "{sources}");
        assert_eq!(source["currency"], "THB", "{sources}");
        assert_eq!(source["account_code"], "510", "{sources}");

        let cost_approve_body = r#"{"action":"approve","expectedVersion":1,"reason":"Verified posted expense allocation."}"#;
        let (status, cost_self_review) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations/{allocation_id}/decision"),
            json_headers(hdrs(&p, "4", Some("projects-live-cost-self-review"))),
            Some(cost_approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 409, "{cost_self_review}");
        assert_eq!(cost_self_review["error"]["code"], "SELF_REVIEW_FORBIDDEN", "{cost_self_review}");

        let (status, draft_costs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{draft_costs}");
        let draft_rows = draft_costs["data"].as_array().expect("draft cost rows");
        assert_eq!(draft_rows.len(), 1, "{draft_costs}");
        assert_eq!(draft_rows[0]["id"], allocation_id.as_str(), "{draft_costs}");
        assert_eq!(draft_rows[0]["journal_line_id"], "actuals-expense-line", "{draft_costs}");
        assert_eq!(draft_rows[0]["amount_minor"], "2501", "{draft_costs}");
        assert_eq!(draft_rows[0]["amount"], "25.01", "{draft_costs}");
        assert_eq!(draft_rows[0]["state"], "draft", "{draft_costs}");
        assert_eq!(draft_rows[0]["created_by"], "fixture-a", "{draft_costs}");
        assert_eq!(draft_rows[0]["is_creator"], true, "{draft_costs}");
        assert_eq!(draft_rows[0]["can_review"], false, "{draft_costs}");
        assert_eq!(draft_rows[0]["journal_status"], "posted", "{draft_costs}");
        assert_eq!(draft_rows[0]["currency"], "THB", "{draft_costs}");
        assert_eq!(draft_rows[0]["account_code"], "510", "{draft_costs}");

        let (status, cost_approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations/{allocation_id}/decision"),
            json_headers(hdrs_member_key(&p, "projects-live-cost-approve-1")),
            Some(cost_approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{cost_approved}");
        assert_eq!(cost_approved["data"]["id"], allocation_id, "{cost_approved}");
        assert_eq!(cost_approved["data"]["version"], 2, "{cost_approved}");
        assert_eq!(cost_approved["data"]["state"], "approved", "{cost_approved}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations/{allocation_id}/decision"),
            json_headers(hdrs_member_key(&p, "projects-live-cost-approve-1")),
            Some(cost_approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], cost_approved["data"], "{replayed}");

        let (status, member_costs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{member_costs}");
        let member_cost_rows = member_costs["data"].as_array().expect("member cost rows");
        assert_eq!(member_cost_rows.len(), 1, "{member_costs}");
        assert_eq!(member_cost_rows[0]["amount_minor"], "2501", "{member_costs}");
        assert_eq!(member_cost_rows[0]["amount"], "25.01", "{member_costs}");
        assert_eq!(member_cost_rows[0]["state"], "approved", "{member_costs}");
        assert_eq!(member_cost_rows[0]["approved_by"], "fixture-b", "{member_costs}");
        assert_eq!(member_cost_rows[0]["is_creator"], false, "{member_costs}");
        assert_eq!(member_cost_rows[0]["can_review"], true, "{member_costs}");

        let (status, member_sources) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-sources"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{member_sources}");
        let member_source_rows = member_sources["data"].as_array().expect("member cost source rows");
        let member_source = member_source_rows
            .iter()
            .find(|row| row["source_line_id"] == "actuals-expense-line")
            .expect("member expense cost source row");
        assert_eq!(member_source["debit_minor"], "10007", "{member_sources}");
        assert_eq!(member_source["currency"], "THB", "{member_sources}");

        let other_body = r#"{"title":"Unshared delivery","description":"No members","memberUserIds":[],"expectedVersion":1}"#;
        let (status, other_created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-actuals-other-1"))),
            Some(other_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{other_created}");
        let other_id = other_created["data"]["id"].as_str().expect("other project id").to_owned();
        assert_eq!(other_id, "project-projects-live-actuals-other-1", "{other_created}");

        let (status, member_other_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{other_id}/work-logs"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 404, "{member_other_logs}");

        let (status, member_other_costs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{other_id}/cost-allocations"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 404, "{member_other_costs}");

        let (status, owner_other_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{other_id}/work-logs"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{owner_other_logs}");
        assert_eq!(owner_other_logs["data"], serde_json::json!([]), "{owner_other_logs}");

        let stored_logs: Vec<(String, String, i64, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,minutes,state,version::bigint FROM staff_project_work_logs WHERE project_id=$1 ORDER BY id",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            stored_logs,
            vec![
                (log_id.clone(), "fixture-b".to_owned(), 375, "approved".to_owned(), 2),
                (self_log_id.clone(), "fixture-a".to_owned(), 125, "submitted".to_owned(), 1),
            ]
        );
        let stored_cost: (i64, String, i64, String, Option<String>) = sqlx::query_as(
            "SELECT amount_minor,state,version::bigint,created_by,approved_by FROM staff_project_cost_allocations WHERE id=$1",
        )
        .bind(&allocation_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored_cost,
            (2501, "approved".to_owned(), 2, "fixture-a".to_owned(), Some("fixture-b".to_owned()))
        );
        let stored_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-actuals-create-1','projects-live-worklog-1','projects-live-worklog-self-1','projects-live-worklog-approve-1','projects-live-cost-1','projects-live-cost-approve-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stored_receipts, 6);
        let denied_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-cost-cap','projects-live-worklog-self-review','projects-live-cost-self-review','projects-live-worklog-member-decide')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denied_receipts, 0);
        let log_events: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_project_work_log_events WHERE work_log_id=$1",
        )
        .bind(&log_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(log_events, 2);
        let cost_events: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_project_cost_allocation_events WHERE allocation_id=$1",
        )
        .bind(&allocation_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cost_events, 2);
        let project_version: i64 = sqlx::query_scalar(
            "SELECT version::bigint FROM staff_projects WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(project_version, 6);

        grant(
            &p,
            3,
            &["records.read", "module.projects.read", "finance.read", "module.finance.read"],
            5,
        )
        .await;

        let denied_log_body = format!(r#"{{"workDate":"{work_date}","minutes":60}}"#);
        let (status, denied_log) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            json_headers(hdrs(&p, "5", Some("projects-live-denied-worklog"))),
            Some(denied_log_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_log}");

        let denied_cost_body = format!(
            r#"{{"projectId":"{id}","sourceLineId":"actuals-expense-line","amount":"1.00"}}"#
        );
        let (status, denied_cost) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "5", Some("projects-live-denied-cost"))),
            Some(denied_cost_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_cost}");

        let denied_decision_body = r#"{"action":"approve","expectedVersion":2,"reason":"Denied without finance approval."}"#;
        let (status, denied_decision) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations/{allocation_id}/decision"),
            json_headers(hdrs(&p, "5", Some("projects-live-denied-cost-decision"))),
            Some(denied_decision_body.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{denied_decision}");

        let (status, reduced_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{reduced_logs}");
        assert_eq!(reduced_logs["data"].as_array().expect("reduced work log rows").len(), 2, "{reduced_logs}");

        let (status, reduced_costs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{reduced_costs}");
        let reduced_rows = reduced_costs["data"].as_array().expect("reduced cost rows");
        assert_eq!(reduced_rows.len(), 1, "{reduced_costs}");
        assert_eq!(reduced_rows[0]["amount_minor"], "2501", "{reduced_costs}");
        assert_eq!(reduced_rows[0]["state"], "approved", "{reduced_costs}");

        let (status, reduced_sources) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-sources"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{reduced_sources}");
        let reduced_source_rows = reduced_sources["data"].as_array().expect("reduced cost source rows");
        let reduced_source = reduced_source_rows
            .iter()
            .find(|row| row["source_line_id"] == "actuals-expense-line")
            .expect("reduced expense cost source row");
        assert_eq!(reduced_source["debit_minor"], "10007", "{reduced_sources}");

        let after_denied: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_work_logs WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_cost_allocations WHERE project_id=$1),\
             (SELECT version::bigint FROM staff_projects WHERE id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-denied-worklog','projects-live-denied-cost','projects-live-denied-cost-decision'))",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after_denied, (2, 1, 6, 0));

        grant(&p, 4, &["records.read", "records.write", "module.projects.read"], 6).await;

        let (status, finance_denied_costs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{finance_denied_costs}");
        assert_eq!(finance_denied_costs["error"]["code"], "FINANCE_PERMISSION_REQUIRED", "{finance_denied_costs}");

        let (status, finance_denied_sources) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-sources"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{finance_denied_sources}");

        let (status, final_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{final_logs}");
        assert_eq!(final_logs["data"].as_array().expect("final work log rows").len(), 2, "{final_logs}");

        let final_counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_work_logs WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_cost_allocations WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-denied-worklog','projects-live-denied-cost','projects-live-denied-cost-decision'))",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(final_counts, (2, 1, 0));
    })
    .await;
}
