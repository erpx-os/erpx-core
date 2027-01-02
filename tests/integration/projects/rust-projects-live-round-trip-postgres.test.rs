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
use erpx_platform_composition::project_task_creation::ProjectTaskCreationBackend;
use erpx_platform_composition::project_catchall_tasks::ProjectCatchallTasks;
use erpx_projects_server::public::project_catchall_backend::DelegatingProjectsCatchallBackend;
use erpx_projects_server::public::project_catchall_http::{
    ProjectsCatchallTarget, projects_catchall_router,
};
use erpx_projects_server::public::project_catchall_receipt::ReceiptVerifyingProjectsCatchallBackend;
use erpx_platform_composition::projects::{
    ProjectsBackend, ProjectsConfiguration, ProjectsService,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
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
use erpx_projects_server::public::project_commands_http::{
    ProjectCommandHttpTarget, project_milestone_commands_router,
};
use erpx_projects_server::public::project_save_http::{ProjectSaveHttpTarget, project_save_router};
use erpx_projects_server::public::project_task_creation_http::{
    ProjectTaskCreationHttpTarget, project_task_creation_router,
};
use erpx_identity_access_server::public::account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request};
use erpx_identity_access_server::public::command_metadata::project_command_iam;
use erpx_identity_access_server::public::effective_authority::{HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest, WorkPermissionRequirement};
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_people_payroll_server::public::native_r3_learning_worker_startup::PgWsPoolBackend;
use erpx_people_payroll_server::public::native_r3_project_worker_startup::{PgWorkerStartupStore, ProjectWorkerStartupEngine, SealedWorkAuthority, WorkerStartupActor, WorkerStartupAuthority, WorkerStartupAuthorityRequest, WorkerStartupEnginePort, WorkerStartupFuture, WorkerStartupPorts, WorkerStartupStorePort, WorkerStartupTarget, router_with_authority};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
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
    let creation_backend = Arc::new(ProjectTaskCreationBackend::new(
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
            backend: actuals_backend.clone(),
        }])
        .unwrap(),
    )
    .merge(
        project_milestone_commands_router(vec![ProjectCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: actuals_backend.clone(),
        }])
        .unwrap(),
    )
    .merge(
        project_task_creation_router(vec![ProjectTaskCreationHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: creation_backend,
        }])
        .unwrap(),
    )
}

fn catchall_router(p: &review::Prepared) -> axum::Router {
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
    let member_backend = Arc::new(ProjectMemberBackend::new(
        p.system.holdings[0].clone(),
        policy.clone(),
        scopes.clone(),
        p.authorizer.clone(),
        HoldingId::new("h001").unwrap(),
        Arc::new(BTreeSet::from([CompanyId::new("company").unwrap()])),
    ));
    let tasks = Arc::new(ProjectCatchallTasks::new(
        p.authorizer.clone(),
        policy,
        scopes,
        CompanyId::new("company").unwrap(),
        p.system.scenario.clock.clone(),
    ));
    projects_catchall_router(vec![ProjectsCatchallTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(ReceiptVerifyingProjectsCatchallBackend {
            inner: Arc::new(DelegatingProjectsCatchallBackend {
                read: read_backend,
                members: member_backend,
                save: backend.clone(),
                milestones: backend.clone(),
                actuals: backend,
                tasks,
            }),
        }),
    }])
    .unwrap()
}

async fn grant_ops(p: &review::Prepared, revision: i64, permissions: &[&str], version: i64) {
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
        "UPDATE assignments SET modules_json='[\"finance\",\"projects\",\"operations\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"projects\",\"operations\"]' WHERE id='finance-fixture-b'",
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
        assert_eq!(replayed_edit["data"], edited["data"], "{replayed_edit}");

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
async fn projects_cross_company_same_id_denied_and_unchanged() {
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
        let foreign_id = "project-projects-live-foreign-1";
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
             ('project-projects-live-foreign-1','other-company',NULL,NULL,'Foreign delivery','Foreign company project','fixture-a',1,0,0,'active');\
             INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES \
             ('project-projects-live-foreign-1','fixture-a','fixture-a',0);\
             INSERT INTO staff_project_milestones(id,company_id,project_id,title,description,due_at,owner_user_id,state,version,created_by,completed_at,created_at,updated_at,parent_milestone_id,ordinal_position) VALUES \
             ('milestone-projects-live-foreign-1','other-company','project-projects-live-foreign-1','Foreign milestone','Foreign company milestone',2000,'fixture-a','planned',1,'fixture-a',NULL,0,0,NULL,0)",
        )
        .execute(pool)
        .await
        .unwrap();

        let (status, foreign_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{foreign_id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_detail}");
        assert_eq!(foreign_detail["error"]["code"], "PROJECT_NOT_FOUND", "{foreign_detail}");

        let (status, foreign_milestones) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{foreign_id}/milestones"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_milestones}");
        assert_eq!(foreign_milestones["error"]["code"], "PROJECT_NOT_FOUND", "{foreign_milestones}");

        let (status, foreign_members) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{foreign_id}/members"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_members}");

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
        assert!(!listed.contains(&foreign_id), "{list}");

        let foreign_edit_body = r#"{"title":"Foreign hijack","description":"Foreign company must not edit","memberUserIds":["fixture-b"],"expectedVersion":1}"#;
        let (status, foreign_edit) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{foreign_id}"),
            json_headers(hdrs(&p, "4", Some("projects-live-foreign-edit-denied"))),
            Some(foreign_edit_body.to_owned()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_edit}");
        assert_eq!(foreign_edit["error"]["code"], "PROJECT_NOT_FOUND", "{foreign_edit}");

        let foreign_row: (String, String, String, i64) = sqlx::query_as(
            "SELECT company_id,title,owner_user_id,version::bigint FROM staff_projects WHERE id=$1",
        )
        .bind(foreign_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            foreign_row,
            (
                "other-company".to_owned(),
                "Foreign delivery".to_owned(),
                "fixture-a".to_owned(),
                1
            )
        );
        let foreign_members_stored: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_project_members WHERE project_id=$1 ORDER BY user_id",
        )
        .bind(foreign_id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(foreign_members_stored, vec!["fixture-a".to_owned()]);
        let foreign_milestones_stored: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_project_milestones WHERE project_id=$1",
        )
        .bind(foreign_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_milestones_stored, 1);
        let company_rows: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_projects WHERE company_id='company'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(company_rows, 0);
        let denied_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='projects-live-foreign-edit-denied'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denied_receipts, 0);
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

#[tokio::test]
async fn projects_live_oracle_125_approved_7501_actuals_no_partial_write() {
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
        let pool = p.system.holdings[0].raw();
        sqlx::raw_sql(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at) VALUES('oracle-expense-account','company','chart','510','Project oracle expense','expense','THB',0,0);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES('oracle-expense-journal','company','chart','period','J-PROJECT-ORACLE','2026-01-01','THB','posted','fixture-a','fixture-b',0,0,0);\
             INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,ordinal) VALUES('oracle-expense-line','oracle-expense-journal','oracle-expense-account',7501,0,0),('oracle-cash-line','oracle-expense-journal','cash',0,7501,1)",
        )
        .execute(pool)
        .await
        .unwrap();
        let addr = serve(router(&p)).await;
        let work_date = today_utc(p.system.scenario.clock.now());

        let create_body = r#"{"title":"Oracle delivery","description":"Catalogue oracle actuals round trip","memberUserIds":["fixture-b"],"expectedVersion":1}"#;
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-oracle-create-1"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("project id").to_owned();
        assert_eq!(id, "project-projects-live-oracle-create-1", "{created}");

        let log_body = format!(r#"{{"workDate":"{work_date}","minutes":125}}"#);
        let (status, submitted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            json_headers(hdrs_member_key(&p, "projects-live-oracle-worklog-1")),
            Some(log_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{submitted}");
        let log_id = submitted["data"]["id"].as_str().expect("work log id").to_owned();
        assert_eq!(log_id, "project-time-projects-live-oracle-worklog-1", "{submitted}");
        assert_eq!(submitted["data"]["version"], 1, "{submitted}");
        assert_eq!(submitted["data"]["state"], "submitted", "{submitted}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            json_headers(hdrs_member_key(&p, "projects-live-oracle-worklog-1")),
            Some(log_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], submitted["data"], "{replayed}");

        let approve_body = r#"{"action":"approve","expectedVersion":1,"reason":"Verified catalogue oracle minutes."}"#;
        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs/{log_id}/decision"),
            json_headers(hdrs(&p, "4", Some("projects-live-oracle-worklog-approve-1"))),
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
            json_headers(hdrs(&p, "4", Some("projects-live-oracle-worklog-approve-1"))),
            Some(approve_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], approved["data"], "{replayed}");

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
        assert_eq!(owner_rows.len(), 1, "{owner_logs}");
        assert_eq!(owner_rows[0]["id"], log_id.as_str(), "{owner_logs}");
        assert_eq!(owner_rows[0]["user_id"], "fixture-b", "{owner_logs}");
        assert_eq!(owner_rows[0]["minutes"], 125, "{owner_logs}");
        assert_eq!(owner_rows[0]["state"], "approved", "{owner_logs}");
        assert_eq!(owner_rows[0]["version"], 2, "{owner_logs}");
        assert_eq!(owner_rows[0]["reviewed_by"], "fixture-a", "{owner_logs}");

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
        assert_eq!(member_rows[0]["minutes"], 125, "{member_logs}");
        assert_eq!(member_rows[0]["state"], "approved", "{member_logs}");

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
            .find(|row| row["source_line_id"] == "oracle-expense-line")
            .expect("oracle expense cost source row");
        assert_eq!(source["debit_minor"], "7501", "{sources}");
        assert_eq!(source["remaining_minor"], "7501", "{sources}");
        assert_eq!(source["debit"], "75.01", "{sources}");
        assert_eq!(source["remaining"], "75.01", "{sources}");
        assert_eq!(source["currency"], "THB", "{sources}");
        assert_eq!(source["account_code"], "510", "{sources}");

        let before_cap: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_work_logs WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_cost_allocations WHERE project_id=$1),\
             (SELECT version::bigint FROM staff_projects WHERE id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        let cap_body = format!(
            r#"{{"projectId":"{id}","sourceLineId":"oracle-expense-line","amount":"75.02"}}"#
        );
        let (status, capped) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "4", Some("projects-live-oracle-cost-cap"))),
            Some(cap_body),
        )
        .await;
        assert_eq!(status, 422, "{capped}");
        assert_eq!(capped["error"]["code"], "PROJECT_COST_CAP_EXCEEDED", "{capped}");
        let after_cap: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_work_logs WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_cost_allocations WHERE project_id=$1),\
             (SELECT version::bigint FROM staff_projects WHERE id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(before_cap, after_cap);
        let cap_side: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id='projects-live-oracle-cost-cap'),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id='projects-live-oracle-cost-cap'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='projects-live-oracle-cost-cap')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(cap_side, (0, 0, 0), "{cap_side:?}");

        let cost_body = format!(
            r#"{{"projectId":"{id}","sourceLineId":"oracle-expense-line","amount":"75.01"}}"#
        );
        let (status, cost_created) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "4", Some("projects-live-oracle-cost-1"))),
            Some(cost_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{cost_created}");
        let allocation_id = cost_created["data"]["id"].as_str().expect("allocation id").to_owned();
        assert_eq!(allocation_id, "project-cost-projects-live-oracle-cost-1", "{cost_created}");
        assert_eq!(cost_created["data"]["version"], 1, "{cost_created}");
        assert_eq!(cost_created["data"]["state"], "draft", "{cost_created}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "4", Some("projects-live-oracle-cost-1"))),
            Some(cost_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], cost_created["data"], "{replayed}");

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
        assert_eq!(draft_rows[0]["journal_line_id"], "oracle-expense-line", "{draft_costs}");
        assert_eq!(draft_rows[0]["amount_minor"], "7501", "{draft_costs}");
        assert_eq!(draft_rows[0]["amount"], "75.01", "{draft_costs}");
        assert_eq!(draft_rows[0]["state"], "draft", "{draft_costs}");
        assert_eq!(draft_rows[0]["created_by"], "fixture-a", "{draft_costs}");
        assert_eq!(draft_rows[0]["journal_status"], "posted", "{draft_costs}");
        assert_eq!(draft_rows[0]["currency"], "THB", "{draft_costs}");
        assert_eq!(draft_rows[0]["account_code"], "510", "{draft_costs}");

        let cost_approve_body = r#"{"action":"approve","expectedVersion":1,"reason":"Verified catalogue oracle expense allocation."}"#;
        let (status, cost_approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations/{allocation_id}/decision"),
            json_headers(hdrs_member_key(&p, "projects-live-oracle-cost-approve-1")),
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
            json_headers(hdrs_member_key(&p, "projects-live-oracle-cost-approve-1")),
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
        assert_eq!(member_cost_rows[0]["amount_minor"], "7501", "{member_costs}");
        assert_eq!(member_cost_rows[0]["amount"], "75.01", "{member_costs}");
        assert_eq!(member_cost_rows[0]["state"], "approved", "{member_costs}");
        assert_eq!(member_cost_rows[0]["approved_by"], "fixture-b", "{member_costs}");

        let stored_log: (String, i64, String, i64) = sqlx::query_as(
            "SELECT user_id,minutes,state,version::bigint FROM staff_project_work_logs WHERE id=$1",
        )
        .bind(&log_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored_log,
            ("fixture-b".to_owned(), 125, "approved".to_owned(), 2)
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
            (7501, "approved".to_owned(), 2, "fixture-a".to_owned(), Some("fixture-b".to_owned()))
        );
        let oracle_debit: i64 = sqlx::query_scalar(
            "SELECT debit_minor FROM finance_journal_lines WHERE id='oracle-expense-line'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(oracle_debit, 7501);
        let stored_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-oracle-create-1','projects-live-oracle-worklog-1','projects-live-oracle-worklog-approve-1','projects-live-oracle-cost-1','projects-live-oracle-cost-approve-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stored_receipts, 5);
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

        let before_denied: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_work_logs WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_cost_allocations WHERE project_id=$1),\
             (SELECT version::bigint FROM staff_projects WHERE id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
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
            json_headers(hdrs(&p, "5", Some("projects-live-oracle-denied-worklog"))),
            Some(denied_log_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_log}");
        let denied_cost_body = format!(
            r#"{{"projectId":"{id}","sourceLineId":"oracle-expense-line","amount":"1.00"}}"#
        );
        let (status, denied_cost) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            json_headers(hdrs(&p, "5", Some("projects-live-oracle-denied-cost"))),
            Some(denied_cost_body),
        )
        .await;
        assert_eq!(status, 403, "{denied_cost}");
        let after_denied: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_work_logs WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_cost_allocations WHERE project_id=$1),\
             (SELECT version::bigint FROM staff_projects WHERE id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(before_denied, after_denied);
        let denied_side: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-oracle-denied-worklog','projects-live-oracle-denied-cost')),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id IN ('projects-live-oracle-denied-worklog','projects-live-oracle-denied-cost')),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ('projects-live-oracle-denied-worklog','projects-live-oracle-denied-cost'))",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denied_side, (0, 0, 0), "{denied_side:?}");

        let (status, final_logs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/work-logs"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{final_logs}");
        let final_log_rows = final_logs["data"].as_array().expect("final work log rows");
        assert_eq!(final_log_rows.len(), 1, "{final_logs}");
        assert_eq!(final_log_rows[0]["minutes"], 125, "{final_logs}");
        assert_eq!(final_log_rows[0]["state"], "approved", "{final_logs}");

        let (status, final_costs) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/cost-allocations"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{final_costs}");
        let final_cost_rows = final_costs["data"].as_array().expect("final cost rows");
        assert_eq!(final_cost_rows.len(), 1, "{final_costs}");
        assert_eq!(final_cost_rows[0]["amount_minor"], "7501", "{final_costs}");
        assert_eq!(final_cost_rows[0]["state"], "approved", "{final_costs}");
    })
    .await;
}

#[tokio::test]
async fn projects_live_milestone_create_persists_under_project_and_re_reads() {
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

        let create_body = r#"{"title":"Milestone delivery","description":"Standalone milestone create","memberUserIds":["fixture-b"],"expectedVersion":1}"#;
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-milestone-project-1"))),
            Some(create_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("project id").to_owned();
        assert_eq!(id, "project-projects-live-milestone-project-1", "{created}");

        let milestone_body = r#"{"title":"Live milestone delivery","description":"Standalone milestone create","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b"}"#;
        let (status, milestone) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-milestone-1"))),
            Some(milestone_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{milestone}");
        assert_eq!(milestone["data"]["id"], "milestone-projects-live-milestone-1", "{milestone}");
        assert_eq!(milestone["data"]["version"], 1, "{milestone}");
        assert_eq!(milestone["context"]["userId"], "fixture-a", "{milestone}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-milestone-1"))),
            Some(milestone_body.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"], milestone["data"], "{replayed}");

        let (status, listed) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{listed}");
        let rows = listed["data"].as_array().expect("milestone rows");
        assert_eq!(rows.len(), 1, "{listed}");
        assert_eq!(rows[0]["id"], "milestone-projects-live-milestone-1", "{listed}");
        assert_eq!(rows[0]["project_id"], id.as_str(), "{listed}");
        assert_eq!(rows[0]["title"], "Live milestone delivery", "{listed}");
        assert_eq!(rows[0]["owner_user_id"], "fixture-b", "{listed}");
        assert_eq!(rows[0]["state"], "planned", "{listed}");
        assert_eq!(rows[0]["version"], 1, "{listed}");

        let stored: (String, String, String, String, i64) = sqlx::query_as(
            "SELECT company_id,project_id,title,state,version::bigint FROM staff_project_milestones WHERE id='milestone-projects-live-milestone-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "company".to_owned(),
                id.clone(),
                "Live milestone delivery".to_owned(),
                "planned".to_owned(),
                1,
            )
        );
        let receipts: (String, String) = sqlx::query_as(
            "SELECT operation,record_id FROM command_receipts WHERE command_id='projects-live-milestone-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            receipts,
            (
                "project.milestone.create".to_owned(),
                "milestone-projects-live-milestone-1".to_owned(),
            )
        );

        let (status, member_milestone) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{id}/milestones"),
            json_headers(hdrs_member_key(&p, "projects-live-milestone-member-denied")),
            Some(milestone_body.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{member_milestone}");
        assert_eq!(member_milestone["error"]["code"], "PROJECT_OWNER_REQUIRED", "{member_milestone}");
        let counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_milestones WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='projects-live-milestone-member-denied')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (1, 0));

        let foreign_id = "project-projects-live-milestone-foreign-1";
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
             ('project-projects-live-milestone-foreign-1','other-company',NULL,NULL,'Foreign delivery','Foreign company project','fixture-a',1,0,0,'active')",
        )
        .execute(pool)
        .await
        .unwrap();
        let (status, foreign_milestone) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{foreign_id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-milestone-foreign-denied"))),
            Some(milestone_body.to_owned()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_milestone}");
        assert_eq!(foreign_milestone["error"]["code"], "PROJECT_NOT_FOUND", "{foreign_milestone}");
        let foreign_counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_milestones WHERE project_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='projects-live-milestone-foreign-denied')",
        )
        .bind(foreign_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_counts, (0, 0));
    })
    .await;
}

struct WorkerSettingsBackend {
    policy: Arc<AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    company: CompanyId,
}

#[derive(Clone, Copy)]
struct WorkerSettingsSources;

impl HoldingWorkSourcePreparation for WorkerSettingsSources {
    fn prepare<'c>(
        &'c self,
        _: &'c mut sqlx::PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn worker_settings_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PROJECT_WORKER_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn worker_settings_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_WORKER_STARTUP_UNAVAILABLE",
        "The native People Payroll worker-startup service is unavailable.",
    )
}

fn worker_settings_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => worker_settings_unavailable(),
    }
}

impl WorkerStartupAuthority for WorkerSettingsBackend {
    fn authorize<'a>(
        &'a self,
        request: &'a WorkerStartupAuthorityRequest,
    ) -> WorkerStartupFuture<'a, WorkerStartupActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, &request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) = FinanceJournalReadScopeHeaders.slugs(&request.headers)?;
            let captured = CapturedHoldingMutation::capture(&request.headers, branch, department);
            let holding_id = self.holding_id.clone();
            let company = self.company.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    &request.host,
                    inbound.into_proof(),
                    move || captured.resolve_rendered_read(),
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: Some("people_payroll".to_owned()),
                        destination: "people/project-worker-startup".to_owned(),
                        api: true,
                    },
                    WorkerSettingsSources,
                    move |_connection, current| {
                        let holding_id = holding_id.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding_id {
                                return Err(PgTransactionError::Business(worker_settings_scope()));
                            }
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            if workspace.company_id != company {
                                return Err(PgTransactionError::Business(worker_settings_scope()));
                            }
                            let assignment = selected.assignment();
                            let iam = project_command_iam(&current)
                                .map_err(PgTransactionError::Business)?;
                            let iam = serde_json::to_value(iam).map_err(|_| {
                                PgTransactionError::Business(worker_settings_unavailable())
                            })?;
                            Ok(WorkerStartupActor {
                                company_id: workspace.company_id.as_str().to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                                role: assignment.role.clone(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                authority: Some(SealedWorkAuthority {
                                    session_id: current.session_id().as_str().to_owned(),
                                    revision: selected.revision(),
                                    assignment_version: assignment.version,
                                }),
                                iam,
                                assignment_scope_kind: assignment.scope_kind.as_str().to_owned(),
                                assignment_scope_node_id: assignment
                                    .scope_node_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                            })
                        })
                    },
                )
                .await
                .map_err(worker_settings_business)
        })
    }
}

fn worker_settings_router(p: &review::Prepared) -> axum::Router {
    let pool = p.system.holdings[0].clone();
    let backend = Arc::new(PgWsPoolBackend::new(
        pool.clone(),
        p.system.control.clone(),
        current_package_catalogue().unwrap(),
        "h001",
    ));
    let writes: Arc<dyn WorkerStartupStorePort> =
        Arc::new(PgWorkerStartupStore::new(pool.clone()));
    let engine: Arc<dyn WorkerStartupEnginePort> =
        Arc::new(ProjectWorkerStartupEngine::new(backend, writes));
    let authority: Arc<dyn WorkerStartupAuthority> = Arc::new(WorkerSettingsBackend {
        policy: Arc::new(review::account::fixture::account::policy()),
        authorizer: p.authorizer.clone(),
        holding_id: HoldingId::new("h001").unwrap(),
        company: CompanyId::new("company").unwrap(),
    });
    router_with_authority(vec![(
        WorkerStartupTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        },
        WorkerStartupPorts::with_pg(pool, engine),
        authority,
    )])
    .unwrap()
}

async fn grant_worker_admin(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let permissions = [
        "people.manage",
        "organization.manage",
        "records.read",
        "module.projects.read",
        "module.people_payroll.read",
    ];
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)",
    )
    .bind(serde_json::to_string(&permissions).unwrap())
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"projects\",\"people_payroll\"]',version=5,valid_from=0 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=5 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let before: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id='projects'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE company_package_grants SET starts_at=0 WHERE company_id='company' AND package_id='projects'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'evt-projects-live-worker-start',company_id,package_id,'fixture-a','test',$1,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id='projects'",
    )
    .bind(before)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn grant_worker_ordinary(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_projects_worker','Current projects worker',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_projects_worker',1,'[\"records.read\",\"module.projects.read\",\"module.people_payroll.read\"]','[]','[\"holding\",\"branch\"]','fixture',0);\
         UPDATE assignments SET role='custom_projects_worker',modules_json='[\"finance\",\"projects\",\"people_payroll\"]',valid_from=0 WHERE id='finance-fixture-b'",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn projects_live_worker_settings_admin_vs_ordinary_get_authority() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        grant_worker_admin(&p).await;
        grant_worker_ordinary(&p).await;
        let pool = p.system.holdings[0].raw();
        let snapshot = "SELECT (SELECT count(*)::bigint FROM hr_people),(SELECT count(*)::bigint FROM hr_engagements),(SELECT count(*)::bigint FROM command_receipts),(SELECT count(*)::bigint FROM staff_projects)";
        let before: (i64, i64, i64, i64) = sqlx::query_as(snapshot)
            .fetch_one(pool)
            .await
            .unwrap();
        let addr = serve(worker_settings_router(&p)).await;
        let base = "/api/v1/holdings/acme/people/project-worker-startup";

        let (status, admin_view) = call(addr, "GET", base, hdrs(&p, "5", None), None).await;
        assert_eq!(status, 200, "{admin_view}");
        assert_eq!(admin_view["data"]["companyId"], "company", "{admin_view}");
        assert_eq!(admin_view["data"]["available"], true, "{admin_view}");
        assert_eq!(admin_view["data"]["readiness"], "selection-required", "{admin_view}");
        assert_eq!(admin_view["data"]["account"], serde_json::Value::Null, "{admin_view}");
        assert_eq!(admin_view["data"]["person"], serde_json::Value::Null, "{admin_view}");
        assert_eq!(admin_view["data"]["engagement"], serde_json::Value::Null, "{admin_view}");
        assert_eq!(admin_view["data"]["contextKey"], serde_json::Value::Null, "{admin_view}");
        assert_eq!(admin_view["data"]["canPrepare"], false, "{admin_view}");

        let (status, admin_detail) = call(
            addr,
            "GET",
            &format!("{base}?accountId=fixture-a"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{admin_detail}");
        assert_eq!(admin_detail["data"]["available"], true, "{admin_detail}");
        assert_eq!(admin_detail["data"]["account"]["id"], "fixture-a", "{admin_detail}");
        assert_eq!(admin_detail["data"]["person"]["id"], "person-fixture-a", "{admin_detail}");
        assert_eq!(
            admin_detail["data"]["engagement"]["id"],
            "engagement-fixture-a",
            "{admin_detail}"
        );
        assert_eq!(admin_detail["data"]["readiness"], "ready", "{admin_detail}");

        let (status, admin_accounts) = call(
            addr,
            "GET",
            &format!("{base}/accounts"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{admin_accounts}");
        assert_eq!(admin_accounts["data"]["companyId"], "company", "{admin_accounts}");
        let account_ids: Vec<&str> = admin_accounts["data"]["accounts"]
            .as_array()
            .expect("accounts array")
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert!(account_ids.contains(&"fixture-a"), "{admin_accounts}");
        assert!(account_ids.contains(&"fixture-b"), "{admin_accounts}");

        let (status, ordinary_view) = call(addr, "GET", base, hdrs_member(&p), None).await;
        assert_eq!(status, 200, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["companyId"], "company", "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["available"], false, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["readiness"], "authority-required", "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["account"], serde_json::Value::Null, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["person"], serde_json::Value::Null, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["engagement"], serde_json::Value::Null, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["placement"], serde_json::Value::Null, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["contextKey"], serde_json::Value::Null, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["branches"], serde_json::json!([]), "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["departments"], serde_json::json!([]), "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["levels"], serde_json::json!([]), "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["positions"], serde_json::json!([]), "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["managers"], serde_json::json!([]), "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["canPrepare"], false, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["canLink"], false, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["canPreviewPlacement"], false, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["canSubmitPlacement"], false, "{ordinary_view}");
        assert_eq!(ordinary_view["data"]["canCancelPlacement"], false, "{ordinary_view}");

        let (status, ordinary_detail) = call(
            addr,
            "GET",
            &format!("{base}?accountId=fixture-a"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 200, "{ordinary_detail}");
        assert_eq!(ordinary_detail["data"]["available"], false, "{ordinary_detail}");
        assert_eq!(ordinary_detail["data"]["readiness"], "authority-required", "{ordinary_detail}");
        assert_eq!(ordinary_detail["data"]["account"], serde_json::Value::Null, "{ordinary_detail}");
        assert_eq!(ordinary_detail["data"]["person"], serde_json::Value::Null, "{ordinary_detail}");
        assert_eq!(ordinary_detail["data"]["engagement"], serde_json::Value::Null, "{ordinary_detail}");

        let (status, ordinary_accounts) = call(
            addr,
            "GET",
            &format!("{base}/accounts"),
            hdrs_member(&p),
            None,
        )
        .await;
        assert_eq!(status, 403, "{ordinary_accounts}");
        assert_eq!(ordinary_accounts["error"]["code"], "COMPANY_HR_REQUIRED", "{ordinary_accounts}");

        for ordinary in [&ordinary_view, &ordinary_detail, &ordinary_accounts] {
            let wire = serde_json::to_string(ordinary).unwrap();
            assert!(!wire.contains("person-fixture-a"), "{wire}");
            assert!(!wire.contains("engagement-fixture-a"), "{wire}");
            assert!(!wire.contains("a@example.test"), "{wire}");
            assert!(!wire.contains("Fixture A"), "{wire}");
        }

        let after: (i64, i64, i64, i64) = sqlx::query_as(snapshot)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(after, before);
    })
    .await;
}

#[tokio::test]
async fn projects_live_close_parent_open_child_and_parent_cycle_no_partial_write() {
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

        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-guard-project-1"))),
            Some(
                r#"{"title":"Guarded delivery","description":"Guard leg project","memberUserIds":["fixture-b"],"expectedVersion":1}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let project_id = created["data"]["id"].as_str().expect("project id").to_owned();

        let (status, parent) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-guard-parent-1"))),
            Some(
                r#"{"title":"Guard parent","description":"Parent package","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b"}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{parent}");
        let parent_id = parent["data"]["id"].as_str().expect("parent id").to_owned();

        let child_body = format!(
            r#"{{"title":"Guard child","description":"Child package","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b","parentMilestoneId":"{parent_id}"}}"#
        );
        let (status, child) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-guard-child-1"))),
            Some(child_body),
        )
        .await;
        assert_eq!(status, 200, "{child}");
        let child_id = child["data"]["id"].as_str().expect("child id").to_owned();

        let before: (String, i64, Option<String>, String) = sqlx::query_as(
            "SELECT state,version::bigint,parent_milestone_id,title FROM staff_project_milestones WHERE id=$1",
        )
        .bind(&parent_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let project_version: i64 =
            sqlx::query_scalar("SELECT version::bigint FROM staff_projects WHERE id=$1")
                .bind(&project_id)
                .fetch_one(pool)
                .await
                .unwrap();

        let (status, denied) = call(
            addr,
            "POST",
            &format!(
                "/api/v1/holdings/acme/projects/{project_id}/milestones/{parent_id}/transition"
            ),
            json_headers(hdrs(&p, "4", Some("projects-live-guard-close-denied"))),
            Some(
                r#"{"action":"complete","expectedVersion":1,"reason":"Owner reviewed the blocked package before closing it."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{denied}");
        assert_eq!(
            denied["error"]["code"], "PROJECT_PACKAGE_CHILDREN_INCOMPLETE",
            "{denied}"
        );

        let cycle_body = format!(
            r#"{{"title":"Guard parent","description":"Parent package","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b","parentMilestoneId":"{child_id}","expectedVersion":1}}"#
        );
        let (status, cycle) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones/{parent_id}"),
            json_headers(hdrs(&p, "4", Some("projects-live-guard-cycle-denied"))),
            Some(cycle_body),
        )
        .await;
        assert_eq!(status, 409, "{cycle}");
        assert_eq!(
            cycle["error"]["code"], "PROJECT_PACKAGE_CYCLE_OR_DEPTH",
            "{cycle}"
        );

        let after: (String, i64, Option<String>, String) = sqlx::query_as(
            "SELECT state,version::bigint,parent_milestone_id,title FROM staff_project_milestones WHERE id=$1",
        )
        .bind(&parent_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(before, after);
        let child_after: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT state,version::bigint,parent_milestone_id FROM staff_project_milestones WHERE id=$1",
        )
        .bind(&child_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            child_after,
            ("planned".to_owned(), 1, Some(parent_id.clone()))
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT version::bigint FROM staff_projects WHERE id=$1")
                .bind(&project_id)
                .fetch_one(pool)
                .await
                .unwrap(),
            project_version
        );
        let untouched: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-guard-close-denied','projects-live-guard-cycle-denied')),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id IN ('projects-live-guard-close-denied','projects-live-guard-cycle-denied')),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ('projects-live-guard-close-denied','projects-live-guard-cycle-denied')),\
             (SELECT count(*)::bigint FROM staff_project_milestone_events WHERE milestone_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_milestone_dependencies WHERE successor_milestone_id=$1),\
             (SELECT count(*)::bigint FROM staff_project_milestones WHERE project_id=$2)",
        )
        .bind(&parent_id)
        .bind(&project_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(untouched, (0, 0, 0, 1, 0, 2), "{untouched:?}");
    })
    .await;
}

#[tokio::test]
async fn projects_live_dependency_cycle_no_partial_write() {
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

        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-depcycle-project-1"))),
            Some(
                r#"{"title":"Dependency delivery","description":"Dependency cycle leg","memberUserIds":["fixture-b"],"expectedVersion":1}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let project_id = created["data"]["id"].as_str().expect("project id").to_owned();

        let (status, first) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-depcycle-a-1"))),
            Some(
                r#"{"title":"Dependency first","description":"First milestone","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b"}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{first}");
        let first_id = first["data"]["id"].as_str().expect("milestone id").to_owned();

        let second_body = format!(
            r#"{{"title":"Dependency second","description":"Second milestone","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b","dependsOnMilestoneIds":["{first_id}"]}}"#
        );
        let (status, second) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones"),
            json_headers(hdrs(&p, "4", Some("projects-live-depcycle-b-1"))),
            Some(second_body),
        )
        .await;
        assert_eq!(status, 200, "{second}");
        let second_id = second["data"]["id"].as_str().expect("milestone id").to_owned();

        let before: (String, i64, String) = sqlx::query_as(
            "SELECT state,version::bigint,title FROM staff_project_milestones WHERE id=$1",
        )
        .bind(&first_id)
        .fetch_one(pool)
        .await
        .unwrap();
        let project_version: i64 =
            sqlx::query_scalar("SELECT version::bigint FROM staff_projects WHERE id=$1")
                .bind(&project_id)
                .fetch_one(pool)
                .await
                .unwrap();

        let cross_body = format!(
            r#"{{"title":"Dependency first","description":"First milestone","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b","dependsOnMilestoneIds":["{second_id}"],"expectedVersion":1}}"#
        );
        let (status, cross) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones/{first_id}"),
            json_headers(hdrs(&p, "4", Some("projects-live-depcycle-cross-denied"))),
            Some(cross_body),
        )
        .await;
        assert_eq!(status, 422, "{cross}");
        assert_eq!(cross["error"]["code"], "PROJECT_DEPENDENCY_CYCLE", "{cross}");

        let self_body = format!(
            r#"{{"title":"Dependency first","description":"First milestone","dueAt":"2030-01-01T00:00:00.000Z","ownerUserId":"fixture-b","dependsOnMilestoneIds":["{first_id}"],"expectedVersion":1}}"#
        );
        let (status, selfish) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/projects/{project_id}/milestones/{first_id}"),
            json_headers(hdrs(&p, "4", Some("projects-live-depcycle-self-denied"))),
            Some(self_body),
        )
        .await;
        assert_eq!(status, 422, "{selfish}");
        assert_eq!(selfish["error"]["code"], "PROJECT_DEPENDENCY_CYCLE", "{selfish}");

        let after: (String, i64, String) = sqlx::query_as(
            "SELECT state,version::bigint,title FROM staff_project_milestones WHERE id=$1",
        )
        .bind(&first_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(before, after);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT version::bigint FROM staff_projects WHERE id=$1")
                .bind(&project_id)
                .fetch_one(pool)
                .await
                .unwrap(),
            project_version
        );
        let untouched: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM staff_project_milestone_dependencies WHERE project_id=$1 AND predecessor_milestone_id=$2 AND successor_milestone_id=$3),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('projects-live-depcycle-cross-denied','projects-live-depcycle-self-denied')),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id IN ('projects-live-depcycle-cross-denied','projects-live-depcycle-self-denied')),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ('projects-live-depcycle-cross-denied','projects-live-depcycle-self-denied'))",
        )
        .bind(&project_id)
        .bind(&first_id)
        .bind(&second_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(untouched, (1, 0, 0, 0), "{untouched:?}");
    })
    .await;
}

async fn creation_snapshot(
    pool: &sqlx::PgPool,
    project_id: &str,
) -> (i64, String, i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT version::bigint FROM staff_projects WHERE id=$1),\
         (SELECT title FROM staff_projects WHERE id=$1),\
         (SELECT count(*)::bigint FROM staff_project_members WHERE project_id=$1),\
         (SELECT count(*)::bigint FROM staff_project_milestones WHERE project_id=$1),\
         (SELECT count(*)::bigint FROM command_receipts),\
         (SELECT count(*)::bigint FROM audit_events),\
         (SELECT count(*)::bigint FROM outbox_events)",
    )
    .bind(project_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn projects_live_task_creation_workspace_authorized_and_denied_gates() {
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
        let pool = p.system.holdings[0].raw();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('dept-creation','department','creation','Creation Department',NULL,'company',NULL,'active');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,level_number,active,created_at,updated_at) VALUES('level-creation','company','creation','Creation Lead',4,4,1,0,0);\
             UPDATE hr_engagements SET department_id='dept-creation',level_id='level-creation' WHERE company_id='company';\
             UPDATE assignments SET valid_from=0,valid_until=4102444800000 WHERE id IN ('finance-fixture-a','finance-fixture-b')",
        )
        .execute(pool)
        .await
        .unwrap();
        let addr = serve(router(&p)).await;
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/projects",
            json_headers(hdrs(&p, "4", Some("projects-live-creation-project-1"))),
            Some(
                r#"{"title":"Creation workspace delivery","description":"Task creation workspace","memberUserIds":["fixture-b"],"expectedVersion":1}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("project id").to_owned();
        let path = format!("/api/v1/holdings/acme/projects/{id}/task-creation");
        let before = creation_snapshot(pool, &id).await;
        let (status, allowed) = call(addr, "GET", &path, hdrs(&p, "4", None), None).await;
        assert_eq!(status, 200, "{allowed}");
        assert_eq!(allowed["context"]["userId"], "fixture-a", "{allowed}");
        assert_eq!(allowed["context"]["companyId"], "company", "{allowed}");
        assert_eq!(allowed["data"]["project"]["id"], id, "{allowed}");
        assert_eq!(allowed["data"]["project"]["company_id"], "company", "{allowed}");
        assert_eq!(
            allowed["data"]["project"]["lifecycle_status"], "active",
            "{allowed}"
        );
        assert_eq!(allowed["data"]["can_create"], true, "{allowed}");
        assert_eq!(allowed["data"]["reason"], serde_json::Value::Null, "{allowed}");
        let people = allowed["data"]["options"]["people"]
            .as_array()
            .expect("people options");
        let owner = people
            .iter()
            .find(|row| row["user_id"] == "fixture-a")
            .expect("owner option");
        assert_eq!(owner["legal_name"], "Fixture A", "{allowed}");
        assert_eq!(owner["department_id"], "dept-creation", "{allowed}");
        assert_eq!(owner["level_id"], "level-creation", "{allowed}");
        assert_eq!(owner["level_name"], "Creation Lead", "{allowed}");
        let member_option = people
            .iter()
            .find(|row| row["user_id"] == "fixture-b")
            .expect("member option");
        assert_eq!(member_option["legal_name"], "Fixture B", "{allowed}");
        assert_eq!(member_option["department_id"], "dept-creation", "{allowed}");
        assert_eq!(member_option["level_id"], "level-creation", "{allowed}");
        assert_eq!(member_option["level_name"], "Creation Lead", "{allowed}");
        let levels = allowed["data"]["options"]["levels"]
            .as_array()
            .expect("level options");
        let level = levels
            .iter()
            .find(|row| row["id"] == "level-creation")
            .expect("level option");
        assert_eq!(level["name"], "Creation Lead", "{allowed}");
        assert_eq!(level["rank"], 4, "{allowed}");
        assert!(level["rank"].is_number(), "{allowed}");
        let departments = allowed["data"]["options"]["departments"]
            .as_array()
            .expect("department options");
        let department = departments
            .iter()
            .find(|row| row["id"] == "dept-creation")
            .expect("department option");
        assert_eq!(department["display_name"], "Creation Department", "{allowed}");
        assert_eq!(creation_snapshot(pool, &id).await, before);

        let (status, member_allowed) = call(addr, "GET", &path, hdrs_member(&p), None).await;
        assert_eq!(status, 200, "{member_allowed}");
        assert_eq!(member_allowed["context"]["userId"], "fixture-b", "{member_allowed}");
        assert_eq!(member_allowed["data"]["project"]["id"], id, "{member_allowed}");
        assert_eq!(creation_snapshot(pool, &id).await, before);

        let (status, queried) = call(
            addr,
            "GET",
            &format!("{path}?view=all"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 422, "{queried}");
        assert_eq!(queried["error"]["code"], "PROJECTS_REQUEST_INVALID", "{queried}");
        assert_eq!(creation_snapshot(pool, &id).await, before);

        let (status, missing) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/projects/project-projects-live-creation-missing/task-creation",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{missing}");
        assert_eq!(missing["error"]["code"], "PROJECT_NOT_FOUND", "{missing}");
        assert_eq!(creation_snapshot(pool, &id).await, before);

        let foreign_id = "project-projects-live-creation-foreign";
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
             ('project-projects-live-creation-foreign','other-company',NULL,NULL,'Foreign creation','Foreign company project','fixture-a',1,0,0,'active');\
             INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES \
             ('project-projects-live-creation-foreign','fixture-a','fixture-a',0)",
        )
        .execute(pool)
        .await
        .unwrap();
        let foreign_before = creation_snapshot(pool, foreign_id).await;
        let (status, foreign) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{foreign_id}/task-creation"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign}");
        assert_eq!(foreign["error"]["code"], "PROJECT_NOT_FOUND", "{foreign}");
        assert_eq!(creation_snapshot(pool, foreign_id).await, foreign_before);
        assert_eq!(creation_snapshot(pool, &id).await, before);

        let completed_id = "project-projects-live-creation-completed";
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
             ('project-projects-live-creation-completed','company',NULL,NULL,'Completed creation','Completed project','fixture-a',1,0,0,'completed')",
        )
        .execute(pool)
        .await
        .unwrap();
        let completed_before = creation_snapshot(pool, completed_id).await;
        let (status, completed) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{completed_id}/task-creation"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{completed}");
        assert_eq!(completed["data"]["project"]["id"], completed_id, "{completed}");
        assert_eq!(
            completed["data"]["project"]["lifecycle_status"], "completed",
            "{completed}"
        );
        assert_eq!(completed["data"]["can_create"], false, "{completed}");
        assert_eq!(
            completed["data"]["reason"],
            "New tasks are unavailable for this Project under your current role and purchase.",
            "{completed}"
        );
        assert_eq!(
            completed["data"]["options"],
            serde_json::json!({"people": [], "levels": [], "departments": []}),
            "{completed}"
        );
        assert_eq!(creation_snapshot(pool, completed_id).await, completed_before);

        sqlx::query("UPDATE hr_engagements SET end_date='2020-01-02' WHERE person_id='person-fixture-b'")
            .execute(pool)
            .await
            .unwrap();
        let (status, unlinked) = call(addr, "GET", &path, hdrs_member(&p), None).await;
        assert_eq!(status, 200, "{unlinked}");
        assert_eq!(unlinked["context"]["userId"], "fixture-b", "{unlinked}");
        assert_eq!(unlinked["data"]["project"]["id"], id, "{unlinked}");
        assert_eq!(unlinked["data"]["can_create"], false, "{unlinked}");
        assert_eq!(
            unlinked["data"]["reason"],
            "An active staff profile is required to own this Project task.",
            "{unlinked}"
        );
        assert_eq!(
            unlinked["data"]["options"],
            serde_json::json!({"people": [], "levels": [], "departments": []}),
            "{unlinked}"
        );
        assert_eq!(creation_snapshot(pool, &id).await, before);

        grant(&p, 3, &["records.read", "module.projects.read"], 5).await;
        let (status, read_only) = call(addr, "GET", &path, hdrs(&p, "5", None), None).await;
        assert_eq!(status, 200, "{read_only}");
        assert_eq!(read_only["data"]["project"]["id"], id, "{read_only}");
        assert_eq!(read_only["data"]["can_create"], false, "{read_only}");
        assert_eq!(
            read_only["data"]["reason"],
            "New tasks are unavailable for this Project under your current role and purchase.",
            "{read_only}"
        );
        assert_eq!(
            read_only["data"]["options"],
            serde_json::json!({"people": [], "levels": [], "departments": []}),
            "{read_only}"
        );
        assert_eq!(creation_snapshot(pool, &id).await, before);

        grant(
            &p,
            4,
            &["records.read", "records.write", "module.projects.read"],
            6,
        )
        .await;
        sqlx::query("DELETE FROM company_package_grants WHERE company_id='company' AND package_id='projects'")
            .execute(pool)
            .await
            .unwrap();
        let (status, unpurchased) = call(addr, "GET", &path, hdrs(&p, "6", None), None).await;
        assert_eq!(status, 403, "{unpurchased}");
        assert_eq!(unpurchased["error"]["code"], "PACKAGE_REQUIRED", "{unpurchased}");
        assert_eq!(creation_snapshot(pool, &id).await, before);
        assert_eq!(creation_snapshot(pool, foreign_id).await, foreign_before);
        assert_eq!(creation_snapshot(pool, completed_id).await, completed_before);
    })
    .await;
}

async fn catchall_task_snapshot(
    pool: &sqlx::PgPool,
    task_id: &str,
    project_id: &str,
) -> (String, String, String, i64, String, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT title FROM staff_tasks WHERE id=$1),\
         (SELECT creator_user_id FROM staff_tasks WHERE id=$1),\
         (SELECT assignee_user_id FROM staff_tasks WHERE id=$1),\
         (SELECT due_at::bigint FROM staff_tasks WHERE id=$1),\
         (SELECT state FROM staff_tasks WHERE id=$1),\
         (SELECT version::bigint FROM staff_tasks WHERE id=$1),\
         (SELECT count(*)::bigint FROM staff_tasks WHERE project_id=$2)",
    )
    .bind(task_id)
    .bind(project_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn projects_live_catchall_task_list_authorized_revoked_and_no_mutation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_ops(
            &p,
            2,
            &[
                "records.read",
                "records.write",
                "module.projects.read",
                "module.operations.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let pool = p.system.holdings[0].raw();
        let id = "project-projects-live-catchall-tasks-1";
        let task_id = "task-projects-live-catchall-1";
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
             ('project-projects-live-catchall-tasks-1','company',NULL,NULL,'Catchall task delivery','Catchall task list','fixture-a',1,0,0,'active');\
             INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES \
             ('project-projects-live-catchall-tasks-1','fixture-b','fixture-a',0);\
             INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,state,version,created_at,updated_at) VALUES \
             ('task-projects-live-catchall-1','company',NULL,NULL,'Catchall history task','fixture-a','fixture-b',1790000000000,'project-projects-live-catchall-tasks-1','[]','[]','ready',1,0,0)",
        )
        .execute(pool)
        .await
        .unwrap();
        let addr = serve(catchall_router(&p)).await;
        let before = creation_snapshot(pool, id).await;
        let task_before = catchall_task_snapshot(pool, task_id, id).await;
        assert_eq!(
            task_before,
            (
                "Catchall history task".to_owned(),
                "fixture-a".to_owned(),
                "fixture-b".to_owned(),
                1790000000000,
                "ready".to_owned(),
                1,
                1
            )
        );

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["project"]["id"], id, "{detail}");
        assert_eq!(
            detail["data"]["project"]["title"], "Catchall task delivery",
            "{detail}"
        );
        assert_eq!(detail["data"]["project"]["company_id"], "company", "{detail}");
        let members: Vec<&str> = detail["data"]["members"]
            .as_array()
            .expect("catchall members")
            .iter()
            .filter_map(|row| row["user_id"].as_str())
            .collect();
        assert_eq!(members, vec!["fixture-b"], "{detail}");
        let tasks = detail["data"]["tasks"]
            .as_array()
            .expect("catchall tasks");
        assert_eq!(tasks.len(), 1, "{detail}");
        assert_eq!(tasks[0]["id"], task_id, "{detail}");
        assert_eq!(tasks[0]["title"], "Catchall history task", "{detail}");
        assert_eq!(tasks[0]["project_id"], id, "{detail}");
        assert_eq!(tasks[0]["creator_user_id"], "fixture-a", "{detail}");
        assert_eq!(tasks[0]["assignee_user_id"], "fixture-b", "{detail}");
        assert_eq!(tasks[0]["due_at"], 1790000000000i64, "{detail}");
        assert_eq!(tasks[0]["state"], "ready", "{detail}");
        assert_eq!(creation_snapshot(pool, id).await, before);
        assert_eq!(
            catchall_task_snapshot(pool, task_id, id).await,
            task_before
        );

        grant_ops(
            &p,
            3,
            &["records.read", "records.write", "module.projects.read"],
            5,
        )
        .await;
        let (status, denied) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "MODULE_UNAVAILABLE", "{denied}");
        assert!(denied.get("data").is_none(), "{denied}");
        let denied_text = denied.to_string();
        assert!(!denied_text.contains(id), "{denied}");
        assert!(!denied_text.contains("Catchall task delivery"), "{denied}");
        assert!(!denied_text.contains(task_id), "{denied}");
        assert_eq!(creation_snapshot(pool, id).await, before);
        assert_eq!(
            catchall_task_snapshot(pool, task_id, id).await,
            task_before
        );

        grant_ops(
            &p,
            4,
            &[
                "records.read",
                "records.write",
                "module.projects.read",
                "module.operations.read",
            ],
            6,
        )
        .await;
        let (status, restored) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/projects/{id}"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{restored}");
        assert_eq!(restored["data"]["project"]["id"], id, "{restored}");
        assert_eq!(
            restored["data"]["project"]["title"], "Catchall task delivery",
            "{restored}"
        );
        assert_eq!(restored["data"]["project"]["company_id"], "company", "{restored}");
        let members: Vec<&str> = restored["data"]["members"]
            .as_array()
            .expect("restored catchall members")
            .iter()
            .filter_map(|row| row["user_id"].as_str())
            .collect();
        assert_eq!(members, vec!["fixture-b"], "{restored}");
        let tasks = restored["data"]["tasks"]
            .as_array()
            .expect("restored catchall tasks");
        assert_eq!(tasks.len(), 1, "{restored}");
        assert_eq!(tasks[0]["id"], task_id, "{restored}");
        assert_eq!(tasks[0]["title"], "Catchall history task", "{restored}");
        assert_eq!(tasks[0]["project_id"], id, "{restored}");
        assert_eq!(tasks[0]["creator_user_id"], "fixture-a", "{restored}");
        assert_eq!(tasks[0]["assignee_user_id"], "fixture-b", "{restored}");
        assert_eq!(tasks[0]["due_at"], 1790000000000i64, "{restored}");
        assert_eq!(tasks[0]["state"], "ready", "{restored}");
        assert_eq!(creation_snapshot(pool, id).await, before);
        assert_eq!(
            catchall_task_snapshot(pool, task_id, id).await,
            task_before
        );
    })
    .await;
}
