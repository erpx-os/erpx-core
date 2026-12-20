#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commercial_server::public::purchases::{PackageEnforcementMode, current_package_catalogue};
use erpx_platform_composition::business_http::BusinessScopeSlugs;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::project_members::ProjectMemberBackend;
use erpx_platform_composition::project_read::ProjectReadBackend;
use erpx_platform_composition::projects::{ProjectsBackend, ProjectsConfiguration, ProjectsService};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use erpx_projects_server::public::project_members_http::{
    ProjectMemberHttpTarget, project_members_router,
};
use erpx_projects_server::public::project_read_http::{ProjectReadHttpTarget, projects_read_router};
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
    let backend = Arc::new(ProjectsBackend::new(policy.clone(), scopes.clone(), service));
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
